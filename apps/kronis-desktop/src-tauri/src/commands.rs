use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use ed25519_dalek::SigningKey;
use kronis_core::{
    importer::import_time_scheduler_dir,
    ontology::{default_micro_label_sets, MicroLabelSet},
    timeblocks::{AnalysisSummary, TimeBlockRecord},
    types::{
        new_uuid_v7, now_ms, ActivityTypePayload, Edge, InferenceBand, InferencePayload,
        MicroLabelPayload, Node, TimeBlockPayload, TypeRegistryEntry,
    },
    FitnessSnapshotDto, KronisDb,
};
use kronis_sync::{pubkey_hex, sync_bidirectional_shared};
use kronis_telemetry_hub::clear_pending_alert;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Mutex;

use crate::{
    auth::PendingOAuthSession,
    health_analytics::{
        build_health_telemetry_series_from_data, extract_crdt_health_inputs,
        upsert_local_health_rollups, HealthTelemetrySeriesDto,
    },
    live::{LiveRuntime, LiveTelemetryDto},
    theme::{
        default_system_one_url, load_mesh_config_file, load_settings_file, normalize_watch_menu_mode,
        resolve_effective_watch_menu_mode, save_mesh_config_file, save_settings_file,
        write_synced_watch_menu_mode, AppSettingsDto, MeshConfigDto, StaticSafeZone,
    },
};

pub struct AppState {
    pub db: Arc<Mutex<KronisDb>>,
    pub data_dir: PathBuf,
    pub node_id: String,
    pub signing_key: Arc<SigningKey>,
    pub owner: Arc<Mutex<String>>,
    pub space: Arc<Mutex<String>>,
    pub live: Arc<LiveRuntime>,
    pub daemon_managed: bool,
    pub pending_oauth: Arc<Mutex<Option<PendingOAuthSession>>>,
    pub device_unlocked: Arc<Mutex<bool>>,
}

async fn daemon_request_json<T: serde::de::DeserializeOwned>(
    data_dir: &Path,
    method: reqwest::Method,
    path: &str,
) -> Result<T, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("http://127.0.0.1:11214{path}");
    let mut req = client.request(method, &url);
    if let Some(tok) = crate::security::read_ipc_token(data_dir) {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("daemon unreachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("daemon returned {}", resp.status()));
    }
    resp.json::<T>().await.map_err(|e| e.to_string())
}

pub(crate) async fn nudge_daemon(data_dir: &Path, path: &str) {
    if let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(800))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        let mut req = client.post(format!("http://127.0.0.1:11214{path}"));
        if let Some(tok) = crate::security::read_ipc_token(data_dir) {
            req = req.bearer_auth(tok);
        }
        let _ = req.send().await;
    }
}

fn validate_system_one_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| format!("invalid System-1 URL: {e}"))?;
    let scheme = parsed.scheme();
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if host.is_empty() {
        return Err("System-1 URL missing host".to_string());
    }
    if host.starts_with("169.254.") || host.starts_with("fe80:") || host.starts_with("[fe80:") {
        return Err("System-1 URL cannot target link-local metadata addresses".to_string());
    }
    let is_local_or_lan = host == "127.0.0.1"
        || host == "localhost"
        || host == "::1"
        || host == "[::1]"
        || host.starts_with("192.168.")
        || host.starts_with("10.");
    if scheme == "https" || (scheme == "http" && is_local_or_lan) {
        Ok(parsed.to_string())
    } else {
        Err("System-1 URL must use https:// (or http:// on loopback/private LAN)".to_string())
    }
}

