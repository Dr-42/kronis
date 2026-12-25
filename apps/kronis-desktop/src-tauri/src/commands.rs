use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use ed25519_dalek::SigningKey;
use kronis_core::{
    importer::import_time_scheduler_dir,
    ontology::{
        load_micro_label_sets_from_dir, load_wizard_packs, save_ontology_pack_to_dir,
        MicroLabelSet, OntologyPack,
    },
    timeblocks::{AnalysisSummary, TimeBlockRecord},
    types::{
        new_uuid_v7, now_ms, ActivityTypePayload, Edge, InferenceBand, InferencePayload,
        MicroLabelPayload, Node, TimeBlockPayload, TypeRegistryEntry,
    },
    FitnessSnapshotDto, KronisDb, PackApplyReport,
};
use kronis_sync::{pubkey_hex, sync_bidirectional_shared};
use kronis_telemetry_hub::clear_pending_alert;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Mutex;

use crate::{
    ai_manager::{build_ai_runtime_status, download_laya_model_files, AiRuntimeStatusDto},
    auth::PendingOAuthSession,
    health_analytics::{
        build_health_telemetry_series_from_data, extract_crdt_health_inputs,
        upsert_local_health_rollups, HealthTelemetrySeriesDto,
    },
    live::{LiveRuntime, LiveTelemetryDto},
    pairing::{
        build_signed_invite, decode_and_verify_invite, pick_reachable_addr, AcceptPairingResultDto,
        PairingInviteDto,
    },
    theme::{
        default_system_one_url, load_mesh_config_file, load_settings_file, normalize_watch_menu_mode,
        resolve_effective_watch_menu_mode, save_mesh_config_file, save_settings_file,
        write_synced_watch_menu_mode, AppSettingsDto, MeshConfigDto, MeshPeerDto, StaticSafeZone,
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
    pub icon: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    pub parent: Option<String>,
    pub context_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedWebIconDto {
    pub id: String,
    pub label: String,
    pub path: String,
    pub source_url: String,
    pub downloaded_at_ms: i64,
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
            let icon = payload
                .icon
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    kronis_core::ontology::default_icon_for_activity(&payload.name).to_string()
                });
            let dto = ActivityTypeDto {
                id: n.id,
                name: payload.name.clone(),
                label,
                color_hex: payload.color_hex,
                icon: Some(icon),
                icon_path: payload.icon_path,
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
        micro_labels: load_micro_label_sets_from_dir(&state.data_dir),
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
    } else {
        state.live.request_immediate_sync();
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
    } else {
        state.live.request_immediate_sync();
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
    } else {
        state.live.request_immediate_sync();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(res)
}

fn sanitize_material_icon(raw: Option<String>, activity_name: &str) -> String {
    raw.map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        .unwrap_or_else(|| kronis_core::ontology::default_icon_for_activity(activity_name).to_string())
}

fn sanitize_svg_path_data(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return Err("SVG path data must be 1..8192 bytes".to_string());
    }
    let mut saw_cmd = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() || matches!(ch, '.' | ',' | '-' | '+' | ' ' | '\t' | '\n' | '\r') {
            continue;
        }
        if matches!(
            ch,
            'M' | 'm'
                | 'L'
                | 'l'
                | 'H'
                | 'h'
                | 'V'
                | 'v'
                | 'C'
                | 'c'
                | 'S'
                | 's'
                | 'Q'
                | 'q'
                | 'T'
                | 't'
                | 'A'
                | 'a'
                | 'Z'
                | 'z'
        ) {
            saw_cmd = true;
            continue;
        }
        return Err(format!("Unsupported character '{ch}' in SVG path data"));
    }
    if !saw_cmd {
        return Err("SVG path missing drawing commands".to_string());
    }
    Ok(trimmed.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn extract_svg_paths_from_xml(svg_text: &str) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::new();
    let lower = svg_text.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find("<path") {
        let tag_start = cursor + rel;
        let Some(tag_end_rel) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &svg_text[tag_start..tag_start + tag_end_rel + 1];
        let tag_lower = &lower[tag_start..tag_start + tag_end_rel + 1];
        for pat in [" d=\"", " d='", "\td=\"", "\nd=\""] {
            if let Some(d_pos) = tag_lower.find(pat) {
                let quote = pat.chars().last().unwrap_or('"');
                let val_start = d_pos + pat.len();
                if let Some(val_end_rel) = tag[val_start..].find(quote) {
                    let raw_d = &tag[val_start..val_start + val_end_rel];
                    if let Ok(clean) = sanitize_svg_path_data(raw_d) {
                        parts.push(clean);
                    }
                    break;
                }
            }
        }
        cursor = tag_start + tag_end_rel + 1;
    }
    if parts.is_empty() {
        return Err("No valid <path d=\"...\"> found inside downloaded SVG".to_string());
    }
    let joined = parts.join(" ");
    sanitize_svg_path_data(&joined)
}

fn custom_icons_cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("custom_icons.json")
}

fn load_custom_icons_map(data_dir: &Path) -> HashMap<String, CachedWebIconDto> {
    let path = custom_icons_cache_path(data_dir);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HashMap<String, CachedWebIconDto>>(&raw).ok())
        .unwrap_or_default()
}

fn save_custom_icons_map(
    data_dir: &Path,
    map: &HashMap<String, CachedWebIconDto>,
) -> Result<(), String> {
    let path = custom_icons_cache_path(data_dir);
    let json = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn is_disallowed_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || ((v6.segments()[0] & 0xfe00) == 0xfc00)
                || ((v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

async fn validate_public_https_svg_url(raw: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("Only https:// URLs are allowed for fetching icons".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL missing host".to_string())?
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".internal") {
        return Err("Local/private hosts cannot be fetched".to_string());
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    if let Ok(addrs) = tokio::net::lookup_host((host.as_str(), port)).await {
        for addr in addrs {
            if is_disallowed_ip(addr.ip()) {
                return Err("Refusing private or loopback target address".to_string());
            }
        }
    }
    Ok(parsed)
}

fn normalize_mdi_slug(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(".svg");
    let lower = trimmed.to_ascii_lowercase();
    let slug = lower
        .strip_prefix("mdi:")
        .or_else(|| lower.strip_prefix("mdi-"))
        .unwrap_or(&lower);
    slug.chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn extract_mdi_slug_from_page_url(raw: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(raw.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host.contains("pictogrammers.com") || host.contains("materialdesignicons.com") {
        let segs: Vec<&str> = parsed.path_segments()?.collect();
        if let Some(pos) = segs.iter().position(|s| *s == "icon")
            && let Some(slug) = segs.get(pos + 1)
        {
            let clean = normalize_mdi_slug(slug);
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

async fn download_svg_limited(client: &reqwest::Client, url: &reqwest::Url) -> Result<String, String> {
    let resp = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| format!("Network fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {}", resp.status(), url));
    }
    if let Some(len) = resp.content_length()
        && len > 65_536
    {
        return Err("Icon SVG exceeds 64 KB size limit".to_string());
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading icon body: {e}"))?;
    if bytes.len() > 65_536 {
        return Err("Icon SVG exceeds 64 KB size limit".to_string());
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| "Downloaded SVG is not valid UTF-8".to_string())
}

#[tauri::command]
pub async fn list_cached_material_icons(state: State<'_, AppState>) -> Result<Vec<CachedWebIconDto>, String> {
    let mut items: Vec<CachedWebIconDto> = load_custom_icons_map(&state.data_dir)
        .into_values()
        .collect();
    items.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(items)
}

#[tauri::command]
pub async fn fetch_material_icon_from_web(
    query_or_url: String,
    state: State<'_, AppState>,
) -> Result<CachedWebIconDto, String> {
    crate::security::require_unlocked(&state).await?;
    let trimmed = query_or_url.trim();
    if trimmed.is_empty() {
        return Err("Enter an icon slug (e.g. dna) or https:// .svg URL".to_string());
    }

    let mut cache = load_custom_icons_map(&state.data_dir);
    let mdi_page_slug = extract_mdi_slug_from_page_url(trimmed);
    let is_direct_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");

    let (slug, candidate_urls) = if let Some(page_slug) = mdi_page_slug {
        let urls = vec![
            format!("https://raw.githubusercontent.com/Templarian/MaterialDesign-SVG/master/svg/{page_slug}.svg"),
            format!("https://cdn.jsdelivr.net/npm/@mdi/svg/svg/{page_slug}.svg"),
        ];
        (page_slug, urls)
    } else if is_direct_url {
        let parsed = validate_public_https_svg_url(trimmed).await?;
        let fname = parsed
            .path_segments()
            .and_then(|mut s| s.next_back())
            .unwrap_or("custom-icon");
        let slug = normalize_mdi_slug(fname);
        let final_slug = if slug.is_empty() { "web-icon".to_string() } else { slug };
        (final_slug, vec![parsed.to_string()])
    } else {
        let slug = normalize_mdi_slug(trimmed);
        if slug.is_empty() || slug.len() > 64 {
            return Err("Invalid Material icon name".to_string());
        }
        let urls = vec![
            format!("https://raw.githubusercontent.com/Templarian/MaterialDesign-SVG/master/svg/{slug}.svg"),
            format!("https://cdn.jsdelivr.net/npm/@mdi/svg/svg/{slug}.svg"),
        ];
        (slug, urls)
    };

    if let Some(existing) = cache.get(&slug) {
        return Ok(existing.clone());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kronis-Exocortex/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let mut last_err = "Failed fetching icon".to_string();
    for cand in candidate_urls {
        let parsed = match validate_public_https_svg_url(&cand).await {
            Ok(u) => u,
            Err(err) => {
                last_err = err;
                continue;
            }
        };
        match download_svg_limited(&client, &parsed).await {
            Ok(svg_text) => match extract_svg_paths_from_xml(&svg_text) {
                Ok(clean_path) => {
                    let entry = CachedWebIconDto {
                        id: slug.clone(),
                        label: human_activity_label(&slug),
                        path: clean_path,
                        source_url: parsed.to_string(),
                        downloaded_at_ms: now_ms(),
                    };
                    cache.insert(slug.clone(), entry.clone());
                    save_custom_icons_map(&state.data_dir, &cache)?;
                    return Ok(entry);
                }
                Err(err) => last_err = err,
            },
            Err(err) => last_err = err,
        }
    }

    Err(format!("Could not fetch '{slug}': {last_err}"))
}

#[tauri::command]
pub async fn add_activity_type(
    name: String,
    color_hex: String,
    icon: Option<String>,
    icon_path: Option<String>,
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
    let clean_icon = sanitize_material_icon(icon, &clean_name);
    let mut cache = load_custom_icons_map(&state.data_dir);
    let clean_icon_path = match icon_path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) {
        Some(raw_p) => {
            let clean_p = sanitize_svg_path_data(&raw_p)?;
            cache.entry(clean_icon.clone()).or_insert_with(|| CachedWebIconDto {
                id: clean_icon.clone(),
                label: human_activity_label(&clean_icon),
                path: clean_p.clone(),
                source_url: "offline-assigned".to_string(),
                downloaded_at_ms: now_ms(),
            });
            let _ = save_custom_icons_map(&state.data_dir, &cache);
            Some(clean_p)
        }
        None => cache.get(&clean_icon).map(|c| c.path.clone()),
    };
    let (owner, space) = identity_snapshot(&state).await;
    let ts = now_ms();
    let payload = ActivityTypePayload {
        name: clean_name.clone(),
        color_hex: clean_color.clone(),
        icon: Some(clean_icon),
        icon_path: clean_icon_path,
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
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.request_immediate_sync();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(ActivityTypeDto {
        id: node.id,
        label: human_activity_label(&payload.name),
        name: payload.name,
        color_hex: payload.color_hex,
        icon: payload.icon,
        icon_path: payload.icon_path,
        parent: payload.parent,
        context_group: payload.context_group,
    })
}

#[tauri::command]
pub async fn update_activity_type(
    name: String,
    new_name: Option<String>,
    color_hex: Option<String>,
    icon: Option<String>,
    icon_path: Option<String>,
    context_group: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActivityTypeDto, String> {
    crate::security::require_unlocked(&state).await?;
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Activity type name cannot be empty".to_string());
    }
    let clean_new_name = new_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let target_name = clean_new_name.clone().unwrap_or_else(|| clean_name.clone());
    if target_name.eq_ignore_ascii_case("unknown") && !clean_name.eq_ignore_ascii_case("unknown") {
        return Err("Cannot rename a block type to 'unknown'".to_string());
    }

    let (owner, space) = identity_snapshot(&state).await;
    let ts = now_ms();
    let mut cache = load_custom_icons_map(&state.data_dir);

    let updated_dto = {
        let db = state.db.lock().await;
        let nodes = db
            .list_nodes_by_kind("ActivityType", &space)
            .map_err(|e| e.to_string())?;
        if target_name != clean_name && !target_name.eq_ignore_ascii_case(&clean_name) {
            let clash = nodes.iter().any(|n| {
                serde_json::from_value::<ActivityTypePayload>(n.payload.clone())
                    .map(|p| p.name.eq_ignore_ascii_case(&target_name))
                    .unwrap_or(false)
            });
            if clash {
                return Err(format!(
                    "Block type '{target_name}' already exists — delete '{clean_name}' with '{target_name}' as inheritor to merge them."
                ));
            }
        }

        let mut matching: Vec<(Node, ActivityTypePayload)> = nodes
            .into_iter()
            .filter_map(|n| {
                serde_json::from_value::<ActivityTypePayload>(n.payload.clone())
                    .ok()
                    .filter(|p| p.name.eq_ignore_ascii_case(&clean_name))
                    .map(|p| (n, p))
            })
            .collect();
        matching.sort_by_key(|(n, _)| std::cmp::Reverse(n.updated_at));

        let extra_dups: Vec<String> = matching.iter().skip(1).map(|(n, _)| n.id.clone()).collect();
        let (node_id, created_at, mut payload) = match matching.into_iter().next() {
            Some((n, p)) => (n.id, n.created_at, p),
            None => (
                new_uuid_v7(),
                ts,
                ActivityTypePayload {
                    name: clean_name.clone(),
                    color_hex: "#6c63ff".to_string(),
                    icon: None,
                    icon_path: None,
                    parent: None,
                    context_group: None,
                },
            ),
        };
        payload.name = target_name.clone();

        if let Some(c) = color_hex.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            payload.color_hex = c;
        }
        if let Some(ref raw_icon) = icon {
            let clean_icon = sanitize_material_icon(Some(raw_icon.clone()), &target_name);
            payload.icon = Some(clean_icon.clone());
            if let Some(raw_p) = icon_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let clean_p = sanitize_svg_path_data(raw_p)?;
                cache.entry(clean_icon.clone()).or_insert_with(|| CachedWebIconDto {
                    id: clean_icon.clone(),
                    label: human_activity_label(&clean_icon),
                    path: clean_p.clone(),
                    source_url: "offline-assigned".to_string(),
                    downloaded_at_ms: ts,
                });
                let _ = save_custom_icons_map(&state.data_dir, &cache);
                payload.icon_path = Some(clean_p);
            } else {
                payload.icon_path = cache.get(&clean_icon).map(|c| c.path.clone());
            }
        } else {
            if payload.icon.is_none() {
                payload.icon = Some(
                    kronis_core::ontology::default_icon_for_activity(&target_name).to_string(),
                );
            }
            if let Some(raw_p) = icon_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                payload.icon_path = Some(sanitize_svg_path_data(raw_p)?);
            }
        }
        if let Some(g) = context_group {
            let trimmed = g.trim().to_string();
            payload.context_group = if trimmed.is_empty() { None } else { Some(trimmed) };
        }

        let node = Node {
            id: node_id.clone(),
            kind: "ActivityType".to_string(),
            space: space.clone(),
            owner: owner.clone(),
            created_at,
            updated_at: ts,
            deleted: false,
            payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
        };
        db.upsert_node(&node).map_err(|e| e.to_string())?;
        for dup_id in extra_dups {
            let _ = db.tombstone_node(&dup_id, ts);
        }
        if target_name != clean_name {
            db.reassign_activity_type_entries(&space, &clean_name, &target_name, ts)
                .map_err(|e| e.to_string())?;
        }
        ActivityTypeDto {
            id: node_id,
            label: human_activity_label(&payload.name),
            name: payload.name,
            color_hex: payload.color_hex,
            icon: payload.icon,
            icon_path: payload.icon_path,
            parent: payload.parent,
            context_group: payload.context_group,
        }
    };

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.request_immediate_sync();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(updated_dto)
}

#[tauri::command]
pub async fn delete_activity_type(
    name: String,
    inheritor: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    crate::security::require_unlocked(&state).await?;
    let clean_name = name.trim().to_string();
    let clean_inheritor = inheritor.trim().to_string();
    if clean_name.is_empty() {
        return Err("Block type name cannot be empty".to_string());
    }
    if clean_inheritor.is_empty() {
        return Err("A mandatory inheritor block type is required before deleting".to_string());
    }
    if clean_name.eq_ignore_ascii_case(&clean_inheritor) {
        return Err("Inheritor block type must be different from the deleted block type".to_string());
    }
    if clean_name.eq_ignore_ascii_case("unknown") {
        return Err("Built-in fallback type 'unknown' cannot be deleted".to_string());
    }

    let (_, space) = identity_snapshot(&state).await;
    let ts = now_ms();
    let migrated_count = {
        let db = state.db.lock().await;
        let nodes = db
            .list_nodes_by_kind("ActivityType", &space)
            .map_err(|e| e.to_string())?;
        let canonical_inheritor = nodes
            .iter()
            .filter_map(|n| serde_json::from_value::<ActivityTypePayload>(n.payload.clone()).ok())
            .find(|p| p.name.eq_ignore_ascii_case(&clean_inheritor))
            .map(|p| p.name)
            .ok_or_else(|| format!("Inheritor block type '{clean_inheritor}' not found"))?;

        let migrated = db
            .reassign_activity_type_entries(&space, &clean_name, &canonical_inheritor, ts)
            .map_err(|e| e.to_string())?;

        for n in nodes {
            if let Ok(p) = serde_json::from_value::<ActivityTypePayload>(n.payload)
                && p.name.eq_ignore_ascii_case(&clean_name)
            {
                db.tombstone_node(&n.id, ts).map_err(|e| e.to_string())?;
            }
        }
        migrated
    };

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.request_immediate_sync();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(migrated_count)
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
        let resolved_label = if effective_negative && clean_label.eq_ignore_ascii_case("Wrong label") {
            resolved_target
                .as_deref()
                .and_then(|tid| db.get_node(tid).ok().flatten())
                .and_then(|n| {
                    n.payload
                        .get("activity_type")
                        .or_else(|| n.payload.get("label"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                        .map(str::to_string)
                })
                .unwrap_or_else(|| clean_label.clone())
        } else {
            clean_label.clone()
        };

        let micro_id = new_uuid_v7();
        let payload = MicroLabelPayload {
            label: resolved_label,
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

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.request_immediate_sync();
    }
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

    let micro_id = format!("ml:inf:{node_id}");
    if inf_node.deleted
        && let Ok(Some(existing_verdict)) = db.find_inference_verdict(space, node_id)
        && let Ok(prev) = serde_json::from_value::<MicroLabelPayload>(existing_verdict.payload)
        && prev.is_negative == !accept
    {
        return Ok((existing_verdict.id, None));
    }

    db.tombstone_node(node_id, ts).map_err(|e| e.to_string())?;

    let existing_created = db
        .get_node(&micro_id)
        .ok()
        .flatten()
        .map(|n| n.created_at)
        .unwrap_or(ts);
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
        created_at: existing_created,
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
        let edge_id = format!("edge:inf:{node_id}");
        let edge_created = db
            .list_edges_to(node_id, space)
            .ok()
            .and_then(|edges| edges.into_iter().find(|e| e.id == edge_id).map(|e| e.created_at))
            .unwrap_or(ts);
        let edge = Edge {
            id: edge_id,
            kind: "inferred_from".to_string(),
            src: rec.id.clone(),
            dst: node_id.to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: edge_created,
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
pub async fn create_pairing_invite(
    ttl_minutes: Option<u32>,
    state: State<'_, AppState>,
) -> Result<PairingInviteDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (owner, space) = identity_snapshot(&state).await;
    let live = state.live.snapshot().await;
    let mesh_cfg = load_mesh_config_file(&state.data_dir);
    let hub_port = live
        .hub_addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .or_else(|| {
            mesh_cfg
                .hub_addr
                .rsplit_once(':')
                .and_then(|(_, p)| p.parse::<u16>().ok())
        })
        .unwrap_or(11210);
    let sync_port = live
        .sync_addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(11204);
    let ttl_ms = (ttl_minutes.unwrap_or(15).clamp(1, 1440) as i64) * 60_000;

    build_signed_invite(
        &state.signing_key,
        &state.node_id,
        &live.device_name,
        &live.device_kind,
        &owner,
        &space,
        sync_port,
        hub_port,
        now_ms(),
        ttl_ms,
    )
}

#[tauri::command]
pub async fn accept_pairing_invite(
    invite_input: String,
    custom_label: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AcceptPairingResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let now = now_ms();
    let payload = decode_and_verify_invite(&invite_input, now)?;
    let self_pk = pubkey_hex(&state.signing_key.verifying_key());
    if payload.pubkey_hex.eq_ignore_ascii_case(&self_pk) {
        return Err("Cannot pair this device with itself.".to_string());
    }

    let chosen_addr = pick_reachable_addr(&payload.addrs)
        .await
        .ok_or_else(|| "Pairing invite contains no usable addresses".to_string())?;
    let chosen_hub_addr = if let Some(host) = chosen_addr.split(':').next() {
        payload
            .hub_addrs
            .iter()
            .find(|h| h.starts_with(&format!("{host}:")))
            .cloned()
            .or_else(|| payload.hub_addrs.first().cloned())
    } else {
        payload.hub_addrs.first().cloned()
    };

    let label = custom_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&payload.device_name)
        .to_string();

    let mut cfg = load_mesh_config_file(&state.data_dir);
    let pk_lower = payload.pubkey_hex.trim().to_ascii_lowercase();
    if !cfg
        .trusted_pubkeys
        .iter()
        .any(|k| k.trim().eq_ignore_ascii_case(&pk_lower))
    {
        cfg.trusted_pubkeys.push(pk_lower.clone());
    }
    if let Some(existing) = cfg.peers.iter_mut().find(|p| {
        p.pubkey_hex
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case(&pk_lower))
            || p.addr == chosen_addr
    }) {
        existing.label = label.clone();
        existing.addr = chosen_addr.clone();
        existing.pubkey_hex = Some(pk_lower.clone());
    } else {
        cfg.peers.push(MeshPeerDto {
            id: new_uuid_v7(),
            label: label.clone(),
            addr: chosen_addr.clone(),
            added_at_ms: now,
            pubkey_hex: Some(pk_lower.clone()),
        });
    }
    save_mesh_config_file(&state.data_dir, &cfg)?;

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.refresh_space_authorization().await;
        state.live.wake_notify.notify_one();
    }

    // Attempt immediate verified CRDT sync over the chosen peer address
    let (_owner, space) = identity_snapshot(&state).await;
    let mut synced = false;
    let mut applied_changes = 0usize;
    let mut sync_error = None;
    match chosen_addr.parse::<std::net::SocketAddr>() {
        Ok(sock_addr) => {
            match tokio::time::timeout(
                std::time::Duration::from_secs(5),
                sync_bidirectional_shared(sock_addr, &space, 0, &state.signing_key, &state.db, None),
            )
            .await
            {
                Ok(Ok(res)) => {
                    synced = true;
                    applied_changes = res.applied_changes;
                    if applied_changes > 0 {
                        let db = state.db.lock().await;
                        let _ = db.merge_adjacent_same_type_blocks(&space, 60_000);
                    }
                }
                Ok(Err(e)) => {
                    sync_error = Some(e.to_string());
                }
                Err(_) => {
                    sync_error = Some("Paired cleanly, but peer sync timed out (is it online on this LAN?)".to_string());
                }
            }
        }
        Err(e) => {
            sync_error = Some(format!("invalid peer address '{chosen_addr}': {e}"));
        }
    }

    let _ = app.emit("kronis-updated", now_ms());
    Ok(AcceptPairingResultDto {
        paired_label: label,
        paired_addr: chosen_addr,
        hub_addr: chosen_hub_addr,
        pubkey_hex: pk_lower,
        synced,
        applied_changes,
        sync_error,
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
            "local".to_string()
        } else {
            settings.owner.trim().to_string()
        },
        space: if settings.space.trim().is_empty() {
            "private".to_string()
        } else {
            settings.space.trim().to_string()
        },
        display_name: if settings.display_name.trim().is_empty() {
            "Local User".to_string()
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
        ai_tier_override: settings.ai_tier_override.or(prev_settings.ai_tier_override),
        onboarding_completed: settings.onboarding_completed || prev_settings.onboarding_completed,
        selected_pack_id: settings.selected_pack_id.or(prev_settings.selected_pack_id),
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyOntologyPackResultDto {
    pub pack_id: String,
    pub pack_name: String,
    pub report: PackApplyReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompleteOnboardingInputDto {
    pub display_name: Option<String>,
    pub owner: Option<String>,
    pub theme_id: Option<String>,
    pub pack_id: Option<String>,
    pub location_zone: Option<String>,
    pub body_weight_kg: Option<f64>,
    pub gps_tracking_enabled: Option<bool>,
    pub ai_backend: Option<String>,
    pub static_home_zone: Option<StaticSafeZone>,
}

#[tauri::command]
pub async fn get_ai_runtime_status(state: State<'_, AppState>) -> Result<AiRuntimeStatusDto, String> {
    crate::security::require_unlocked(&state).await?;
    Ok(build_ai_runtime_status(&state.data_dir))
}

#[tauri::command]
pub async fn download_laya_model(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiRuntimeStatusDto, String> {
    crate::security::require_unlocked(&state).await?;
    let status = download_laya_model_files(&state.data_dir, &app).await?;
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.wake_notify.notify_one();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(status)
}

#[tauri::command]
pub async fn list_ontology_packs(state: State<'_, AppState>) -> Result<Vec<OntologyPack>, String> {
    crate::security::require_unlocked(&state).await?;
    Ok(load_wizard_packs())
}

#[tauri::command]
pub async fn apply_ontology_pack(
    pack_id: String,
    replace_unused: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyOntologyPackResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let packs = load_wizard_packs();
    let pack = packs
        .into_iter()
        .find(|p| p.id == pack_id.trim())
        .ok_or_else(|| format!("Unknown ontology pack '{pack_id}'"))?;

    let (owner, space) = identity_snapshot(&state).await;
    let report = {
        let db = state.db.lock().await;
        db.apply_ontology_pack(&owner, &space, &pack, replace_unused.unwrap_or(true))
            .map_err(|e| e.to_string())?
    };

    save_ontology_pack_to_dir(&state.data_dir, &pack)
        .map_err(|e| format!("failed saving ontology_pack.json: {e}"))?;

    let mut cfg = load_settings_file(&state.data_dir);
    cfg.selected_pack_id = Some(pack.id.clone());
    save_settings_file(&state.data_dir, &cfg)?;

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.wake_notify.notify_one();
    }
    let _ = app.emit("kronis-updated", now_ms());

    Ok(ApplyOntologyPackResultDto {
        pack_id: pack.id,
        pack_name: pack.name,
        report,
    })
}

#[tauri::command]
pub async fn complete_onboarding(
    input: CompleteOnboardingInputDto,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettingsDto, String> {
    crate::security::require_unlocked(&state).await?;
    let mut cfg = load_settings_file(&state.data_dir);

    if let Some(dn) = input.display_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cfg.display_name = dn.to_string();
    }
    if let Some(ow) = input.owner.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cfg.owner = ow.to_string();
    }
    if let Some(zone) = input
        .location_zone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.location_zone = zone.to_string();
    }
    if let Some(kg) = input.body_weight_kg.filter(|v| v.is_finite() && *v >= 20.0 && *v <= 300.0) {
        cfg.body_weight_kg = kg;
    }
    if let Some(gps) = input.gps_tracking_enabled {
        cfg.gps_tracking_enabled = gps;
    }
    if let Some(backend) = input
        .ai_backend
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.ai_backend = backend.to_string();
    }
    if let Some(home_zone) = input.static_home_zone
        && home_zone.lat.is_finite()
        && home_zone.lon.is_finite()
    {
        let label_lower = home_zone.name.trim().to_ascii_lowercase();
        cfg.static_zones
            .retain(|z| z.name.trim().to_ascii_lowercase() != label_lower);
        cfg.static_zones.push(home_zone);
    }

    if let Some(theme_id) = input
        .theme_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let ts = now_ms();
        let _ = crate::theme::write_local_theme_file(&state.data_dir, theme_id, ts);
        let db = state.db.lock().await;
        let _ = crate::theme::write_synced_theme(&db, &cfg.owner, &cfg.space, theme_id, ts);
    }

    if let Some(pack_id) = input
        .pack_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let packs = load_wizard_packs();
        if let Some(pack) = packs.into_iter().find(|p| p.id == pack_id) {
            let (owner, space) = (cfg.owner.clone(), cfg.space.clone());
            let db = state.db.lock().await;
            let replace_unused = !cfg.onboarding_completed;
            let _ = db.apply_ontology_pack(&owner, &space, &pack, replace_unused);
            let _ = save_ontology_pack_to_dir(&state.data_dir, &pack);
            cfg.selected_pack_id = Some(pack.id);
        }
    }

    cfg.onboarding_completed = true;
    save_settings_file(&state.data_dir, &cfg)?;

    {
        let mut owner_lock = state.owner.lock().await;
        *owner_lock = cfg.owner.clone();
    }
    {
        let mut space_lock = state.space.lock().await;
        *space_lock = cfg.space.clone();
    }
    {
        let mut live_owner = state.live.owner.lock().await;
        *live_owner = cfg.owner.clone();
    }
    {
        let mut live_space = state.live.space.lock().await;
        *live_space = cfg.space.clone();
    }

    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.refresh_space_authorization().await;
        state.live.wake_notify.notify_one();
    }
    let _ = app.emit("kronis-updated", now_ms());
    Ok(redact_settings_for_ui(cfg))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_sanitizes_svg_paths_offline() {
        let svg = r#"<svg viewBox="0 0 24 24"><path d="M12,2L2,22H22Z"/></svg>"#;
        let path = extract_svg_paths_from_xml(svg).unwrap();
        assert_eq!(path, "M12,2L2,22H22Z");
        assert!(sanitize_svg_path_data("M0,0 onclick=alert(1)").is_err());
        assert_eq!(
            extract_mdi_slug_from_page_url("https://pictogrammers.com/library/mdi/icon/dna/"),
            Some("dna".to_string())
        );
    }

    #[tokio::test]
    async fn blocks_private_and_non_https_icon_urls() {
        assert!(validate_public_https_svg_url("http://example.com/a.svg").await.is_err());
        assert!(validate_public_https_svg_url("https://127.0.0.1/a.svg").await.is_err());
        assert!(validate_public_https_svg_url("https://192.168.1.5/a.svg").await.is_err());
        assert!(validate_public_https_svg_url("https://localhost/a.svg").await.is_err());
    }
}