fn redact_settings_for_ui(mut cfg: AppSettingsDto) -> AppSettingsDto {
    cfg.oauth_client_secret_configured = cfg
        .oauth_client_secret
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    cfg.oauth_client_secret = None;
    cfg
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityTypeDto {
    pub id: String,
    pub name: String,
    pub label: String,
    pub color_hex: String,
    pub parent: Option<String>,
    pub context_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceDto {
    pub id: String,
    pub label: String,
    pub confidence: f32,
    pub evidence: Vec<String>,
    pub band: InferenceBand,
    pub model_version: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicroLabelDto {
    pub id: String,
    pub label: String,
    pub context: String,
    pub target_node_id: Option<String>,
    pub is_negative: bool,
    pub ts_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeStateDto {
    pub active_block: Option<TimeBlockRecord>,
    pub blocks: Vec<TimeBlockRecord>,
    pub activity_types: Vec<ActivityTypeDto>,
    pub micro_labels: MicroLabelSet,
    pub pending_inferences: Vec<InferenceDto>,
    pub recent_micro_labels: Vec<MicroLabelDto>,
    pub owner: String,
    pub space: String,
    pub display_name: String,
    pub live: LiveTelemetryDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitResultDto {
    pub before: TimeBlockRecord,
    pub after: TimeBlockRecord,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicroLabelResultDto {
    pub micro_label_id: String,
    pub switched_block: Option<TimeBlockRecord>,
    pub is_negative: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolveInferenceDto {
    pub resolved_node_id: String,
    pub accepted: bool,
    pub switched_block: Option<TimeBlockRecord>,
    pub micro_label_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSnapshotDto {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub registry: Vec<TypeRegistryEntry>,
    pub crsqlite_loaded: bool,
    pub space: String,
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportReportDto {
    pub block_types_imported: usize,
    pub time_blocks_imported: usize,
    pub midnight_stitches: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshInfoDto {
    pub node_id: String,
    pub pubkey_hex: String,
    pub owner: String,
    pub space: String,
    pub crsqlite_loaded: bool,
    pub db_version: Option<i64>,
    pub site_id_hex: Option<String>,
    pub db_path: String,
    pub config: MeshConfigDto,
    pub live: LiveTelemetryDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPeerResultDto {
    pub peer_addr: String,
    pub applied_changes: usize,
    pub max_db_version: i64,
    pub peer_pubkey: String,
}

pub fn human_activity_label(name: &str) -> String {
    match name {
        "clinical.rounds" => "Rounds".to_string(),
        "clinical.opd" => "OPD".to_string(),
        "clinical.ot" => "OT".to_string(),
        "clinical.fnac" => "FNAC".to_string(),
        "clinical.microscopy" => "Microscope".to_string(),
        "clinical.teaching" => "Teaching".to_string(),
        "clinical.admin" => "Clinical Admin".to_string(),
        "clinical.documentation" => "Documentation".to_string(),
        "study.pathology" => "Pathology Study".to_string(),
        "study.exam" => "Exam Prep".to_string(),
        "study.anki" => "Anki".to_string(),
        "study.pdf" => "PDF Reading".to_string(),
        "study.video" => "Lecture Video".to_string(),
        "study.recall" => "Active Recall".to_string(),
        "reading.physical" => "Physical Book".to_string(),
        "reading.digital" => "Digital Reading".to_string(),
        "reading.fiction" => "Fiction".to_string(),
        "reading.reference" => "Reference".to_string(),
        "coding" => "Coding".to_string(),
        "writing" => "Writing".to_string(),
        "email" => "Email".to_string(),
        "meeting" => "Meeting".to_string(),
        "admin.general" => "Admin".to_string(),
        "admin.academic" => "Academic Admin".to_string(),
        "break.meal" => "Meal".to_string(),
        "break.rest" => "Rest".to_string(),
        "break.walk" => "Walk".to_string(),
        "commute" => "Commute".to_string(),
        "workout" => "Workout".to_string(),
        "woodworking" => "Woodworking".to_string(),
        "sleep" => "Sleep".to_string(),
        "unknown" => "Unknown".to_string(),
        other => other
            .split('.')
            .map(|seg| {
                let mut chars = seg.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" · "),
    }
}

async fn identity_snapshot(state: &AppState) -> (String, String) {
    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    (owner, space)
}

pub fn collect_activity_types_with_counts(
    db: &KronisDb,
    space: &str,
) -> Result<Vec<(ActivityTypeDto, usize)>, String> {
    let nodes = db
        .list_nodes_by_kind("ActivityType", space)
        .map_err(|e| e.to_string())?;
    let tb_nodes = db
        .list_nodes_by_kind("TimeBlock", space)
        .unwrap_or_default();

    let mut freq: HashMap<String, (usize, i64)> = HashMap::new();
    for tb in tb_nodes {
        if let Ok(tp) = serde_json::from_value::<TimeBlockPayload>(tb.payload) {
            let entry = freq.entry(tp.activity_type).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.max(tp.start_ms);
        }
    }

    let mut by_name: HashMap<String, (i64, ActivityTypeDto)> = HashMap::new();
    for n in nodes {
        if let Ok(payload) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
            let label = human_activity_label(&payload.name);
            let dto = ActivityTypeDto {
                id: n.id,
                name: payload.name.clone(),
                label,
                color_hex: payload.color_hex,
                parent: payload.parent,
                context_group: payload.context_group,
            };
            match by_name.get(&payload.name) {
                Some((prev_ts, _)) if *prev_ts >= n.updated_at => {}
                _ => {
                    by_name.insert(payload.name, (n.updated_at, dto));
                }
            }
        }
    }

    let mut out: Vec<(ActivityTypeDto, usize)> = by_name
        .into_values()
        .map(|(_, d)| {
            let cnt = freq.get(&d.name).map(|(c, _)| *c).unwrap_or(0);
            (d, cnt)
        })
        .collect();
    out.sort_by(|(a, ca), (b, cb)| {
        let ta = freq.get(&a.name).map(|(_, t)| *t).unwrap_or(0);
        let tb = freq.get(&b.name).map(|(_, t)| *t).unwrap_or(0);
        cb.cmp(ca)
            .then_with(|| tb.cmp(&ta))
            .then_with(|| a.label.to_ascii_lowercase().cmp(&b.label.to_ascii_lowercase()))
    });
    Ok(out)
}

fn collect_activity_types(db: &KronisDb, space: &str) -> Result<Vec<ActivityTypeDto>, String> {
    Ok(collect_activity_types_with_counts(db, space)?
        .into_iter()
        .map(|(dto, _)| dto)
        .collect())
}

fn collect_pending_inferences(db: &KronisDb, space: &str) -> Result<Vec<InferenceDto>, String> {
    let nodes = db
        .list_nodes_by_kind("ActivityInference", space)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for n in nodes {
        if let Ok(payload) = serde_json::from_value::<InferencePayload>(n.payload)
            && payload.band != InferenceBand::Suppress {
                out.push(InferenceDto {
                    id: n.id,
                    label: payload.label,
                    confidence: payload.confidence,
                    evidence: payload.evidence,
                    band: payload.band,
                    model_version: payload.model_version,
                    created_at: n.created_at,
                });
            }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    Ok(out)
}

fn collect_recent_micro_labels(
    db: &KronisDb,
    space: &str,
    limit: usize,
) -> Result<Vec<MicroLabelDto>, String> {
    let mut nodes = db
        .list_nodes_by_kind("MicroLabel", space)
        .map_err(|e| e.to_string())?;
    nodes.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    let mut out = Vec::new();
    for n in nodes.into_iter().take(limit) {
        if let Ok(payload) = serde_json::from_value::<MicroLabelPayload>(n.payload) {
            out.push(MicroLabelDto {
                id: n.id,
                label: payload.label,
                context: payload.context,
                target_node_id: payload.target_node_id,
                is_negative: payload.is_negative,
                ts_ms: payload.ts_ms,
            });
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn get_home_state(
    window_start_ms: i64,
    window_end_ms: i64,
    state: State<'_, AppState>,
) -> Result<HomeStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let settings = load_settings_file(&state.data_dir);
    let live = state.live.snapshot().await;
    let db = state.db.lock().await;

    let active_block = db.active_timeblock(&space).map_err(|e| e.to_string())?;
    let blocks = db
        .query_timeblocks_overlapping(window_start_ms, window_end_ms, &space)
        .map_err(|e| e.to_string())?;
    let activity_types = collect_activity_types(&db, &space)?;
    let pending_inferences = collect_pending_inferences(&db, &space)?;
    let recent_micro_labels = collect_recent_micro_labels(&db, &space, 12)?;

    Ok(HomeStateDto {
        active_block,
        blocks,
        activity_types,
        micro_labels: default_micro_label_sets(),
        pending_inferences,
        recent_micro_labels,
        owner,
        space,
        display_name: settings.display_name,
        live,
    })
}

#[tauri::command]
pub async fn get_live_telemetry(state: State<'_, AppState>) -> Result<LiveTelemetryDto, String> {
    crate::security::require_unlocked(&state).await?;
    if state.daemon_managed
        && let Ok(dto) = daemon_request_json::<LiveTelemetryDto>(&state.data_dir, reqwest::Method::GET, "/telemetry").await {
            return Ok(dto);
        }
    Ok(state.live.snapshot().await)
}

#[tauri::command]
pub async fn run_ai_pass_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LiveTelemetryDto, String> {
    crate::security::require_unlocked(&state).await?;
    if state.daemon_managed {
        let dto = daemon_request_json::<LiveTelemetryDto>(&state.data_dir, reqwest::Method::POST, "/ai-pass").await?;
        let _ = app.emit("kronis-updated", now_ms());
        return Ok(dto);
    }
    let _ = state
        .live
        .touch_device_presence(
            &state.live.device_id,
            &state.live.device_name,
            &state.live.device_kind,
            Some("0.0.0.0:11204".to_string()),
            true,
        )
        .await;
    state.live.run_once(true).await
}

#[tauri::command]
pub async fn ping_device_activity(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::security::require_unlocked(&state).await?;
    let updated = state
        .live
        .touch_device_presence(
            &state.live.device_id,
            &state.live.device_name,
            &state.live.device_kind,
            Some("0.0.0.0:11204".to_string()),
            false,
        )
        .await;
    if updated {
        let _ = app.emit("kronis-updated", now_ms());
    }
    Ok(())
}

#[tauri::command]
pub async fn switch_timeblock(
    activity_type: String,
    title: String,
    source: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TimeBlockRecord, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let act = activity_type.trim();
    if act.is_empty() {
        return Err("activity_type cannot be empty".to_string());
    }
    let clean_title = if title.trim().is_empty() {
        human_activity_label(act)
    } else {
        title.trim().to_string()
    };
    let clean_source = if source.trim().is_empty() {
        "manual".to_string()
    } else {
        source.trim().to_string()
    };
    let res = {
        let db = state.db.lock().await;
        db.start_or_switch_timeblock(
            &owner,
            &space,
            now_ms(),
            act,
            &clean_title,
            &clean_source,
            vec![format!("ui:{clean_source}")],
        )
        .map_err(|e| e.to_string())?
    };
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(res)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn split_timeblock(
    node_id: String,
    split_ms: i64,
    before_type: String,
    before_title: String,
    after_type: String,
    after_title: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SplitResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let (before, after) = {
        let db = state.db.lock().await;
        db.split_timeblock(
            &owner,
            &space,
            &node_id,
            split_ms,
            before_type.trim(),
            before_title.trim(),
            after_type.trim(),
            after_title.trim(),
        )
        .map_err(|e| e.to_string())?
    };
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(SplitResultDto { before, after })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn adjust_timeblock(
    node_id: String,
    new_start_ms: i64,
    new_end_ms: Option<i64>,
    activity_type: String,
    title: String,
    snap_neighbors: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TimeBlockRecord, String> {
    crate::security::require_unlocked(&state).await?;
    let (_owner, space) = identity_snapshot(&state).await;
    let res = {
        let db = state.db.lock().await;
        db.adjust_timeblock(
            &space,
            &node_id,
            new_start_ms,
            new_end_ms,
            activity_type.trim(),
            title.trim(),
            snap_neighbors,
        )
        .map_err(|e| e.to_string())?
    };
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(res)
}

#[tauri::command]
pub async fn add_activity_type(
    name: String,
    color_hex: String,
    context_group: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActivityTypeDto, String> {
    crate::security::require_unlocked(&state).await?;
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Activity type name cannot be empty".to_string());
    }
    let clean_color = color_hex.trim().to_string();
    let (owner, space) = identity_snapshot(&state).await;
    let ts = now_ms();
    let payload = ActivityTypePayload {
        name: clean_name.clone(),
        color_hex: clean_color.clone(),
        parent: None,
        context_group: context_group.and_then(|g| {
            let trimmed = g.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }),
    };
    let node = Node {
        id: new_uuid_v7(),
        kind: "ActivityType".to_string(),
        space,
        owner,
        created_at: ts,
        updated_at: ts,
        deleted: false,
        payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
    };
    {
        let db = state.db.lock().await;
        db.upsert_node(&node).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(ActivityTypeDto {
        id: node.id,
        label: human_activity_label(&payload.name),
        name: payload.name,
        color_hex: payload.color_hex,
        parent: payload.parent,
        context_group: payload.context_group,
    })
}

fn insert_labeled_edge(
    db: &KronisDb,
    owner: &str,
    space: &str,
    src_id: &str,
    dst_id: &str,
    ts: i64,
) -> Result<(), String> {
    let edge = Edge {
        id: new_uuid_v7(),
        kind: "labeled_as".to_string(),
        src: src_id.to_string(),
        dst: dst_id.to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at: ts,
        updated_at: ts,
        deleted: false,
        payload: json!({}),
    };
    db.upsert_edge(&edge).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn record_micro_label(
    label: String,
    context: String,
    target_node_id: Option<String>,
    is_negative: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<MicroLabelResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let clean_label = label.trim().to_string();
    if clean_label.is_empty() {
        return Err("MicroLabel label cannot be empty".to_string());
    }
    let effective_negative = is_negative || clean_label.eq_ignore_ascii_case("Wrong label");
    let ts = now_ms();

    let (micro_id, switched_block) = {
        let db = state.db.lock().await;
        let active = db.active_timeblock(&space).map_err(|e| e.to_string())?;
        let resolved_target = target_node_id.or_else(|| active.as_ref().map(|b| b.id.clone()));

        let micro_id = new_uuid_v7();
        let payload = MicroLabelPayload {
            label: clean_label.clone(),
            context: context.trim().to_string(),
            target_node_id: resolved_target.clone(),
            is_negative: effective_negative,
            ts_ms: ts,
        };
        let node = Node {
            id: micro_id.clone(),
            kind: "MicroLabel".to_string(),
            space: space.clone(),
            owner: owner.clone(),
            created_at: ts,
            updated_at: ts,
            deleted: false,
            payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
        };
        db.upsert_node(&node).map_err(|e| e.to_string())?;

        let mut switched_block: Option<TimeBlockRecord> = None;

        if effective_negative {
            if let Some(target_id) = resolved_target.as_deref() {
                insert_labeled_edge(&db, &owner, &space, target_id, &micro_id, ts)?;
            }
        } else if clean_label == "Stop" {
            if let Some(mut curr) = active
                && ts >= curr.payload.start_ms {
                    curr.payload.end_ms = Some(ts);
                    if let Some(mut block_node) = db.get_node(&curr.id).map_err(|e| e.to_string())? {
                        block_node.updated_at = ts;
                        block_node.payload =
                            serde_json::to_value(&curr.payload).map_err(|e| e.to_string())?;
                        db.upsert_node(&block_node).map_err(|e| e.to_string())?;
                    }
                    insert_labeled_edge(&db, &owner, &space, &curr.id, &micro_id, ts)?;
                }
        } else if clean_label == "Start" {
            if active.is_none() {
                let rec = db
                    .start_or_switch_timeblock(
                        &owner,
                        &space,
                        ts,
                        "unknown",
                        "Session Started",
                        "micro_label",
                        vec![format!("micro_label:{}:Start", context.trim())],
                    )
                    .map_err(|e| e.to_string())?;
                insert_labeled_edge(&db, &owner, &space, &rec.id, &micro_id, ts)?;
                switched_block = Some(rec);
            } else if let Some(curr) = active {
                insert_labeled_edge(&db, &owner, &space, &curr.id, &micro_id, ts)?;
            }
        } else if clean_label == "Interrupted" {
            if let Some(curr) = active {
                insert_labeled_edge(&db, &owner, &space, &curr.id, &micro_id, ts)?;
            }
        } else {
            let title = human_activity_label(&clean_label);
            let rec = db
                .start_or_switch_timeblock(
                    &owner,
                    &space,
                    ts,
                    &clean_label,
                    &title,
                    "micro_label",
                    vec![format!("micro_label:{}:{}", context.trim(), clean_label)],
                )
                .map_err(|e| e.to_string())?;
            insert_labeled_edge(&db, &owner, &space, &rec.id, &micro_id, ts)?;
            switched_block = Some(rec);
        }

        (micro_id, switched_block)
    };

    let _ = app.emit("kronis-updated", now_ms());
    Ok(MicroLabelResultDto {
        micro_label_id: micro_id,
        switched_block,
        is_negative: effective_negative,
    })
}

pub fn resolve_inference_in_db(
    db: &KronisDb,
    owner: &str,
    space: &str,
    node_id: &str,
    accept: bool,
    ts: i64,
) -> Result<(String, Option<TimeBlockRecord>), String> {
    let inf_node = db
        .get_node(node_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("ActivityInference {node_id} not found"))?;
    let inf_payload: InferencePayload =
        serde_json::from_value(inf_node.payload).map_err(|e| e.to_string())?;

    db.tombstone_node(node_id, ts).map_err(|e| e.to_string())?;

    let micro_id = new_uuid_v7();
    let micro_payload = MicroLabelPayload {
        label: inf_payload.label.clone(),
        context: "inference_review".to_string(),
        target_node_id: Some(node_id.to_string()),
        is_negative: !accept,
        ts_ms: ts,
    };
    let micro_node = Node {
        id: micro_id.clone(),
        kind: "MicroLabel".to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at: ts,
        updated_at: ts,
        deleted: false,
        payload: serde_json::to_value(&micro_payload).map_err(|e| e.to_string())?,
    };
    db.upsert_node(&micro_node).map_err(|e| e.to_string())?;

    let mut switched_block: Option<TimeBlockRecord> = None;
    if accept {
        let mut evidence = inf_payload.evidence;
        evidence.push(format!("accepted_inference:{node_id}"));
        let rec = db
            .start_or_switch_timeblock(
                owner,
                space,
                ts,
                &inf_payload.label,
                &human_activity_label(&inf_payload.label),
                "inference_accepted",
                evidence,
            )
            .map_err(|e| e.to_string())?;
        let edge = Edge {
            id: new_uuid_v7(),
            kind: "inferred_from".to_string(),
            src: rec.id.clone(),
            dst: node_id.to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: ts,
            updated_at: ts,
            deleted: false,
            payload: json!({ "confidence": inf_payload.confidence }),
        };
        db.upsert_edge(&edge).map_err(|e| e.to_string())?;
        if let Ok(pending) = db.list_nodes_by_kind("ActivityInference", space) {
            for n in pending {
                if n.id == node_id {
                    continue;
                }
                if let Ok(p) = serde_json::from_value::<InferencePayload>(n.payload)
                    && p.label == inf_payload.label {
                        let _ = db.tombstone_node(&n.id, ts);
                    }
            }
        }
        switched_block = Some(rec);
    } else {
        insert_labeled_edge(db, owner, space, node_id, &micro_id, ts)?;
    }

    Ok((micro_id, switched_block))
}

#[tauri::command]
pub async fn resolve_inference(
    node_id: String,
    accept: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ResolveInferenceDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let ts = now_ms();

    let (micro_id, switched_block) = {
        let db = state.db.lock().await;
        resolve_inference_in_db(&db, &owner, &space, &node_id, accept, ts)?
    };

    clear_pending_alert(&state.data_dir);
    state.live.dismiss_os_notifications_except(None).await;
    let _ = state
        .live
        .touch_device_presence(
            &state.live.device_id,
            &state.live.device_name,
            &state.live.device_kind,
            Some("0.0.0.0:11204".to_string()),
            true,
        )
        .await;
    if state.daemon_managed {
        let dir_clone = state.data_dir.clone();
        nudge_daemon(&dir_clone, "/reload").await;
        tokio::spawn(async move {
            nudge_daemon(&dir_clone, "/sync").await;
        });
    } else {
        let rt_clone = state.live.clone();
        tokio::spawn(async move {
            rt_clone.broadcast_alert_resolution().await;
        });
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(ResolveInferenceDto {
        resolved_node_id: node_id,
        accepted: accept,
        switched_block,
        micro_label_id: micro_id,
    })
}

#[tauri::command]
pub async fn get_analysis(
    start_ms: i64,
    end_ms: i64,
    state: State<'_, AppState>,
) -> Result<AnalysisSummary, String> {
    crate::security::require_unlocked(&state).await?;
    let (_owner, space) = identity_snapshot(&state).await;
    let db = state.db.lock().await;
    db.compute_analysis(start_ms, end_ms, &space)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_graph_snapshot(state: State<'_, AppState>) -> Result<GraphSnapshotDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let db = state.db.lock().await;
    let nodes = db.list_all_nodes(&space, 500).map_err(|e| e.to_string())?;
    let edges = db.list_all_edges(&space, 500).map_err(|e| e.to_string())?;
    let registry = db
        .list_registry_entries(&space)
        .map_err(|e| e.to_string())?;
    let crsqlite_loaded = db.is_crsqlite_loaded();
    Ok(GraphSnapshotDto {
        nodes,
        edges,
        registry,
        crsqlite_loaded,
        space,
        owner,
    })
}

#[tauri::command]
pub async fn import_legacy_data(
    data_dir: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ImportReportDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let trimmed = data_dir.trim();
    if trimmed.is_empty() {
        return Err("data_dir cannot be empty".to_string());
    }
    let raw_path = Path::new(trimmed);
    let meta = std::fs::symlink_metadata(raw_path)
        .map_err(|e| format!("cannot inspect directory {}: {e}", raw_path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("import path must be a real directory (not a symlink)".to_string());
    }
    let canon_path = std::fs::canonicalize(raw_path)
        .map_err(|e| format!("failed canonicalizing import directory: {e}"))?;
    let report = {
        let db = state.db.lock().await;
        import_time_scheduler_dir(&db, &canon_path, &owner, &space).map_err(|e| e.to_string())?
    };
    let _ = app.emit("kronis-updated", now_ms());
    Ok(ImportReportDto {
        block_types_imported: report.block_types_imported,
        time_blocks_imported: report.time_blocks_imported,
        midnight_stitches: report.midnight_stitches,
    })
}

#[tauri::command]
pub async fn get_mesh_info(state: State<'_, AppState>) -> Result<MeshInfoDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let live = state.live.snapshot().await;
    let (crsqlite_loaded, db_version, site_id_hex) = {
        let db = state.db.lock().await;
        let crsqlite_loaded = db.is_crsqlite_loaded();
        let db_version = if crsqlite_loaded {
            db.db_version().ok()
        } else {
            None
        };
        let site_id_hex = if crsqlite_loaded {
            db.site_id().ok().map(|bytes| {
                bytes
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            })
        } else {
            None
        };
        (crsqlite_loaded, db_version, site_id_hex)
    };
    let config = load_mesh_config_file(&state.data_dir);
    let db_path = state.data_dir.join("kronis.db").display().to_string();

    Ok(MeshInfoDto {
        node_id: state.node_id.clone(),
        pubkey_hex: pubkey_hex(&state.signing_key.verifying_key()),
        owner,
        space,
        crsqlite_loaded,
        db_version,
        site_id_hex,
        db_path,
        config,
        live,
    })
}

#[tauri::command]
pub async fn save_mesh_config(
    config: MeshConfigDto,
    state: State<'_, AppState>,
) -> Result<MeshInfoDto, String> {
    crate::security::require_unlocked(&state).await?;
    save_mesh_config_file(&state.data_dir, &config)?;
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.refresh_space_authorization().await;
        state.live.wake_notify.notify_one();
    }
    get_mesh_info(state).await
}

#[tauri::command]
pub async fn sync_with_peer(
    peer_addr: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncPeerResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (_owner, space) = identity_snapshot(&state).await;
    let trimmed = peer_addr.trim();
    if trimmed.is_empty() {
        return Err("peer_addr cannot be empty".to_string());
    }
    let addr = match trimmed.parse::<std::net::SocketAddr>() {
        Ok(a) => a,
        Err(_) => tokio::net::lookup_host(trimmed)
            .await
            .map_err(|e| format!("invalid peer address '{trimmed}': {e}"))?
            .next()
            .ok_or_else(|| format!("could not resolve peer address '{trimmed}'"))?,
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        sync_bidirectional_shared(addr, &space, 0, &state.signing_key, &state.db, None),
    )
    .await
    .map_err(|_| format!("sync with {trimmed} timed out"))?
    .map_err(|e| e.to_string())?;
    if result.applied_changes > 0 {
        let db = state.db.lock().await;
        let _ = db.merge_adjacent_same_type_blocks(&space, 60_000);
    }
    let mut cfg = load_mesh_config_file(&state.data_dir);
    if !cfg.trusted_pubkeys.iter().any(|k| k == &result.peer_pubkey) {
        cfg.trusted_pubkeys.push(result.peer_pubkey.clone());
        let _ = save_mesh_config_file(&state.data_dir, &cfg);
        state.live.refresh_space_authorization().await;
    }
    state.live.wake_notify.notify_one();
    let _ = app.emit("kronis-updated", now_ms());
    Ok(SyncPeerResultDto {
        peer_addr: trimmed.to_string(),
        applied_changes: result.applied_changes,
        max_db_version: result.max_db_version,
        peer_pubkey: result.peer_pubkey,
    })
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettingsDto, String> {
    crate::security::require_unlocked(&state).await?;
    let mut cfg = load_settings_file(&state.data_dir);
    let db = state.db.lock().await;
    cfg.watch_menu_mode = resolve_effective_watch_menu_mode(&state.data_dir, &db);
    Ok(redact_settings_for_ui(cfg))
}

#[tauri::command]
pub async fn save_settings(
    settings: AppSettingsDto,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettingsDto, String> {
    crate::security::require_unlocked(&state).await?;
    let prev_settings = load_settings_file(&state.data_dir);
    let clean = AppSettingsDto {
        owner: if settings.owner.trim().is_empty() {
            "dr42".to_string()
        } else {
            settings.owner.trim().to_string()
        },
        space: if settings.space.trim().is_empty() {
            "private".to_string()
        } else {
            settings.space.trim().to_string()
        },
        display_name: if settings.display_name.trim().is_empty() {
            "Dr-42".to_string()
        } else {
            settings.display_name.trim().to_string()
        },
        telemetry_hub_addr: if settings.telemetry_hub_addr.trim().is_empty() {
            "0.0.0.0:11210".to_string()
        } else {
            settings.telemetry_hub_addr.trim().to_string()
        },
        location_zone: if settings.location_zone.trim().is_empty() {
            "desk".to_string()
        } else {
            settings.location_zone.trim().to_string()
        },
        gps_tracking_enabled: settings.gps_tracking_enabled,
        body_weight_kg: if settings.body_weight_kg > 25.0 && settings.body_weight_kg < 300.0 {
            settings.body_weight_kg
        } else {
            70.0
        },
        static_zones: settings
            .static_zones
            .into_iter()
            .filter(|z| !z.name.trim().is_empty())
            .map(|mut z| {
                z.name = z.name.trim().to_string();
                z.radius_m = z.radius_m.clamp(25.0, 5000.0);
                z
            })
            .collect(),
        ai_backend: if settings.ai_backend.trim() == "pattern_fusion" {
            "pattern_fusion".to_string()
        } else {
            "system_one_http".to_string()
        },
        system_one_url: match settings
            .system_one_url
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
        {
            Some(url) => Some(validate_system_one_url(&url)?),
            None => default_system_one_url(),
        },
        system_one_model: settings
            .system_one_model
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .or_else(|| Some("laya-onnx".to_string())),
        watch_menu_mode: normalize_watch_menu_mode(&settings.watch_menu_mode),
        oauth_client_id: settings
            .oauth_client_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or(prev_settings.oauth_client_id),
        oauth_client_secret: settings
            .oauth_client_secret
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or(prev_settings.oauth_client_secret),
        oauth_client_secret_configured: false,
    };
    save_settings_file(&state.data_dir, &clean)?;

    {
        let mut owner_lock = state.owner.lock().await;
        *owner_lock = clean.owner.clone();
    }
    {
        let mut space_lock = state.space.lock().await;
        *space_lock = clean.space.clone();
    }
    {
        let db = state.db.lock().await;
        db.seed_day_one(&clean.owner, &clean.space)
            .map_err(|e| e.to_string())?;
        let _ = write_synced_watch_menu_mode(
            &db,
            &clean.owner,
            &clean.space,
            &clean.watch_menu_mode,
            now_ms(),
        );
    }

    let mut mesh_cfg = load_mesh_config_file(&state.data_dir);
    mesh_cfg.hub_addr = clean.telemetry_hub_addr.clone();
    let _ = save_mesh_config_file(&state.data_dir, &mesh_cfg);
    if state.daemon_managed {
        let _ = daemon_request_json::<LiveTelemetryDto>(&state.data_dir, reqwest::Method::POST, "/ai-pass").await;
    } else {
        let _ = state.live.run_once(true).await;
    }
    let _ = app.emit("kronis-updated", now_ms());

    Ok(redact_settings_for_ui(clean))
}

#[tauri::command]
pub async fn get_fitness_snapshot(
    days: Option<usize>,
    state: State<'_, AppState>,
) -> Result<FitnessSnapshotDto, String> {
    crate::security::require_unlocked(&state).await?;
    let limit_days = days.unwrap_or(14).clamp(1, 90);
    if state.daemon_managed {
        let path = format!("/fitness?days={limit_days}");
        if let Ok(dto) = daemon_request_json::<FitnessSnapshotDto>(&state.data_dir, reqwest::Method::GET, &path).await {
            return Ok(dto);
        }
    }
    let (_owner, space) = identity_snapshot(&state).await;
    let today_local = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    let db = state.db.lock().await;
    db.get_fitness_snapshot(&space, &today_local, limit_days)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pin_static_zone_now(
    name: String,
    radius_m: Option<f64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<StaticSafeZone>, String> {
    crate::security::require_unlocked(&state).await?;
    let clean_name = if name.trim().is_empty() {
        "Home".to_string()
    } else {
        name.trim().to_string()
    };
    let r = radius_m.unwrap_or(150.0).clamp(25.0, 5000.0);
    let url_path = format!("/static-zone?name={}&radius_m={r}", clean_name.replace(' ', "+"));
    if let Ok(val) = daemon_request_json::<serde_json::Value>(&state.data_dir, reqwest::Method::POST, &url_path).await {
        if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            let updated = load_settings_file(&state.data_dir);
            let _ = app.emit("kronis-updated", now_ms());
            return Ok(updated.static_zones);
        }
        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            return Err(err.to_string());
        }
    }
    Err("No recent GPS fix available on this device yet (start an outdoor workout briefly first, or enter coordinates manually in Settings).".to_string())
}

#[tauri::command]
pub async fn get_health_telemetry_series(
    start_ms: i64,
    end_ms: i64,
    state: State<'_, AppState>,
) -> Result<HealthTelemetrySeriesDto, String> {
    crate::security::require_unlocked(&state).await?;
    if end_ms <= start_ms {
        return Err("end_ms must exceed start_ms".to_string());
    }
    let (owner, space) = identity_snapshot(&state).await;
    let data_dir = state.data_dir.clone();
    let local_device_id = state.live.device_id.clone();
    let (crdt_inputs, blocks) = {
        let db = state.db.lock().await;
        let _ = upsert_local_health_rollups(&db, &data_dir, &owner, &space, &local_device_id);
        let inputs = extract_crdt_health_inputs(&db, &space, &local_device_id, start_ms, end_ms);
        let blks = db
            .query_timeblocks_overlapping(start_ms, end_ms, &space)
            .map_err(|e| e.to_string())?;
        (inputs, blks)
    };
    tokio::task::spawn_blocking(move || {
        build_health_telemetry_series_from_data(&data_dir, crdt_inputs, blocks, start_ms, end_ms)
    })
    .await
    .map_err(|e| format!("telemetry analytics task failed: {e}"))?
}
