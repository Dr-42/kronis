use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use chrono::{Local, TimeZone, Timelike};
use ed25519_dalek::SigningKey;
use kronis_ai::{
    build_system_one_request, evaluate_pattern_snapshot, extract_windows, load_choice_options,
    load_fusion_rules_from_dir, score_decision_candidates_with_rules, ContextSignals,
    DecisionScorer, FeatureVector, FeatureWindow, FeedbackRecord, SystemOneDecisionResponse,
    TelemetryEvent as AiEvent, WindowConfig,
};
use kronis_core::{
    fitness::{haversine_meters, is_valid_coord, is_workout_activity},
    types::{new_uuid_v7, now_ms},
    ActivityTypePayload, DevicePresencePayload, InferenceBand, InferencePayload, KronisDb,
    MicroLabelPayload, Node, RoutePoint,
};
use kronis_sync::{
    owner_handle_for_user_hash, pubkey_hex, serve_sync, sync_bidirectional_delta_shared,
    AccountRegistry, Space, SpaceKind, SyncServerState,
};
use kronis_telemetry_hub::{
    clear_pending_alert, handle_connection_with_trust, write_hub_hint, write_pending_alert,
    HubArcSpan,
    HubGpsHint, HubWatchQuickPick, PendingBlockAlert, TelemetryBatch, TelemetryEvent as HubEvent,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader as TokioBufReader},
    net::{TcpListener, TcpStream},
    sync::{Mutex, Notify},
};

use crate::{
    commands::{collect_activity_types_with_counts, human_activity_label, resolve_inference_in_db},
    context_probe::{detect_device_context, DetectedContext},
    health_analytics::upsert_local_health_rollups,
    sun::{cached_sun_hours_or_fallback, refresh_sun_cache},
    theme::{
        default_system_one_url, detect_ai_tier_and_role, fallback_ai_tier_for_device,
        load_mesh_config_file, load_settings_file, resolve_effective_theme,
        resolve_effective_watch_menu_mode, save_mesh_config_file, save_settings_file,
        MeshPeerDto, StaticSafeZone,
    },
};

const ROLLING_WINDOW_CAP: usize = 6_000;
const INFERENCE_DEDUP_MS: i64 = 60_000;
const STATE_HEARTBEAT_MS: i64 = 180_000;
const PRESENCE_WRITE_THROTTLE_MS: i64 = 15_000;
const PRESENCE_IDLE_THROTTLE_MS: i64 = 60_000;
const AI_HEARTBEAT_WRITE_THROTTLE_MS: i64 = 60_000;
const ANDROID_HEARTBEAT_SCREEN_OFF_MS: i64 = 600_000;
const AI_LEADER_TTL_MS: i64 = 120_000;
const PRIORITY_GRACE_MS: i64 = 8_000;
const AUTO_SYNC_INTERVAL_MS: i64 = 20_000;
const ANDROID_SYNC_FG_MS: i64 = 45_000;
const ANDROID_SYNC_BG_MS: i64 = 180_000;
const ANDROID_SYNC_SCREEN_OFF_MS: i64 = 600_000;

static ANDROID_SCREEN_ON: AtomicBool = AtomicBool::new(true);
static ANDROID_WIFI_CONNECTED: AtomicBool = AtomicBool::new(true);
static ANDROID_UI_FOREGROUND: AtomicBool = AtomicBool::new(false);

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn set_android_power_state(
    screen_on: bool,
    wifi_connected: bool,
    ui_foreground: bool,
) -> bool {
    let prev = ANDROID_SCREEN_ON.swap(screen_on, Ordering::Relaxed);
    ANDROID_WIFI_CONNECTED.store(wifi_connected, Ordering::Relaxed);
    ANDROID_UI_FOREGROUND.store(ui_foreground, Ordering::Relaxed);
    prev
}

fn is_private_or_lan_addr(addr: std::net::SocketAddr) -> bool {
    match addr.ip() {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetActiveBlock {
    pub id: String,
    pub activity_type: String,
    pub title: String,
    pub color_hex: String,
    pub start_ms: i64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetQuickLabel {
    pub name: String,
    pub label: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetArcSegment {
    pub activity_type: String,
    pub title: String,
    pub color_hex: String,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetGraphSlice {
    pub activity_type: String,
    pub label: String,
    pub color_hex: String,
    pub duration_ms: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetDaySegment {
    pub activity_type: String,
    pub color_hex: String,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetDayBar {
    pub day_label: String,
    pub total_ms: i64,
    pub segments: Vec<WidgetDaySegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetStatusResponse {
    pub online: bool,
    pub now_ms: i64,
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub location_zone: String,
    pub active_block: Option<WidgetActiveBlock>,
    pub pending_alert: Option<BlockAlertDto>,
    pub priority_device_name: Option<String>,
    pub latest_hr_bpm: Option<f64>,
    pub latest_battery_pct: Option<f64>,
    pub latest_motion_pattern: Option<String>,
    pub total_events: u64,
    pub quick_labels: Vec<WidgetQuickLabel>,
    pub window_start_ms: i64,
    pub window_end_ms: i64,
    pub sunrise_frac: f64,
    pub sunset_frac: f64,
    pub sunrise_label: String,
    pub sunset_label: String,
    pub arc_blocks: Vec<WidgetArcSegment>,
    pub graph_breakdown: Vec<WidgetGraphSlice>,
    pub graph_days: Vec<WidgetDayBar>,
    pub daily_steps: u64,
    pub daily_kcal: f64,
    pub workout_active: bool,
    pub gps_tracking_enabled: bool,
    pub phone_gps_active: bool,
    pub gps_suppressed: bool,
    pub static_zone: Option<String>,
    pub static_zones: Vec<StaticSafeZone>,
}

const WIDGET_HTTP_ADDR: &str = "127.0.0.1:11214";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DevicePresenceDto {
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub last_active_ms: i64,
    pub is_self: bool,
    pub is_priority: bool,
    pub sync_addr: Option<String>,
    #[serde(default)]
    pub ai_tier: u16,
    #[serde(default)]
    pub is_ai_leader: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MeshTelemetryContext {
    pub captured_at_ms: i64,
    #[serde(default)]
    pub app_changed_at_ms: i64,
    pub location_zone: String,
    pub active_app: Option<String>,
    pub screen_locked: bool,
    pub digital_absent: bool,
    pub is_night: bool,
    #[serde(default)]
    pub windows: Vec<FeatureWindow>,
}

#[derive(Debug, Clone)]
struct ElectedAiLeader {
    device_id: String,
    device_name: String,
    ai_tier: u16,
    self_tier: u16,
    is_self: bool,
    remote_contexts: Vec<(i64, MeshTelemetryContext)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockAlertDto {
    pub inference_id: String,
    pub label: String,
    pub title: String,
    pub from_label: Option<String>,
    pub confidence: f32,
    pub band: String,
    pub evidence: Vec<String>,
    pub priority_device_id: Option<String>,
    pub priority_device_name: Option<String>,
    pub priority_device_kind: Option<String>,
    pub priority_last_active_ms: Option<i64>,
    pub is_this_device_priority: bool,
    pub created_at_ms: i64,
    pub first_seen_local_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PatternCandidateDto {
    pub label: String,
    pub score: f32,
    pub support_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LiveTelemetryDto {
    pub hub_running: bool,
    pub hub_addr: String,
    pub hub_error: Option<String>,
    pub sync_running: bool,
    pub sync_addr: String,
    pub sync_error: Option<String>,
    pub total_batches: u64,
    pub total_events: u64,
    pub last_batch_ms: Option<i64>,
    pub last_device_id: Option<String>,
    pub latest_hr_bpm: Option<f64>,
    pub latest_steps: Option<f64>,
    pub latest_battery_pct: Option<f64>,
    pub latest_worn: Option<bool>,
    pub latest_motion_pattern: Option<String>,
    pub latest_windows_count: usize,
    pub latest_clusters_count: usize,
    pub context_zone: String,
    pub context_app: Option<String>,
    pub screen_locked: bool,
    pub digital_absent: bool,
    pub last_inference_label: Option<String>,
    pub last_inference_band: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub priority_device_id: Option<String>,
    pub priority_device_name: Option<String>,
    pub pending_alert: Option<BlockAlertDto>,
    pub devices: Vec<DevicePresenceDto>,
    #[serde(default)]
    pub active_theme: Option<String>,
    #[serde(default)]
    pub active_cluster_id: Option<String>,
    #[serde(default)]
    pub ai_backend: Option<String>,
    #[serde(default)]
    pub top_pattern_matches: Vec<PatternCandidateDto>,
    #[serde(default)]
    pub self_ai_tier: u16,
    #[serde(default)]
    pub ai_leader_device_id: Option<String>,
    #[serde(default)]
    pub ai_leader_device_name: Option<String>,
    #[serde(default)]
    pub ai_leader_tier: Option<u16>,
    #[serde(default)]
    pub is_this_device_ai_leader: bool,
}

pub struct LiveRuntime {
    pub data_dir: PathBuf,
    pub db: Arc<Mutex<KronisDb>>,
    pub owner: Arc<Mutex<String>>,
    pub space: Arc<Mutex<String>>,
    pub signing_key: Arc<SigningKey>,
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub status: Arc<Mutex<LiveTelemetryDto>>,
    pub wake_notify: Arc<Notify>,
    pub sync_state: Arc<Mutex<Option<SyncServerState>>>,
    file_offsets: Mutex<HashMap<PathBuf, u64>>,
    rolling_events: Mutex<VecDeque<AiEvent>>,
    last_inference_by_label: Mutex<HashMap<String, i64>>,
    last_ai_signature: Mutex<(String, i64)>,
    presence_last_write_ms: Mutex<HashMap<String, i64>>,
    last_ai_heartbeat_ms: Mutex<i64>,
    local_telemetry_context: Mutex<Option<MeshTelemetryContext>>,
    alert_first_seen_ms: Mutex<HashMap<String, i64>>,
    alert_notified_os: Mutex<HashSet<String>>,
    active_linux_notifs: Mutex<HashMap<String, u32>>,
    last_peer_sync_ms: Mutex<i64>,
    sync_now_requested: AtomicBool,
    peer_backoff_until_ms: Mutex<HashMap<String, i64>>,
    peer_fail_counts: Mutex<HashMap<String, u32>>,
    sync_cursors: Mutex<HashMap<String, (i64, i64)>>,
    last_hub_hint_json: Mutex<String>,
    last_hub_hint_ms: Mutex<i64>,
    last_phone_gps_ms: Mutex<i64>,
    last_known_coord: Mutex<Option<(f64, f64, i64)>>,
    system_one_ready_cache: Mutex<(bool, i64)>,
    system_one_client: reqwest::Client,
    app_handle: std::sync::Mutex<Option<AppHandle>>,
}

impl LiveRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        data_dir: PathBuf,
        db: Arc<Mutex<KronisDb>>,
        owner: Arc<Mutex<String>>,
        space: Arc<Mutex<String>>,
        signing_key: Arc<SigningKey>,
        device_id: String,
        device_name: String,
        device_kind: String,
        hub_addr: String,
        location_zone: String,
    ) -> Arc<Self> {
        let _ = crate::security::load_or_create_ipc_token(&data_dir);
        let initial_offsets = load_telemetry_offsets(&data_dir);
        let initial_cursors = load_sync_cursors(&data_dir);
        let initial = LiveTelemetryDto {
            hub_addr,
            sync_addr: "0.0.0.0:11204".to_string(),
            context_zone: location_zone,
            device_id: device_id.clone(),
            device_name: device_name.clone(),
            device_kind: device_kind.clone(),
            ..Default::default()
        };
        Arc::new(Self {
            data_dir,
            db,
            owner,
            space,
            signing_key,
            device_id,
            device_name,
            device_kind,
            status: Arc::new(Mutex::new(initial)),
            wake_notify: Arc::new(Notify::new()),
            sync_state: Arc::new(Mutex::new(None)),
            file_offsets: Mutex::new(initial_offsets),
            rolling_events: Mutex::new(VecDeque::with_capacity(ROLLING_WINDOW_CAP)),
            last_inference_by_label: Mutex::new(HashMap::new()),
            last_ai_signature: Mutex::new((String::new(), 0)),
            presence_last_write_ms: Mutex::new(HashMap::new()),
            last_ai_heartbeat_ms: Mutex::new(0),
            local_telemetry_context: Mutex::new(None),
            alert_first_seen_ms: Mutex::new(HashMap::new()),
            alert_notified_os: Mutex::new(HashSet::new()),
            active_linux_notifs: Mutex::new(HashMap::new()),
            last_peer_sync_ms: Mutex::new(0),
            sync_now_requested: AtomicBool::new(false),
            peer_backoff_until_ms: Mutex::new(HashMap::new()),
            peer_fail_counts: Mutex::new(HashMap::new()),
            sync_cursors: Mutex::new(initial_cursors),
            last_hub_hint_json: Mutex::new(String::new()),
            last_hub_hint_ms: Mutex::new(0),
            last_phone_gps_ms: Mutex::new(0),
            last_known_coord: Mutex::new(None),
            system_one_ready_cache: Mutex::new((false, 0)),
            system_one_client: reqwest::Client::builder()
                .timeout(Duration::from_millis(2_500))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            app_handle: std::sync::Mutex::new(None),
        })
    }

    pub fn set_app_handle(&self, app: Option<AppHandle>) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = app;
        }
    }

    pub fn clone_app_handle(&self) -> Option<AppHandle> {
        self.app_handle.lock().ok().and_then(|g| g.clone())
    }

    pub fn request_immediate_sync(&self) {
        self.sync_now_requested.store(true, Ordering::Release);
        self.wake_notify.notify_one();
    }

    pub fn emit_event<S: Serialize + Clone>(&self, event: &str, payload: &S) {
        if cfg!(target_os = "android")
            && event == "kronis-updated"
            && (!ANDROID_SCREEN_ON.load(Ordering::Relaxed)
                || !ANDROID_UI_FOREGROUND.load(Ordering::Relaxed))
        {
            return;
        }
        if let Some(app) = self.clone_app_handle() {
            let _ = app.emit(event, payload.clone());
        }
    }

    pub async fn snapshot(&self) -> LiveTelemetryDto {
        self.status.lock().await.clone()
    }

    pub async fn refresh_synced_theme(&self) -> bool {
        let owner = self.owner.lock().await.clone();
        let space = self.space.lock().await.clone();
        let effective = {
            let db = self.db.lock().await;
            resolve_effective_theme(&self.data_dir, &db, &owner, &space)
        };
        let mut st = self.status.lock().await;
        let changed = st.active_theme.as_deref() != Some(effective.as_str());
        st.active_theme = Some(effective);
        changed
    }

    pub async fn refresh_space_authorization(&self) {
        let Some(sync_state) = self.sync_state.lock().await.clone() else {
            return;
        };
        let cfg = load_mesh_config_file(&self.data_dir);
        let owner_name = self.owner.lock().await.clone();
        let space_name = self.space.lock().await.clone();
        let owner_pk = pubkey_hex(&self.signing_key.verifying_key());

        sync_state
            .register_space(
                Space {
                    id: space_name.clone(),
                    name: space_name.clone(),
                    kind: SpaceKind::Private,
                    owner_user_hash: owner_name,
                    owner_pubkey_hex: owner_pk.clone(),
                    member_pubkeys: cfg.trusted_pubkeys.clone(),
                },
                vec![],
                Some(self.db.clone()),
            )
            .await;

        // Multi-user isolation: register every locally linked Google/offline user space separately.
        if let Ok(reg) = AccountRegistry::load(&self.data_dir.join("accounts.json")) {
            for acc in reg.accounts {
                if acc.space_id == space_name {
                    continue;
                }
                let user_owner = owner_handle_for_user_hash(&acc.user_hash);
                sync_state
                    .register_space(
                        Space {
                            id: acc.space_id.clone(),
                            name: acc.space_id,
                            kind: SpaceKind::Private,
                            owner_user_hash: user_owner,
                            owner_pubkey_hex: owner_pk.clone(),
                            member_pubkeys: cfg.trusted_pubkeys.clone(),
                        },
                        vec![],
                        Some(self.db.clone()),
                    )
                    .await;
            }
        }
    }

    async fn check_local_system_one_ready(&self, settings: &crate::theme::AppSettingsDto) -> bool {
        if settings.ai_backend == "pattern_fusion" {
            return false;
        }
        let now = now_ms();
        let cache_ttl_ms = if cfg!(target_os = "android") && !ANDROID_SCREEN_ON.load(Ordering::Relaxed)
        {
            300_000
        } else {
            30_000
        };
        {
            let guard = self.system_one_ready_cache.lock().await;
            if guard.1 > 0 && (now - guard.1) < cache_ttl_ms {
                return guard.0;
            }
        }
        #[cfg(not(target_os = "android"))]
        let native_ready = kronis_ai::resolve_laya_model_dir(Some(&self.data_dir)).is_some()
            && kronis_ai::laya_native::resolve_onnxruntime_dylib_path(Some(&self.data_dir))
                .is_some();
        #[cfg(target_os = "android")]
        let native_ready = false;

        let ready = if native_ready {
            true
        } else {
            let base_url = settings
                .system_one_url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty() && u.starts_with("http"))
                .filter(|u| {
                    !cfg!(target_os = "android")
                        || (!u.contains("127.0.0.1:8090") && !u.contains("localhost:8090"))
                })
                .map(str::to_string)
                .or_else(|| {
                    if cfg!(target_os = "android") {
                        None
                    } else {
                        default_system_one_url()
                    }
                });
            if let Some(u) = base_url {
                let health_url = u
                    .strip_suffix("/v1/systemone")
                    .map(|b| format!("{b}/health"))
                    .unwrap_or_else(|| format!("{}/health", u.trim_end_matches('/')));
                match tokio::time::timeout(
                    Duration::from_millis(400),
                    self.system_one_client.get(health_url).send(),
                )
                .await
                {
                    Ok(Ok(resp)) if resp.status().is_success() => resp
                        .json::<Value>()
                        .await
                        .ok()
                        .and_then(|v| v.get("ready").and_then(Value::as_bool))
                        .unwrap_or(false),
                    _ => false,
                }
            } else {
                false
            }
        };
        *self.system_one_ready_cache.lock().await = (ready, now);
        ready
    }

    pub async fn touch_device_presence(
        &self,
        device_id: &str,
        device_name: &str,
        device_kind: &str,
        sync_addr: Option<String>,
        force: bool,
    ) -> bool {
        let now = now_ms();
        if !force {
            let throttle_ms = if cfg!(target_os = "android") && device_id == self.device_id {
                if ANDROID_UI_FOREGROUND.load(Ordering::Relaxed) {
                    60_000
                } else {
                    180_000
                }
            } else {
                PRESENCE_IDLE_THROTTLE_MS
            };
            let guard = self.presence_last_write_ms.lock().await;
            if let Some(&prev) = guard.get(device_id)
                && now - prev < throttle_ms
            {
                return false;
            }
        } else if !cfg!(target_os = "android") {
            let guard = self.presence_last_write_ms.lock().await;
            if let Some(&prev) = guard.get(device_id)
                && now - prev < PRESENCE_WRITE_THROTTLE_MS
            {
                return false;
            }
        }

        let owner = self.owner.lock().await.clone();
        let space = self.space.lock().await.clone();
        let settings = load_settings_file(&self.data_dir);
        let (ai_tier, ai_role) = if device_id == self.device_id {
            detect_ai_tier_and_role(&settings, device_kind, device_name)
        } else {
            fallback_ai_tier_for_device(device_kind, device_name)
        };
        let telemetry_context = if device_id == self.device_id {
            self.local_telemetry_context
                .lock()
                .await
                .as_ref()
                .and_then(|c| serde_json::to_value(c).ok())
        } else {
            None
        };
        let existing_hb = if device_id == self.device_id {
            Some(now)
        } else {
            let db = self.db.lock().await;
            db.get_node(&format!("presence-{owner}-{device_id}"))
                .ok()
                .flatten()
                .and_then(|n| serde_json::from_value::<DevicePresencePayload>(n.payload).ok())
                .and_then(|p| p.ai_heartbeat_ms)
        };
        let sys1_ready = if device_id == self.device_id {
            Some(self.check_local_system_one_ready(&settings).await)
        } else {
            None
        };
        let payload = DevicePresencePayload {
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            device_kind: device_kind.to_string(),
            last_active_ms: now,
            sync_addr,
            location_zone: Some(settings.location_zone),
            ai_tier: Some(ai_tier),
            ai_role: Some(ai_role.to_string()),
            ai_heartbeat_ms: existing_hb,
            system_one_ready: sys1_ready,
            telemetry_context,
        };
        let Ok(val) = serde_json::to_value(&payload) else {
            return false;
        };
        let node = Node {
            id: format!("presence-{owner}-{device_id}"),
            kind: "DevicePresence".to_string(),
            space,
            owner,
            created_at: now,
            updated_at: now,
            deleted: false,
            payload: val,
        };
        let ok = {
            let db = self.db.lock().await;
            db.upsert_node(&node).is_ok()
        };
        if ok {
            self.presence_last_write_ms
                .lock()
                .await
                .insert(device_id.to_string(), now);
            if device_id == self.device_id {
                *self.last_ai_heartbeat_ms.lock().await = now;
            }
        }
        ok
    }

    async fn refresh_local_telemetry_context(&self, ctx: &DetectedContext) -> bool {
        let now = now_ms();
        let events: Vec<AiEvent> = {
            let mut buf = self.rolling_events.lock().await;
            let cutoff = now - 900_000;
            while let Some(front) = buf.front() {
                if front.ts_ms < cutoff {
                    buf.pop_front();
                } else {
                    break;
                }
            }
            buf.iter().cloned().collect()
        };
        let mut windows = if !events.is_empty() {
            extract_windows(
                &events,
                &WindowConfig {
                    window_ms: 5_000,
                    step_ms: 2_500,
                },
            )
            .unwrap_or_default()
        } else {
            Vec::new()
        };
        if windows.len() > 4 {
            let drop_cnt = windows.len() - 4;
            windows.drain(0..drop_cnt);
        }
        let digital_absent = ctx.screen_locked || ctx.active_app.is_none();
        let mut guard = self.local_telemetry_context.lock().await;
        let app_changed_at_ms = match guard.as_ref() {
            Some(prev)
                if prev.active_app == ctx.active_app
                    && prev.screen_locked == ctx.screen_locked
                    && prev.app_changed_at_ms > 0 =>
            {
                prev.app_changed_at_ms
            }
            _ => now,
        };
        let next = MeshTelemetryContext {
            captured_at_ms: now,
            app_changed_at_ms,
            location_zone: ctx.location_zone.clone(),
            active_app: ctx.active_app.clone(),
            screen_locked: ctx.screen_locked,
            digital_absent,
            is_night: ctx.is_night,
            windows,
        };
        let meaningful_change = match guard.as_ref() {
            None => true,
            Some(prev) => {
                prev.active_app != next.active_app
                    || prev.screen_locked != next.screen_locked
                    || prev.location_zone != next.location_zone
                    || prev.windows.len() != next.windows.len()
                    || prev.windows.last().map(|w| w.end_ms) != next.windows.last().map(|w| w.end_ms)
            }
        };
        *guard = Some(next);
        meaningful_change
    }

    async fn touch_ai_heartbeat_if_due(&self, force: bool) -> bool {
        let now = now_ms();
        if !force {
            let throttle_ms = if cfg!(target_os = "android") {
                if ANDROID_SCREEN_ON.load(Ordering::Relaxed) {
                    180_000
                } else {
                    ANDROID_HEARTBEAT_SCREEN_OFF_MS
                }
            } else {
                AI_HEARTBEAT_WRITE_THROTTLE_MS
            };
            let prev = *self.last_ai_heartbeat_ms.lock().await;
            if now - prev < throttle_ms {
                return false;
            }
        }
        let owner = self.owner.lock().await.clone();
        let space = self.space.lock().await.clone();
        let settings = load_settings_file(&self.data_dir);
        let (ai_tier, ai_role) =
            detect_ai_tier_and_role(&settings, &self.device_kind, &self.device_name);
        let telemetry_context = self
            .local_telemetry_context
            .lock()
            .await
            .as_ref()
            .and_then(|c| serde_json::to_value(c).ok());
        let node_id = format!("presence-{owner}-{}", self.device_id);
        let ok = {
            let db = self.db.lock().await;
            let existing = db
                .get_node(&node_id)
                .ok()
                .flatten()
                .and_then(|n| serde_json::from_value::<DevicePresencePayload>(n.payload).ok());
            let prev_last_active = existing.as_ref().map(|p| p.last_active_ms).unwrap_or(now);
            let prev_sync_addr = existing
                .and_then(|p| p.sync_addr)
                .or_else(|| Some("0.0.0.0:11204".to_string()));
            let sys1_ready = self.check_local_system_one_ready(&settings).await;
            let payload = DevicePresencePayload {
                device_id: self.device_id.clone(),
                device_name: self.device_name.clone(),
                device_kind: self.device_kind.clone(),
                last_active_ms: prev_last_active,
                sync_addr: prev_sync_addr,
                location_zone: Some(settings.location_zone),
                ai_tier: Some(ai_tier),
                ai_role: Some(ai_role.to_string()),
                ai_heartbeat_ms: Some(now),
                system_one_ready: Some(sys1_ready),
                telemetry_context,
            };
            let Ok(val) = serde_json::to_value(&payload) else {
                return false;
            };
            let node = Node {
                id: node_id,
                kind: "DevicePresence".to_string(),
                space,
                owner,
                created_at: now,
                updated_at: now,
                deleted: false,
                payload: val,
            };
            db.upsert_node(&node).is_ok()
        };
        if ok {
            *self.last_ai_heartbeat_ms.lock().await = now;
        }
        ok
    }

    async fn elect_ai_leader(&self) -> ElectedAiLeader {
        let now = now_ms();
        let space = self.space.lock().await.clone();
        let settings = load_settings_file(&self.data_dir);
        let (self_tier, _) =
            detect_ai_tier_and_role(&settings, &self.device_kind, &self.device_name);
        let self_sys1 = self.check_local_system_one_ready(&settings).await;

        let presence_nodes = {
            let db = self.db.lock().await;
            db.list_nodes_by_kind("DevicePresence", &space)
                .unwrap_or_default()
        };

        let mut candidates: Vec<(bool, u16, String, String)> = vec![(
            self_sys1,
            self_tier,
            self.device_id.clone(),
            self.device_name.clone(),
        )];
        let mut remote_contexts: Vec<(i64, MeshTelemetryContext)> = Vec::new();

        for node in presence_nodes {
            let Ok(p) = serde_json::from_value::<DevicePresencePayload>(node.payload) else {
                continue;
            };
            if p.device_id == self.device_id {
                continue;
            }
            let hb = p.ai_heartbeat_ms.unwrap_or(p.last_active_ms);
            if now - hb > AI_LEADER_TTL_MS {
                continue;
            }
            if let Some(ctx_val) = p.telemetry_context
                && let Ok(ctx) = serde_json::from_value::<MeshTelemetryContext>(ctx_val)
                && now - ctx.captured_at_ms <= 90_000
            {
                remote_contexts.push((p.last_active_ms.max(ctx.captured_at_ms), ctx));
            }
            if p.sync_addr.is_some() || p.ai_heartbeat_ms.is_some() {
                let tier = p.ai_tier.unwrap_or_else(|| {
                    fallback_ai_tier_for_device(&p.device_kind, &p.device_name).0
                });
                if tier > 10 {
                    candidates.push((
                        p.system_one_ready.unwrap_or(false),
                        tier,
                        p.device_id,
                        p.device_name,
                    ));
                }
            }
        }

        // Prefer nodes with System-1 Laya loaded, then NixOS GPU 300 > Phone NPU 200 > Desktop CPU 100.
        candidates.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let (_sys1, leader_tier, leader_id, leader_name) = candidates.into_iter().next().unwrap_or((
            self_sys1,
            self_tier,
            self.device_id.clone(),
            self.device_name.clone(),
        ));
        remote_contexts.sort_by_key(|a| std::cmp::Reverse(a.0));

        ElectedAiLeader {
            is_self: leader_id == self.device_id,
            device_id: leader_id,
            device_name: leader_name,
            ai_tier: leader_tier,
            self_tier,
            remote_contexts,
        }
    }

    pub async fn sync_peers_now(&self) -> usize {
        let cfg = load_mesh_config_file(&self.data_dir);
        if cfg.peers.is_empty() {
            return 0;
        }
        let now = now_ms();
        let wifi_up = !cfg!(target_os = "android") || ANDROID_WIFI_CONNECTED.load(Ordering::Relaxed);
        let space = self.space.lock().await.clone();
        let mut applied_total = 0usize;
        let mut last_err: Option<String> = None;

        for peer in cfg.peers {
            let trimmed = peer.addr.trim();
            if trimmed.is_empty() {
                continue;
            }
            if cfg!(target_os = "android")
                && let Some(&until_ms) = self.peer_backoff_until_ms.lock().await.get(trimmed)
                && now < until_ms
            {
                continue;
            }
            let addr = match trimmed.parse::<std::net::SocketAddr>() {
                Ok(a) => a,
                Err(_) => {
                    if !wifi_up && trimmed.contains(".local") {
                        continue;
                    }
                    let Ok(mut addrs) = tokio::net::lookup_host(trimmed).await else {
                        last_err = Some(format!("lookup_host failed for {trimmed}"));
                        continue;
                    };
                    let Some(a) = addrs.next() else {
                        last_err = Some(format!("no addr resolved for {trimmed}"));
                        continue;
                    };
                    a
                }
            };
            // Never wake cellular modem to probe private LAN IPs while away from Wi-Fi.
            if !wifi_up && is_private_or_lan_addr(addr) {
                continue;
            }
            let stable_cursor_key = peer_cursor_key(&peer, &space);
            let legacy_cursor_key = format!("{trimmed}::{space}");
            let (since_local, since_remote) = {
                let db = self.db.lock().await;
                let has_ghosts = db.has_partial_ghost_nodes(&space).unwrap_or(false);
                drop(db);
                if has_ghosts {
                    (0, 0)
                } else {
                    let cursors = self.sync_cursors.lock().await;
                    cursors
                        .get(&stable_cursor_key)
                        .or_else(|| cursors.get(&legacy_cursor_key))
                        .copied()
                        .unwrap_or((0, 0))
                }
            };
            let res = tokio::time::timeout(
                Duration::from_secs(3),
                sync_bidirectional_delta_shared(
                    addr,
                    &space,
                    since_remote,
                    since_local,
                    &self.signing_key,
                    &self.db,
                    peer.pubkey_hex.as_deref().filter(|s| !s.trim().is_empty()),
                ),
            )
            .await;
            match res {
                Ok(Ok((sync_res, local_ver_before))) => {
                    applied_total += sync_res.applied_changes;
                    self.peer_fail_counts.lock().await.remove(trimmed);
                    self.peer_backoff_until_ms.lock().await.remove(trimmed);
                    let active_cursor_key = if peer
                        .pubkey_hex
                        .as_deref()
                        .map(|s| s.trim().is_empty())
                        .unwrap_or(true)
                        && !sync_res.peer_pubkey.trim().is_empty()
                    {
                        let _ = backfill_mesh_peer_pubkey(
                            &self.data_dir,
                            trimmed,
                            &sync_res.peer_pubkey,
                        );
                        format!(
                            "pk:{}::{space}",
                            sync_res.peer_pubkey.trim().to_ascii_lowercase()
                        )
                    } else {
                        stable_cursor_key
                    };
                    let next_cursor = (local_ver_before, sync_res.max_db_version);
                    let mut cursors = self.sync_cursors.lock().await;
                    let removed_legacy = active_cursor_key != legacy_cursor_key
                        && cursors.remove(&legacy_cursor_key).is_some();
                    if removed_legacy || cursors.get(&active_cursor_key).copied() != Some(next_cursor)
                    {
                        cursors.insert(active_cursor_key, next_cursor);
                        save_sync_cursors(&self.data_dir, &cursors);
                    }
                }
                Ok(Err(e)) => {
                    last_err = Some(format!("{trimmed}: {e}"));
                    let mut fails = self.peer_fail_counts.lock().await;
                    let cnt = fails.entry(trimmed.to_string()).or_insert(0);
                    *cnt = cnt.saturating_add(1);
                    let wait_ms = (15_000i64 * (1i64 << (*cnt).min(4))).min(300_000);
                    drop(fails);
                    self.peer_backoff_until_ms
                        .lock()
                        .await
                        .insert(trimmed.to_string(), now + wait_ms);
                }
                Err(_) => {
                    last_err = Some(format!("{trimmed}: timeout"));
                    let mut fails = self.peer_fail_counts.lock().await;
                    let cnt = fails.entry(trimmed.to_string()).or_insert(0);
                    *cnt = cnt.saturating_add(1);
                    let wait_ms = (15_000i64 * (1i64 << (*cnt).min(4))).min(300_000);
                    drop(fails);
                    self.peer_backoff_until_ms
                        .lock()
                        .await
                        .insert(trimmed.to_string(), now + wait_ms);
                }
            }
        }
        {
            let mut st = self.status.lock().await;
            if applied_total > 0 {
                st.sync_error = None;
            } else if let Some(err) = last_err {
                st.sync_error = Some(err);
            }
        }
        if applied_total > 0 {
            let db = self.db.lock().await;
            let _ = db.merge_adjacent_same_type_blocks(&space, 60_000);
        }
        *self.last_peer_sync_ms.lock().await = now_ms();
        applied_total
    }

    pub async fn dismiss_os_notifications_except(&self, keep_inf_id: Option<&str>) {
        let mut to_close: Vec<u32> = Vec::new();
        {
            let mut active = self.active_linux_notifs.lock().await;
            let keys: Vec<String> = active
                .keys()
                .filter(|k| Some(k.as_str()) != keep_inf_id)
                .cloned()
                .collect();
            for k in keys {
                if let Some(nid) = active.remove(&k)
                    && nid > 0
                {
                    to_close.push(nid);
                }
            }
        }
        #[cfg(all(target_os = "linux", not(target_os = "android")))]
        for nid in to_close {
            let nid_str = nid.to_string();
            tokio::spawn(async move {
                let _ = tokio::process::Command::new("gdbus")
                    .args([
                        "call",
                        "--session",
                        "--dest",
                        "org.freedesktop.Notifications",
                        "--object-path",
                        "/org/freedesktop/Notifications",
                        "--method",
                        "org.freedesktop.Notifications.CloseNotification",
                        &nid_str,
                    ])
                    .output()
                    .await;
            });
        }
        #[cfg(not(all(target_os = "linux", not(target_os = "android"))))]
        let _ = to_close;
    }

    pub async fn broadcast_alert_resolution(self: &Arc<Self>) {
        clear_pending_alert(&self.data_dir);
        self.dismiss_os_notifications_except(None).await;
        let _ = self.evaluate_priority_alert().await;
        let _ = self.sync_peers_now().await;
        let _ = self.evaluate_priority_alert().await;
        self.emit_event("kronis-updated", &now_ms());
    }

    pub async fn run_once(
        self: &Arc<Self>,
        force_inference: bool,
    ) -> Result<LiveTelemetryDto, String> {
        let (batch_count, _event_count, created_from_watch) =
            self.ingest_new_jsonl_lines().await;
        let ctx = detect_device_context(&self.data_dir, ANDROID_SCREEN_ON.load(Ordering::Relaxed)).await;
        let ctx_changed = self.refresh_local_telemetry_context(&ctx).await;

        let mut presence_dirty = false;
        if !ctx.screen_locked && ctx.active_app.is_some() {
            presence_dirty |= self
                .touch_device_presence(
                    &self.device_id,
                    &self.device_name,
                    &self.device_kind,
                    Some("0.0.0.0:11204".to_string()),
                    ctx_changed,
                )
                .await;
        } else {
            // Keep AI liveness & telemetry context synced cleanly without bumping active UI priority.
            presence_dirty |= self.touch_ai_heartbeat_if_due(ctx_changed).await;
        }

        let updated_inference = self
            .evaluate_ai(ctx, force_inference || batch_count > 0 || ctx_changed, force_inference)
            .await;

        let sync_interval = if cfg!(target_os = "android") {
            if !ANDROID_SCREEN_ON.load(Ordering::Relaxed) {
                ANDROID_SYNC_SCREEN_OFF_MS
            } else if ANDROID_UI_FOREGROUND.load(Ordering::Relaxed) {
                ANDROID_SYNC_FG_MS
            } else {
                ANDROID_SYNC_BG_MS
            }
        } else {
            AUTO_SYNC_INTERVAL_MS
        };
        let now = now_ms();
        let manual_sync_requested = self.sync_now_requested.swap(false, Ordering::AcqRel);
        let sync_for_presence = presence_dirty
            && (!cfg!(target_os = "android")
                || ANDROID_UI_FOREGROUND.load(Ordering::Relaxed)
                || ctx_changed);
        let should_sync = manual_sync_requested
            || created_from_watch
            || updated_inference
            || sync_for_presence
            || (now - *self.last_peer_sync_ms.lock().await >= sync_interval);
        let synced_changes = if should_sync {
            self.sync_peers_now().await
        } else {
            0
        };

        let alert_changed = self.evaluate_priority_alert().await;
        let hint_interval_ms = if cfg!(target_os = "android") { 120_000 } else { 30_000 };
        let hint_due = {
            let prev = *self.last_hub_hint_ms.lock().await;
            now - prev >= hint_interval_ms
        };
        if created_from_watch
            || updated_inference
            || synced_changes > 0
            || alert_changed
            || hint_due
        {
            self.refresh_gps_hub_hint().await;
        }
        let theme_changed = self.refresh_synced_theme().await;

        if batch_count > 0
            || created_from_watch
            || updated_inference
            || synced_changes > 0
            || alert_changed
            || theme_changed
        {
            self.emit_event("kronis-updated", &now_ms());
        }

        Ok(self.snapshot().await)
    }

    async fn ingest_new_jsonl_lines(&self) -> (u64, u64, bool) {
        let telemetry_root = self.data_dir.join("telemetry");
        if !telemetry_root.exists() {
            return (0, 0, false);
        }

        let mut files = Vec::new();
        collect_jsonl_files(&telemetry_root, &mut files, 0);
        files.sort();

        let mut new_batches = 0u64;
        let mut new_events = 0u64;
        let mut watch_mutated_graph = false;
        let mut offsets_dirty = false;

        for path in files {
            let mut prev_offset = {
                let offsets = self.file_offsets.lock().await;
                offsets.get(&path).copied().unwrap_or(0)
            };

            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.len() < prev_offset {
                prev_offset = 0;
            }
            if meta.len() == prev_offset {
                continue;
            }

            let Ok(mut file) = File::open(&path) else {
                continue;
            };
            if file.seek(SeekFrom::Start(prev_offset)).is_err() {
                continue;
            }

            let mut reader = BufReader::new(file);
            let mut cursor = prev_offset;
            let mut line = String::new();

            loop {
                use std::io::Read as _;
                line.clear();
                let Ok(n) = (&mut reader).take(1_048_576).read_line(&mut line) else {
                    break;
                };
                if n == 0 {
                    break;
                }
                cursor += n as u64;
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.len() >= 1_048_500 {
                    continue;
                }
                let Ok(batch) = serde_json::from_str::<TelemetryBatch>(trimmed) else {
                    continue;
                };

                new_batches += 1;
                let (ev_cnt, mutated) = self.apply_batch(batch).await;
                new_events += ev_cnt;
                if mutated {
                    watch_mutated_graph = true;
                }
            }

            if cursor != prev_offset {
                let mut offsets = self.file_offsets.lock().await;
                offsets.insert(path, cursor);
                offsets_dirty = true;
            }
        }

        if offsets_dirty {
            let snapshot = self.file_offsets.lock().await.clone();
            save_telemetry_offsets(&self.data_dir, &snapshot);
        }

        if new_batches > 0 {
            let owner = self.owner.lock().await.clone();
            let space = self.space.lock().await.clone();
            let db = self.db.lock().await;
            let _ = upsert_local_health_rollups(
                &db,
                &self.data_dir,
                &owner,
                &space,
                &self.device_id,
            );
        }

        (new_batches, new_events, watch_mutated_graph)
    }

    async fn apply_batch(&self, batch: TelemetryBatch) -> (u64, bool) {
        let mut watch_mutated = false;
        let mut count = 0u64;
        let batch_ts = batch.sent_at_ms.unwrap_or_else(now_ms);
        let device_id = batch.device_id.clone();

        {
            let mut st = self.status.lock().await;
            st.total_batches += 1;
            st.last_batch_ms = Some(batch_ts);
            st.last_device_id = Some(device_id.clone());
        }

        let mut rolling_to_add: Vec<AiEvent> = Vec::new();
        let mut micro_labels_to_record: Vec<(String, String, Option<String>, bool, i64)> =
            Vec::new();
        let mut watch_active_gesture = false;
        let mut hr_samples: Vec<f64> = Vec::new();
        let mut latest_step_counter: Option<u64> = None;
        let mut step_detector_delta: u64 = 0;
        let mut gps_points: Vec<(RoutePoint, String)> = Vec::new();
        let mut sleep_sessions: Vec<(i64, i64, String, String)> = Vec::new();

        if batch.schema == 1 {
            for s in batch.samples {
                count += 1;
                rolling_to_add.push(AiEvent {
                    ts_ms: s.ts_ms,
                    kind: "accel".to_string(),
                    values: vec![s.ax, s.ay, s.az],
                    value: None,
                    state: None,
                    flag: None,
                    extra: Map::new(),
                });
                if let (Some(gx), Some(gy), Some(gz)) = (s.gx, s.gy, s.gz) {
                    if (gx * gx + gy * gy + gz * gz).sqrt() > 0.35 {
                        watch_active_gesture = true;
                    }
                    rolling_to_add.push(AiEvent {
                        ts_ms: s.ts_ms,
                        kind: "gyro".to_string(),
                        values: vec![gx, gy, gz],
                        value: None,
                        state: None,
                        flag: None,
                        extra: Map::new(),
                    });
                }
                if let Some(hr) = s.hr {
                    hr_samples.push(hr);
                    self.status.lock().await.latest_hr_bpm = Some(hr);
                    rolling_to_add.push(AiEvent {
                        ts_ms: s.ts_ms,
                        kind: "heart_rate".to_string(),
                        values: vec![hr],
                        value: Some(hr),
                        state: None,
                        flag: None,
                        extra: Map::new(),
                    });
                }
            }
        } else {
            for ev in batch.events {
                count += 1;
                match ev.kind.as_str() {
                    "heart_rate" | "hr" => {
                        if let Some(bpm) = ev.value.or_else(|| ev.values.first().copied())
                            && (30.0..=230.0).contains(&bpm)
                        {
                            hr_samples.push(bpm);
                            self.status.lock().await.latest_hr_bpm = Some(bpm);
                        }
                    }
                    "steps" => {
                        if let Some(sc) = ev.value.or_else(|| ev.values.first().copied())
                            && sc >= 0.0 {
                                latest_step_counter = Some(sc as u64);
                            }
                    }
                    "step" => {
                        step_detector_delta = step_detector_delta.saturating_add(1);
                    }
                    "sleep_session" => {
                        let start_ms = ev.extra.get("start_ms").and_then(Value::as_i64);
                        let end_ms = ev.extra.get("end_ms").and_then(Value::as_i64);
                        if let (Some(s_ms), Some(e_ms)) = (start_ms, end_ms) {
                            let title = ev
                                .extra
                                .get("title")
                                .and_then(Value::as_str)
                                .unwrap_or("Sleep")
                                .to_string();
                            let source = ev
                                .extra
                                .get("source")
                                .and_then(Value::as_str)
                                .unwrap_or("ohealth:health_connect")
                                .to_string();
                            sleep_sessions.push((s_ms, e_ms, title, source));
                        }
                    }
                    "gps" => {
                        let lat = ev.extra.get("lat").and_then(Value::as_f64);
                        let lon = ev.extra.get("lon").and_then(Value::as_f64);
                        if let (Some(lat), Some(lon)) = (lat, lon) {
                            let ele_m = ev.extra.get("ele").and_then(Value::as_f64);
                            let speed_mps = ev.extra.get("speed").and_then(Value::as_f64);
                            let provider = ev
                                .extra
                                .get("provider")
                                .and_then(Value::as_str)
                                .unwrap_or_else(|| {
                                    if device_id.starts_with("watch-") {
                                        "watch"
                                    } else {
                                        "phone"
                                    }
                                })
                                .to_string();
                            gps_points.push((
                                RoutePoint {
                                    ts_ms: ev.ts_ms,
                                    lat,
                                    lon,
                                    ele_m,
                                    hr_bpm: None,
                                    speed_mps,
                                },
                                provider,
                            ));
                        }
                    }
                    _ => {}
                }
                if ev.kind == "micro_label" {
                    watch_active_gesture = true;
                    let label = ev
                        .extra
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let ctx = ev
                        .extra
                        .get("context")
                        .and_then(Value::as_str)
                        .unwrap_or("watch")
                        .to_string();
                    let target_id = ev
                        .extra
                        .get("target_node_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let is_neg = ev
                        .extra
                        .get("is_negative")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !label.is_empty() {
                        micro_labels_to_record.push((label, ctx, target_id, is_neg, ev.ts_ms));
                    }
                    continue;
                }
                if ev.kind == "screen" && ev.state.as_deref() == Some("on") {
                    watch_active_gesture = true;
                }

                self.update_status_from_event(&ev).await;
                rolling_to_add.push(hub_event_to_ai(&ev));
            }
        }

        {
            let mut st = self.status.lock().await;
            st.total_events += count;
        }

        // Update watch device presence when user interacts with watch or screen turns on while away from locked desktop
        let desktop_locked = self.status.lock().await.screen_locked;
        if !micro_labels_to_record.is_empty() || (watch_active_gesture && desktop_locked) {
            let watch_key = if device_id.starts_with("watch-") {
                device_id.clone()
            } else {
                format!("watch-{device_id}")
            };
            if self
                .touch_device_presence(
                    &watch_key,
                    &device_id,
                    "watch",
                    None,
                    !micro_labels_to_record.is_empty(),
                )
                .await
            {
                watch_mutated = true;
            }
        }

        if !rolling_to_add.is_empty() {
            let mut buf = self.rolling_events.lock().await;
            for ev in rolling_to_add {
                if buf.len() >= ROLLING_WINDOW_CAP {
                    buf.pop_front();
                }
                buf.push_back(ev);
            }
        }

        if !micro_labels_to_record.is_empty() {
            micro_labels_to_record.sort_by_key(|item| item.4);
            let owner = self.owner.lock().await.clone();
            let space = self.space.lock().await.clone();
            let db = self.db.lock().await;
            for (label, ctx, target_id, is_neg, ts_ms) in micro_labels_to_record {
                let effective_neg = is_neg || label.eq_ignore_ascii_case("Wrong label");
                if ctx == "inference_review" {
                    let resolved_id = target_id.clone().or_else(|| {
                        db.find_recent_inference_for_review(
                            &space,
                            &label,
                            effective_neg,
                            ts_ms,
                            900_000,
                        )
                        .ok()
                        .flatten()
                        .map(|n| n.id)
                    });
                    if let Some(inf_id) = resolved_id
                        && resolve_inference_in_db(
                            &db,
                            &owner,
                            &space,
                            &inf_id,
                            !effective_neg,
                            ts_ms,
                        )
                        .is_ok()
                        {
                            clear_pending_alert(&self.data_dir);
                            watch_mutated = true;
                            continue;
                        }
                }

                let det_id = telemetry_micro_label_id(
                    &device_id,
                    ts_ms,
                    &ctx,
                    &label,
                    effective_neg,
                );
                if db.get_node(&det_id).ok().flatten().is_some() {
                    continue;
                }

                let target_block = db
                    .find_timeblock_at(&space, ts_ms)
                    .ok()
                    .flatten()
                    .or_else(|| db.active_timeblock(&space).ok().flatten());
                let resolved_label = if effective_neg && label.eq_ignore_ascii_case("Wrong label") {
                    target_block
                        .as_ref()
                        .map(|b| b.payload.activity_type.clone())
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                        .unwrap_or_else(|| label.clone())
                } else {
                    label.clone()
                };
                let target_block_id = target_block.as_ref().map(|b| b.id.clone());
                let payload = MicroLabelPayload {
                    label: resolved_label,
                    context: ctx.clone(),
                    target_node_id: target_block_id,
                    is_negative: effective_neg,
                    ts_ms,
                };
                if let Ok(val) = serde_json::to_value(&payload) {
                    let node = Node {
                        id: det_id,
                        kind: "MicroLabel".to_string(),
                        space: space.clone(),
                        owner: owner.clone(),
                        created_at: ts_ms,
                        updated_at: ts_ms,
                        deleted: false,
                        payload: val,
                    };
                    if db.upsert_node(&node).is_ok() {
                        watch_mutated = true;
                    }
                }
                if !effective_neg && !matches!(label.as_str(), "Start" | "Stop" | "Interrupted") {
                    let should_replay = target_block
                        .as_ref()
                        .map(|b| b.payload.source != "manual" || now_ms() - ts_ms < 7_200_000)
                        .unwrap_or(true);
                    if !should_replay {
                        continue;
                    }
                    let title = human_activity_label(&label);
                    if db
                        .replay_historical_switch(
                            &owner,
                            &space,
                            ts_ms,
                            &label,
                            &title,
                            "watch_microlabel",
                            vec![format!("watch:{ctx}:{label}")],
                        )
                        .is_ok()
                    {
                        watch_mutated = true;
                    }
                }
            }
        }

        if !sleep_sessions.is_empty() {
            let owner = self.owner.lock().await.clone();
            let space = self.space.lock().await.clone();
            let db = self.db.lock().await;
            for (s_ms, e_ms, title, source) in sleep_sessions {
                if db
                    .upsert_sleep_session_block(&owner, &space, s_ms, e_ms, &title, &source)
                    .unwrap_or(false)
                {
                    watch_mutated = true;
                }
            }
        }

        // Persist aggregated daily steps/HR/kcal + active WorkoutSession & smart GPS track
        if latest_step_counter.is_some()
            || step_detector_delta > 0
            || !hr_samples.is_empty()
            || !gps_points.is_empty()
        {
            if let Some((last_pt, _)) = gps_points.last() {
                *self.last_known_coord.lock().await =
                    Some((last_pt.lat, last_pt.lon, last_pt.ts_ms));
            }
            let coord_opt = gps_points.last().map(|(p, _)| (p.lat, p.lon));
            let (gps_suppressed, static_zone_name, gps_enabled, weight_kg) =
                self.check_static_zone(coord_opt).await;
            let owner = self.owner.lock().await.clone();
            let space = self.space.lock().await.clone();
            let today_local = Local::now().date_naive().format("%Y-%m-%d").to_string();
            let last_phone_ms = *self.last_phone_gps_ms.lock().await;
            let current_hr = self.status.lock().await.latest_hr_bpm;

            let db = self.db.lock().await;
            let active_tb = db.active_timeblock(&space).ok().flatten();
            let workout_active = active_tb
                .as_ref()
                .map(|b| is_workout_activity(&b.payload.activity_type))
                .unwrap_or(false);

            let prev_steps = db.get_or_default_daily_health(&space, &today_local).steps;
            if let Ok(updated_health) = db.record_health_metrics(
                &owner,
                &space,
                &today_local,
                latest_step_counter,
                step_detector_delta,
                &hr_samples,
                workout_active,
                weight_kg,
                batch_ts,
            ) {
                let delta_steps = updated_health.steps.saturating_sub(prev_steps);
                let gps_src = if !gps_enabled || gps_suppressed {
                    "suppressed_static_zone"
                } else {
                    "none"
                };
                if let Ok(Some(session_id)) = db.sync_workout_from_timeblock(
                    &owner,
                    &space,
                    active_tb.as_ref(),
                    gps_src,
                    static_zone_name.as_deref(),
                    delta_steps,
                    &hr_samples,
                    weight_kg,
                    batch_ts,
                )
                    && gps_enabled && !gps_suppressed {
                        for (mut pt, prov) in gps_points {
                            if prov == "watch" && (pt.ts_ms - last_phone_ms).abs() < 15_000 {
                                // Phone GPS preferred when nearby; drop redundant watch GPS point.
                                continue;
                            }
                            if pt.hr_bpm.is_none() {
                                pt.hr_bpm = current_hr;
                            }
                            if db
                                .append_workout_route_point(&owner, &space, &session_id, pt, &prov)
                                .unwrap_or(false)
                            {
                                watch_mutated = true;
                            }
                        }
                    }
            }
        }

        (count, watch_mutated)
    }

    async fn check_static_zone(
        &self,
        coord_opt: Option<(f64, f64)>,
    ) -> (bool, Option<String>, bool, f64) {
        let settings = load_settings_file(&self.data_dir);
        let coord = match coord_opt {
            Some(c) => Some(c),
            None => self
                .last_known_coord
                .lock()
                .await
                .filter(|(_, _, ts)| now_ms() - *ts < 180_000)
                .map(|(lat, lon, _)| (lat, lon)),
        };

        if !settings.gps_tracking_enabled {
            return (true, Some("gps_disabled".to_string()), false, settings.body_weight_kg);
        }

        if let Some((lat, lon)) = coord {
            for z in &settings.static_zones {
                if haversine_meters(lat, lon, z.lat, z.lon) <= z.radius_m.max(25.0) {
                    return (true, Some(z.name.clone()), true, settings.body_weight_kg);
                }
            }
        }

        let zone_lower = settings.location_zone.trim().to_ascii_lowercase();
        for z in &settings.static_zones {
            if !zone_lower.is_empty() && zone_lower == z.name.trim().to_ascii_lowercase() {
                return (true, Some(z.name.clone()), true, settings.body_weight_kg);
            }
        }

        (false, None, true, settings.body_weight_kg)
    }

    async fn refresh_gps_hub_hint(&self) {
        let space = self.space.lock().await.clone();
        let active_tb = {
            let db = self.db.lock().await;
            db.active_timeblock(&space).ok().flatten()
        };
        let workout_active = active_tb
            .as_ref()
            .map(|b| is_workout_activity(&b.payload.activity_type))
            .unwrap_or(false);
        let (gps_suppressed, static_zone, gps_enabled, weight_kg) =
            self.check_static_zone(None).await;
        if let Some(ref tb) = active_tb {
            if is_workout_activity(&tb.payload.activity_type) {
                let owner = self.owner.lock().await.clone();
                let gps_src = if !gps_enabled || gps_suppressed {
                    "suppressed_static_zone"
                } else {
                    "none"
                };
                let db = self.db.lock().await;
                let _ = db.sync_workout_from_timeblock(
                    &owner,
                    &space,
                    Some(tb),
                    gps_src,
                    static_zone.as_deref(),
                    0,
                    &[],
                    weight_kg,
                    now_ms(),
                );
            }
        } else {
            let owner = self.owner.lock().await.clone();
            let db = self.db.lock().await;
            let _ = db.sync_workout_from_timeblock(
                &owner,
                &space,
                None,
                "none",
                None,
                0,
                &[],
                weight_kg,
                now_ms(),
            );
        }

        let now = now_ms();
        let last_phone_ms = *self.last_phone_gps_ms.lock().await;
        let phone_gps_active =
            workout_active && !gps_suppressed && (now - last_phone_ms < 25_000);

        let today = Local::now().date_naive();
        let today_str = today.format("%Y-%m-%d").to_string();
        let midnight_naive = today.and_hms_opt(0, 0, 0).unwrap_or_default();
        let day_start_ms = Local
            .from_local_datetime(&midnight_naive)
            .single()
            .or_else(|| Local.from_local_datetime(&midnight_naive).earliest())
            .map(|dt| dt.timestamp_millis())
            .unwrap_or_else(|| now - (now % 86_400_000));
        let day_end_ms = day_start_ms + 86_400_000;
        let yesterday_start_ms = day_start_ms - 86_400_000;
        let rolling_start_ms = now - 86_400_000;
        let day_span = (day_end_ms - day_start_ms).max(1) as f64;
        let latest_hr_bpm = self.status.lock().await.latest_hr_bpm;

        let (daily_health, rolling_blocks, type_colors, type_icons, type_icon_paths, active_theme, watch_menu_mode, watch_quick_picks) = {
            let db = self.db.lock().await;
            let health = db.get_or_default_daily_health(&space, &today_str);
            let blocks = db
                .query_timeblocks_overlapping(rolling_start_ms, now.max(day_end_ms), &space)
                .unwrap_or_default();
            let mut colors: HashMap<String, String> = HashMap::new();
            let mut icons: HashMap<String, String> = HashMap::new();
            let mut icon_paths: HashMap<String, String> = HashMap::new();
            if let Ok(nodes) = db.list_nodes_by_kind("ActivityType", &space) {
                for n in nodes {
                    if let Ok(p) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
                        let fallback_icon = kronis_core::ontology::default_icon_for_activity(&p.name).to_string();
                        colors.insert(p.name.clone(), p.color_hex);
                        icons.insert(p.name.clone(), p.icon.unwrap_or(fallback_icon));
                        if let Some(ip) = p.icon_path.filter(|s| !s.trim().is_empty()) {
                            icon_paths.insert(p.name, ip);
                        }
                    }
                }
            }
            let owner_now = self.owner.lock().await.clone();
            let theme = Some(resolve_effective_theme(&self.data_dir, &db, &owner_now, &space));
            let menu_mode = Some(resolve_effective_watch_menu_mode(&self.data_dir, &db));
            let picks: Vec<HubWatchQuickPick> = collect_activity_types_with_counts(&db, &space)
                .unwrap_or_default()
                .into_iter()
                .take(12)
                .map(|(dto, count)| HubWatchQuickPick {
                    name: dto.name,
                    label: dto.label,
                    color_hex: dto.color_hex,
                    icon: dto.icon,
                    icon_path: dto.icon_path,
                    count,
                })
                .collect();
            (health, blocks, colors, icons, icon_paths, theme, menu_mode, picks)
        };
        let mut sun = cached_sun_hours_or_fallback();
        #[cfg(not(target_os = "android"))]
        if sun.source == "offline_fallback" {
            static LAST_SUN_REFRESH_MS: std::sync::atomic::AtomicI64 =
                std::sync::atomic::AtomicI64::new(0);
            let prev = LAST_SUN_REFRESH_MS.load(Ordering::Relaxed);
            if now - prev >= 6 * 3_600_000
                && LAST_SUN_REFRESH_MS
                    .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                sun = refresh_sun_cache().await;
            }
        }
        let sunrise_frac = ((sun.sunrise_ms - day_start_ms) as f64 / day_span).clamp(0.0, 1.0);
        let sunset_frac = ((sun.sunset_ms - day_start_ms) as f64 / day_span).clamp(0.0, 1.0);

        let mut arc_summary: Vec<HubArcSpan> = Vec::new();
        for b in rolling_blocks {
            let color = type_colors
                .get(&b.payload.activity_type)
                .cloned()
                .unwrap_or_else(|| "#6c63ff".to_string());
            let b_start = b.payload.start_ms.max(rolling_start_ms);
            let b_end = b.payload.end_ms.unwrap_or(now).min(day_end_ms);
            if b_end <= b_start {
                continue;
            }
            // Yesterday portion within last 24h [now - 24h .. today_00:00]
            if b_start < day_start_ms {
                let ps = b_start.max(yesterday_start_ms);
                let pe = b_end.min(day_start_ms);
                if pe > ps {
                    arc_summary.push(HubArcSpan {
                        s: ((ps - yesterday_start_ms) as f64 / day_span).clamp(0.0, 1.0),
                        e: ((pe - yesterday_start_ms) as f64 / day_span).clamp(0.0, 1.0),
                        c: color.clone(),
                        active: false,
                        past: true,
                    });
                }
            }
            // Today portion [today_00:00 .. now]
            if b_end > day_start_ms {
                let ts = b_start.max(day_start_ms);
                let te = b_end.min(day_end_ms);
                if te > ts {
                    arc_summary.push(HubArcSpan {
                        s: ((ts - day_start_ms) as f64 / day_span).clamp(0.0, 1.0),
                        e: ((te - day_start_ms) as f64 / day_span).clamp(0.0, 1.0),
                        c: color,
                        active: b.payload.end_ms.is_none(),
                        past: false,
                    });
                }
            }
        }

        let (active_title, active_color, active_icon, active_icon_path, active_start_ms) = match active_tb {
            Some(ref tb) => (
                Some(tb.payload.title.clone()),
                Some(
                    type_colors
                        .get(&tb.payload.activity_type)
                        .cloned()
                        .unwrap_or_else(|| "#6c63ff".to_string()),
                ),
                Some(
                    type_icons
                        .get(&tb.payload.activity_type)
                        .cloned()
                        .unwrap_or_else(|| {
                            kronis_core::ontology::default_icon_for_activity(&tb.payload.activity_type)
                                .to_string()
                        }),
                ),
                type_icon_paths.get(&tb.payload.activity_type).cloned(),
                Some(tb.payload.start_ms),
            ),
            None => (None, None, None, None, None),
        };

        let mut known_hub_hosts: Vec<String> = Vec::new();
        let mesh_cfg = load_mesh_config_file(&self.data_dir);
        for peer in mesh_cfg.peers {
            let trimmed = peer.addr.trim();
            let without_scheme = trimmed
                .strip_prefix("http://")
                .or_else(|| trimmed.strip_prefix("https://"))
                .unwrap_or(trimmed);
            let host_part = without_scheme.split('/').next().unwrap_or("");
            let ip_or_host = if let Some(h) = host_part.split(':').next() {
                h.trim()
            } else {
                ""
            };
            if !ip_or_host.is_empty()
                && ip_or_host != "127.0.0.1"
                && ip_or_host != "localhost"
                && ip_or_host != "0.0.0.0"
            {
                let candidate = format!("{ip_or_host}:11210");
                if !known_hub_hosts.contains(&candidate) {
                    known_hub_hosts.push(candidate);
                }
            }
        }
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
            && sock.connect("192.0.2.1:80").is_ok()
            && let Ok(local) = sock.local_addr()
        {
            let ip_str = local.ip().to_string();
            if !ip_str.starts_with("127.") && !ip_str.starts_with("0.") {
                let candidate = format!("{ip_str}:11210");
                if !known_hub_hosts.contains(&candidate) {
                    known_hub_hosts.push(candidate);
                }
            }
        }

        let hint = HubGpsHint {
            workout_active,
            phone_gps_active,
            gps_suppressed: gps_suppressed || !gps_enabled,
            static_zone,
            phone_gps_last_ms: last_phone_ms,
            active_title,
            active_color,
            active_icon,
            active_icon_path,
            active_start_ms,
            daily_steps: daily_health.steps,
            daily_kcal: daily_health.active_kcal,
            latest_hr_bpm,
            sunrise_frac,
            sunset_frac,
            arc_summary,
            active_theme,
            watch_menu_mode,
            watch_quick_picks,
            known_hub_hosts,
        };
        *self.last_hub_hint_ms.lock().await = now;
        if let Ok(json) = serde_json::to_string(&hint) {
            let mut prev = self.last_hub_hint_json.lock().await;
            if *prev != json {
                *prev = json;
                let _ = write_hub_hint(&self.data_dir, &hint);
            }
        }
    }

    async fn update_status_from_event(&self, ev: &HubEvent) {
        let mut st = self.status.lock().await;
        match ev.kind.as_str() {
            "heart_rate" => {
                if let Some(bpm) = ev.value.or_else(|| ev.values.first().copied())
                    && bpm > 0.0 {
                        st.latest_hr_bpm = Some(bpm);
                    }
            }
            "steps" => {
                if let Some(s) = ev.value.or_else(|| ev.values.first().copied()) {
                    st.latest_steps = Some(s);
                }
            }
            "battery" => {
                if let Some(pct) = ev
                    .extra
                    .get("pct")
                    .and_then(Value::as_f64)
                    .or_else(|| ev.extra.get("level").and_then(Value::as_f64))
                {
                    st.latest_battery_pct = Some(pct);
                }
            }
            "offbody" => {
                if let Some(v) = ev.values.first().copied() {
                    st.latest_worn = Some(v == 0.0);
                } else if let Some(w) = ev.extra.get("worn").and_then(Value::as_bool) {
                    st.latest_worn = Some(w);
                }
            }
            _ => {}
        }
    }

    async fn query_system_one_http(
        &self,
        url: &str,
        req: &kronis_ai::SystemOneDecisionRequest,
    ) -> Option<SystemOneDecisionResponse> {
        let resp = self.system_one_client.post(url).json(req).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<SystemOneDecisionResponse>().await.ok()
    }

    async fn evaluate_ai(
        &self,
        ctx: DetectedContext,
        run_inference: bool,
        force_pass: bool,
    ) -> bool {
        let now = now_ms();
        let events: Vec<AiEvent> = {
            let mut buf = self.rolling_events.lock().await;
            let cutoff = now - 900_000;
            while let Some(front) = buf.front() {
                if front.ts_ms < cutoff {
                    buf.pop_front();
                } else {
                    break;
                }
            }
            buf.iter().cloned().collect()
        };

        let local_digital_absent = ctx.screen_locked || ctx.active_app.is_none();
        let settings = load_settings_file(&self.data_dir);
        let leader = self.elect_ai_leader().await;

        {
            let mut st = self.status.lock().await;
            st.context_zone = ctx.location_zone.clone();
            st.context_app = ctx.active_app.clone();
            st.screen_locked = ctx.screen_locked;
            st.digital_absent = local_digital_absent;
            st.ai_backend = Some(settings.ai_backend.clone());
            st.self_ai_tier = leader.self_tier;
            st.ai_leader_device_id = Some(leader.device_id.clone());
            st.ai_leader_device_name = Some(leader.device_name.clone());
            st.ai_leader_tier = Some(leader.ai_tier);
            st.is_this_device_ai_leader = leader.is_self;
        }

        // Single-device AI per mesh: non-leader nodes skip background clustering & System-1
        // while a preferred peer is online, unless the user explicitly invokes `force_pass`.
        if !leader.is_self && !force_pass {
            return false;
        }

        let local_windows = if !events.is_empty() {
            extract_windows(
                &events,
                &WindowConfig {
                    window_ms: 5_000,
                    step_ms: 2_500,
                },
            )
            .unwrap_or_default()
        } else {
            Vec::new()
        };
        let local_last_ts = local_windows.last().map(|w| w.end_ms).unwrap_or(0);
        let remote_with_windows = leader
            .remote_contexts
            .iter()
            .find(|(_, rc)| !rc.windows.is_empty())
            .cloned();
        let local_app_changed_ms = self
            .local_telemetry_context
            .lock()
            .await
            .as_ref()
            .map(|c| c.app_changed_at_ms)
            .unwrap_or(0);
        let freshest_active_remote = leader
            .remote_contexts
            .iter()
            .filter(|(_, rc)| !rc.digital_absent && rc.active_app.is_some())
            .max_by_key(|(ts, rc)| rc.app_changed_at_ms.max(*ts))
            .cloned();

        let has_fresh_remote_windows = remote_with_windows
            .as_ref()
            .map(|(rts, _)| local_windows.is_empty() || *rts > local_last_ts)
            .unwrap_or(false);
        let prefer_remote_app = freshest_active_remote
            .as_ref()
            .map(|(rts, rc)| {
                local_digital_absent
                    || ctx.active_app.is_none()
                    || (rc.app_changed_at_ms > 0
                        && local_app_changed_ms > 0
                        && rc.app_changed_at_ms > local_app_changed_ms + 5_000)
                    || (local_app_changed_ms == 0 && *rts > local_last_ts)
            })
            .unwrap_or(false);
        let has_fresh_remote_app = !has_fresh_remote_windows && prefer_remote_app;

        if !run_inference && !has_fresh_remote_windows && !has_fresh_remote_app {
            return false;
        }

        let mut windows = if has_fresh_remote_windows {
            remote_with_windows
                .as_ref()
                .map(|(_, rc)| rc.windows.clone())
                .unwrap_or_default()
        } else {
            local_windows
        };

        // Prefer whichever mesh device actively switched foreground app most recently over a stale idle node.
        let (signals, digital_absent) = if prefer_remote_app {
            let (_, rc) = freshest_active_remote.as_ref().expect("checked");
            (
                ContextSignals {
                    location_zone: Some(rc.location_zone.clone()),
                    active_app: rc.active_app.clone(),
                    is_night: rc.is_night,
                    nearby_tools: Vec::new(),
                    motion_hint: None,
                },
                rc.digital_absent,
            )
        } else if !local_digital_absent && ctx.active_app.is_some() {
            (
                ContextSignals {
                    location_zone: Some(ctx.location_zone.clone()),
                    active_app: ctx.active_app.clone(),
                    is_night: ctx.is_night,
                    nearby_tools: Vec::new(),
                    motion_hint: None,
                },
                false,
            )
        } else if let Some((_, ref rc)) = freshest_active_remote {
            (
                ContextSignals {
                    location_zone: Some(rc.location_zone.clone()),
                    active_app: rc.active_app.clone(),
                    is_night: rc.is_night,
                    nearby_tools: Vec::new(),
                    motion_hint: None,
                },
                rc.digital_absent,
            )
        } else if let Some((_, ref rc)) = remote_with_windows {
            (
                ContextSignals {
                    location_zone: Some(rc.location_zone.clone()),
                    active_app: rc.active_app.clone(),
                    is_night: rc.is_night,
                    nearby_tools: Vec::new(),
                    motion_hint: None,
                },
                rc.digital_absent,
            )
        } else {
            (
                ContextSignals {
                    location_zone: Some(ctx.location_zone.clone()),
                    active_app: ctx.active_app.clone(),
                    is_night: ctx.is_night,
                    nearby_tools: Vec::new(),
                    motion_hint: None,
                },
                local_digital_absent,
            )
        };

        let owner = self.owner.lock().await.clone();
        let space = self.space.lock().await.clone();

        // Filter rolling windows strictly to post-transition data so windows captured during
        // the *previous* active block never bleed into switch proposals for the new block.
        let (active_tb, last_closed_block) = {
            let db = self.db.lock().await;
            let active_tb = db.active_timeblock(&space).ok().flatten();
            let recent_closed = db
                .list_nodes_by_kind("TimeBlock", &space)
                .ok()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|n| serde_json::from_value::<kronis_core::TimeBlockPayload>(n.payload).ok())
                .filter_map(|tb| tb.end_ms.map(|e| (e, tb.activity_type)))
                .max_by_key(|(e, _)| *e);
            (active_tb, recent_closed)
        };
        if let Some(ref tb) = active_tb {
            windows.retain(|w| w.end_ms > tb.payload.start_ms + 5_000);
            if !force_pass && windows.len() < 2 && (digital_absent || signals.active_app.is_none()) {
                return false;
            }
        }
        // Between 10-minute Watch IMU bursts, keep evaluating digital app & HR context cleanly.
        if windows.is_empty() {
            if digital_absent && !force_pass {
                return false;
            }
            let (hr_mean, worn_ratio) = {
                let st = self.status.lock().await;
                (
                    st.latest_hr_bpm.unwrap_or(0.0),
                    if st.latest_worn == Some(false) { 0.0 } else { 1.0 },
                )
            };
            for offset in [10_000i64, 5_000] {
                windows.push(FeatureWindow {
                    start_ms: now - offset,
                    end_ms: now - offset + 5_000,
                    event_count: 1,
                    features: FeatureVector {
                        accel_mag_mean: 9.81,
                        accel_mag_std: 0.04,
                        accel_mag_max: 9.88,
                        accel_mag_zcr: 0.1,
                        gyro_mag_mean: if digital_absent { 0.01 } else { 0.06 },
                        gyro_mag_std: 0.02,
                        hr_mean,
                        hr_std: 0.0,
                        steps_count: 0,
                        worn_ratio,
                        screen_on_ratio: if digital_absent { 0.0 } else { 1.0 },
                        digital_absent,
                    },
                });
            }
        }

        let latest = &windows[windows.len() - 1];
        let mut features = latest.features.clone();
        features.digital_absent = digital_absent;

        // Stage 1: Persistent physical cluster match + multi-channel correlation table.
        let (snap, scorer, mut recently_rejected, active_label, pending_nodes, choices) = {
            let db = self.db.lock().await;
            let Ok(Some(snap)) = evaluate_pattern_snapshot(
                &db,
                &owner,
                &space,
                &windows,
                &signals,
                digital_absent,
            ) else {
                return false;
            };

            let mut last_positive_ms: HashMap<String, i64> = HashMap::new();
            if let Ok(blocks) = db.list_nodes_by_kind("TimeBlock", &space) {
                for n in blocks {
                    if let Ok(tb) = serde_json::from_value::<kronis_core::TimeBlockPayload>(n.payload)
                        && !matches!(tb.source.as_str(), "seed" | "demo")
                    {
                        let key = tb.activity_type.trim().to_ascii_lowercase();
                        let e = last_positive_ms.entry(key).or_insert(0);
                        *e = (*e).max(tb.start_ms);
                    }
                }
            }

            let mut scorer = DecisionScorer::default();
            let mut recently_rejected: HashSet<String> = HashSet::new();
            let mut block_label_cache: HashMap<String, Option<String>> = HashMap::new();
            if let Ok(labels) = db.list_nodes_by_kind("MicroLabel", &space) {
                for n in labels {
                    if let Ok(ml) = serde_json::from_value::<MicroLabelPayload>(n.payload) {
                        let mut eff_label = ml.label.trim().to_string();
                        if ml.is_negative
                            && eff_label.eq_ignore_ascii_case("wrong label")
                            && let Some(ref tid) = ml.target_node_id
                        {
                            let looked = block_label_cache
                                .entry(tid.clone())
                                .or_insert_with(|| {
                                    db.get_node(tid).ok().flatten().and_then(|tn| {
                                        tn.payload
                                            .get("activity_type")
                                            .or_else(|| tn.payload.get("label"))
                                            .and_then(Value::as_str)
                                            .map(str::trim)
                                            .filter(|s| {
                                                !s.is_empty()
                                                    && !s.eq_ignore_ascii_case("wrong label")
                                            })
                                            .map(str::to_string)
                                    })
                                })
                                .clone();
                            if let Some(actual) = looked {
                                eff_label = actual;
                            }
                        }
                        if eff_label.eq_ignore_ascii_case("wrong label") || eff_label.is_empty() {
                            continue;
                        }
                        let lower = eff_label.to_ascii_lowercase();
                        if !ml.is_negative {
                            let e = last_positive_ms.entry(lower).or_insert(0);
                            *e = (*e).max(ml.ts_ms);
                            continue;
                        }
                        let last_pos = last_positive_ms.get(&lower).copied().unwrap_or(0);
                        // Ignore old rejections that preceded manual usage of that activity.
                        if ml.ts_ms < last_pos {
                            continue;
                        }
                        if now - ml.ts_ms <= 1_800_000 {
                            recently_rejected.insert(lower.clone());
                        }
                        if now - ml.ts_ms <= 21_600_000 {
                            scorer.record_feedback(&FeedbackRecord::wrong_label(
                                eff_label,
                                ml.context,
                                None,
                                vec![],
                            ));
                        }
                    }
                }
            }

            let active_label = active_tb.as_ref().map(|b| b.payload.activity_type.clone());
            let pending = db
                .list_nodes_by_kind("ActivityInference", &space)
                .unwrap_or_default();
            let choices = load_choice_options(&db, &space);

            (snap, scorer, recently_rejected, active_label, pending, choices)
        };

        // Guard against immediate bounce-back to the block the user just closed (< 30 min ago).
        let recent_closed_lower = last_closed_block
            .as_ref()
            .filter(|(end_ms, lbl)| {
                now - *end_ms < 1_800_000
                    && active_label.as_deref().map(|a| !a.eq_ignore_ascii_case(lbl)).unwrap_or(true)
            })
            .map(|(_, lbl)| lbl.to_ascii_lowercase());
        if let Some(ref prev_lbl) = recent_closed_lower {
            recently_rejected.insert(prev_lbl.clone());
        }

        let motion_label = format!("{:?}", snap.motion_pattern).to_ascii_lowercase();
        let top_matches: Vec<PatternCandidateDto> = snap
            .correlated_candidates
            .iter()
            .take(4)
            .map(|c| PatternCandidateDto {
                label: c.label.clone(),
                score: c.score,
                support_count: c.support_count,
            })
            .collect();

        {
            let mut st = self.status.lock().await;
            st.latest_motion_pattern = Some(motion_label);
            st.latest_windows_count = windows.len();
            st.latest_clusters_count = snap.cluster.total_clusters;
            st.active_cluster_id = Some(snap.cluster.cluster_id.clone());
            st.top_pattern_matches = top_matches;
        }

        // Transition gate: avoid redundant Stage-2 passes when state signature is unchanged.
        let should_run_stage2 = {
            let mut gate = self.last_ai_signature.lock().await;
            let (ref prev_sig, prev_ms) = *gate;
            if force_pass
                || *prev_sig != snap.state_signature
                || now - prev_ms >= STATE_HEARTBEAT_MS
            {
                *gate = (snap.state_signature.clone(), now);
                true
            } else {
                false
            }
        };
        if !should_run_stage2 {
            return false;
        }

        // Stage 2: Native Rust Laya ONNX pass (with optional remote HTTP offload & JSON-rule fusion fallback).
        let ext_resp = if settings.ai_backend != "pattern_fusion" {
            let mut req = build_system_one_request(
                settings.system_one_model.clone(),
                &snap,
                active_label.as_deref(),
                choices,
                &recently_rejected,
            );
            req.state.active_block_duration_min = active_tb
                .as_ref()
                .map(|tb| ((now - tb.payload.start_ms).max(0) / 60_000) as u64);
            if let Some(ref app) = snap.active_app {
                req.state.concrete_signals.push(format!("active_app:{app}"));
            }
            if !snap.location_zone.is_empty() {
                req.state.concrete_signals.push(format!("zone:{}", snap.location_zone));
            }

            let remote_url = settings
                .system_one_url
                .as_deref()
                .map(str::trim)
                .filter(|u| {
                    u.starts_with("http")
                        && !u.contains("127.0.0.1:8090")
                        && !u.contains("localhost:8090")
                })
                .map(str::to_string);

            let mut res: Option<SystemOneDecisionResponse> = None;
            if let Some(ref url) = remote_url {
                res = self.query_system_one_http(url, &req).await;
            }
            #[cfg(not(target_os = "android"))]
            if res.is_none() {
                res = crate::ai_manager::evaluate_laya_oneshot(&self.data_dir, &req).await;
            }
            if res.is_none()
                && let Some(url) = settings
                    .system_one_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| u.starts_with("http"))
            {
                res = self.query_system_one_http(url, &req).await;
            }
            res
        } else {
            None
        };

        let fusion_rules = load_fusion_rules_from_dir(&self.data_dir);
        let scored = score_decision_candidates_with_rules(
            &snap,
            &features,
            &signals,
            &fusion_rules,
            ext_resp.as_ref(),
            &scorer,
            &recently_rejected,
        );

        {
            let mut st = self.status.lock().await;
            st.last_inference_label = Some(scored.label.clone());
            st.last_inference_band = Some(format!("{:?}", scored.band).to_ascii_lowercase());
        }

        if scored.band == InferenceBand::Suppress || scored.label == "unknown" {
            return false;
        }
        let has_concrete_signal = scored.evidence.iter().any(|ev| {
            ev.starts_with("app:")
                || ev.starts_with("motion:high")
                || ev.starts_with("motion:walking")
                || ev.starts_with("tool:")
        });
        let has_laya_signal = scored.evidence.iter().any(|ev| ev.starts_with("laya:p="));
        let min_propose_conf = if digital_absent
            && !has_concrete_signal
            && matches!(snap.motion_pattern, kronis_ai::MotionPattern::Still | kronis_ai::MotionPattern::ReadingPosture)
        {
            0.72
        } else if has_concrete_signal || has_laya_signal {
            0.45
        } else {
            0.55
        };
        if !force_pass && scored.confidence < min_propose_conf {
            return false;
        }
        if !force_pass
            && recent_closed_lower.as_deref() == Some(scored.label.to_ascii_lowercase().as_str())
        {
            return false;
        }
        if recent_closed_lower.as_deref() == Some(scored.label.to_ascii_lowercase().as_str())
            && (!has_concrete_signal || scored.confidence < 0.80)
        {
            return false;
        }
        if !force_pass
            && let Some(ref tb) = active_tb
            && matches!(
                tb.payload.source.as_str(),
                "manual" | "manual_adjust" | "watch_microlabel" | "inference_accepted" | "widget"
            )
            && now - tb.payload.start_ms < 300_000
            && !(has_concrete_signal && scored.confidence >= 0.80)
        {
            return false;
        }
        if scored.label.eq_ignore_ascii_case("sleep") {
            let local_hour = Local::now().hour();
            let actively_using = !digital_absent
                || matches!(
                    snap.motion_pattern,
                    kronis_ai::MotionPattern::TypingLike
                        | kronis_ai::MotionPattern::Walking
                        | kronis_ai::MotionPattern::HighExertion
                        | kronis_ai::MotionPattern::FineManualWork
                )
                || ((8..21).contains(&local_hour) && features.hr_mean > 62.0);
            if actively_using {
                return false;
            }
        }

        {
            let db = self.db.lock().await;
            if active_label.as_deref() == Some(scored.label.as_str()) {
                let mut cleared = false;
                for n in pending_nodes {
                    if let Ok(p) = serde_json::from_value::<InferencePayload>(n.payload)
                        && p.label == scored.label
                        && db.tombstone_node(&n.id, now).is_ok()
                    {
                        cleared = true;
                    }
                }
                return cleared;
            }

            let already_pending = pending_nodes.iter().any(|n| {
                serde_json::from_value::<InferencePayload>(n.payload.clone())
                    .map(|p| p.label == scored.label && p.band != InferenceBand::Suppress)
                    .unwrap_or(false)
            });
            if already_pending {
                return false;
            }
        }

        let should_emit = {
            let mut dedup = self.last_inference_by_label.lock().await;
            let prev = dedup.get(&scored.label).copied().unwrap_or(0);
            if now - prev >= INFERENCE_DEDUP_MS {
                dedup.insert(scored.label.clone(), now);
                true
            } else {
                false
            }
        };

        if !should_emit {
            return false;
        }

        let db = self.db.lock().await;
        if let Ok(val) = serde_json::to_value(&scored) {
            let inf_node = Node {
                id: new_uuid_v7(),
                kind: "ActivityInference".to_string(),
                space,
                owner,
                created_at: now,
                updated_at: now,
                deleted: false,
                payload: val,
            };
            return db.upsert_node(&inf_node).is_ok();
        }
        false
    }

    async fn evaluate_priority_alert(self: &Arc<Self>) -> bool {
        let space = self.space.lock().await.clone();
        let now = now_ms();

        let (active_block, pending_infs, presence_nodes) = {
            let db = self.db.lock().await;
            let active = db.active_timeblock(&space).ok().flatten();
            let pending = db
                .list_nodes_by_kind("ActivityInference", &space)
                .unwrap_or_default();
            let presences = db
                .list_nodes_by_kind("DevicePresence", &space)
                .unwrap_or_default();
            (active, pending, presences)
        };

        let ai_leader = self.elect_ai_leader().await;
        let mut devices: Vec<(String, String, String, i64, Option<String>, u16)> = Vec::new();
        for node in presence_nodes {
            if let Ok(p) = serde_json::from_value::<DevicePresencePayload>(node.payload) {
                let tier = p.ai_tier.unwrap_or_else(|| {
                    fallback_ai_tier_for_device(&p.device_kind, &p.device_name).0
                });
                devices.push((
                    p.device_id,
                    p.device_name,
                    p.device_kind,
                    p.last_active_ms,
                    p.sync_addr,
                    tier,
                ));
            }
        }
        devices.sort_by_key(|a| std::cmp::Reverse(a.3));

        let priority = devices.first().cloned();
        let priority_id = priority.as_ref().map(|d| d.0.clone());
        let priority_name = priority.as_ref().map(|d| d.1.clone());
        let priority_kind = priority.as_ref().map(|d| d.2.clone());
        let priority_ms = priority.as_ref().map(|d| d.3);

        let device_dtos: Vec<DevicePresenceDto> = devices
            .iter()
            .map(|d| DevicePresenceDto {
                device_id: d.0.clone(),
                device_name: d.1.clone(),
                device_kind: d.2.clone(),
                last_active_ms: d.3,
                is_self: d.0 == self.device_id,
                is_priority: priority_id.as_deref() == Some(d.0.as_str()),
                sync_addr: d.4.clone(),
                ai_tier: d.5,
                is_ai_leader: ai_leader.device_id == d.0,
            })
            .collect();

        let from_label = active_block
            .as_ref()
            .map(|b| b.payload.activity_type.clone());
        let candidate_inf = pending_infs.into_iter().rev().find_map(|n| {
            let payload = serde_json::from_value::<InferencePayload>(n.payload).ok()?;
            if payload.band == InferenceBand::Suppress || payload.label == "unknown" {
                return None;
            }
            if from_label.as_deref() == Some(payload.label.as_str()) {
                return None;
            }
            Some((n.id, n.created_at, payload))
        });

        let mut next_alert: Option<BlockAlertDto> = None;
        if let Some((inf_id, created_at_ms, payload)) = candidate_inf {
            let first_seen_local_ms = {
                let mut seen = self.alert_first_seen_ms.lock().await;
                *seen.entry(inf_id.clone()).or_insert(now)
            };
            let is_this_priority = priority_id
                .as_deref()
                .map(|id| id == self.device_id)
                .unwrap_or(true);
            let title = human_activity_label(&payload.label);
            let band_str = format!("{:?}", payload.band).to_ascii_lowercase();

            let alert = BlockAlertDto {
                inference_id: inf_id.clone(),
                label: payload.label.clone(),
                title: title.clone(),
                from_label: from_label.clone(),
                confidence: payload.confidence,
                band: band_str.clone(),
                evidence: payload.evidence.clone(),
                priority_device_id: priority_id.clone(),
                priority_device_name: priority_name.clone(),
                priority_device_kind: priority_kind.clone(),
                priority_last_active_ms: priority_ms,
                is_this_device_priority: is_this_priority,
                created_at_ms,
                first_seen_local_ms,
            };

            let _ = write_pending_alert(
                &self.data_dir,
                &PendingBlockAlert {
                    inference_id: inf_id.clone(),
                    label: payload.label,
                    title,
                    from_label,
                    confidence: payload.confidence,
                    band: band_str,
                    evidence: payload.evidence,
                    priority_device_id: priority_id.clone(),
                    priority_device_name: priority_name.clone(),
                    priority_device_kind: priority_kind.clone(),
                    created_at_ms,
                },
            );

            let ready_for_os = is_this_priority || (now - first_seen_local_ms >= PRIORITY_GRACE_MS);
            if ready_for_os {
                let should_dispatch = self.alert_notified_os.lock().await.insert(inf_id.clone());
                if should_dispatch {
                    self.dispatch_os_notification(&alert);
                }
            }

            next_alert = Some(alert);
        } else {
            clear_pending_alert(&self.data_dir);
        }

        self.dismiss_os_notifications_except(next_alert.as_ref().map(|a| a.inference_id.as_str()))
            .await;

        let mut changed = false;
        {
            let mut st = self.status.lock().await;
            if st.pending_alert != next_alert
                || st.devices != device_dtos
                || st.ai_leader_device_id.as_deref() != Some(ai_leader.device_id.as_str())
            {
                changed = true;
            }
            st.priority_device_id = priority_id;
            st.priority_device_name = priority_name;
            st.pending_alert = next_alert.clone();
            st.devices = device_dtos;
            st.self_ai_tier = ai_leader.self_tier;
            st.ai_leader_device_id = Some(ai_leader.device_id);
            st.ai_leader_device_name = Some(ai_leader.device_name);
            st.ai_leader_tier = Some(ai_leader.ai_tier);
            st.is_this_device_ai_leader = ai_leader.is_self;
        }
        if changed {
            self.emit_event("kronis-block-alert", &next_alert);
        }
        changed
    }

    fn dispatch_os_notification(self: &Arc<Self>, alert: &BlockAlertDto) {
        let pct = (alert.confidence * 100.0).round() as i32;
        let from_part = alert
            .from_label
            .as_deref()
            .map(human_activity_label)
            .unwrap_or_else(|| "Idle".to_string());
        let prio_tag = if alert.is_this_device_priority {
            "Priority device".to_string()
        } else {
            format!(
                "Synced alert (priority: {})",
                alert
                    .priority_device_name
                    .as_deref()
                    .unwrap_or("another device")
            )
        };
        let summary = format!("Kronis: Switch to {}? ({pct}%)", alert.title);
        let body = format!("{from_part} → {} · {prio_tag}", alert.title);

        #[cfg(all(target_os = "linux", not(target_os = "android")))]
        {
            let rt = Arc::clone(self);
            let inf_id = alert.inference_id.clone();
            let is_prio = alert.is_this_device_priority;
            let urgency = if is_prio { "critical" } else { "normal" };
            let sync_hint = format!("string:x-canonical-private-synchronous:kronis-block-{inf_id}");

            tokio::spawn(async move {
                use tokio::io::AsyncBufReadExt;
                let mut cmd = tokio::process::Command::new("notify-send");
                cmd.args([
                    "-a",
                    "Kronis",
                    "-p",
                    "-u",
                    urgency,
                    "-h",
                    &sync_hint,
                    "-A",
                    "accept=Accept",
                    "-A",
                    "reject=Wrong label",
                    "--",
                    &summary,
                    &body,
                ])
                .stdout(std::process::Stdio::piped());

                let Ok(mut child) = cmd.spawn() else {
                    return;
                };
                let Some(stdout) = child.stdout.take() else {
                    return;
                };
                let mut lines = tokio::io::BufReader::new(stdout).lines();

                let mut choice = String::new();
                if let Ok(Ok(Some(first_line))) =
                    tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await
                {
                    let trimmed = first_line.trim();
                    if let Ok(nid) = trimmed.parse::<u32>() {
                        rt.active_linux_notifs
                            .lock()
                            .await
                            .insert(inf_id.clone(), nid);
                        if let Ok(Ok(Some(action_line))) =
                            tokio::time::timeout(Duration::from_secs(120), lines.next_line()).await
                        {
                            choice = action_line.trim().to_string();
                        }
                    } else if trimmed == "accept" || trimmed == "reject" {
                        choice = trimmed.to_string();
                    }
                }
                rt.active_linux_notifs.lock().await.remove(&inf_id);

                if choice == "accept" || choice == "reject" {
                    let accept = choice == "accept";
                    let owner = rt.owner.lock().await.clone();
                    let space = rt.space.lock().await.clone();
                    let ts = now_ms();
                    let resolved = {
                        let db = rt.db.lock().await;
                        resolve_inference_in_db(&db, &owner, &space, &inf_id, accept, ts).is_ok()
                    };
                    if resolved {
                        let _ = rt
                            .touch_device_presence(
                                &rt.device_id,
                                &rt.device_name,
                                &rt.device_kind,
                                Some("0.0.0.0:11204".to_string()),
                                true,
                            )
                            .await;
                        rt.broadcast_alert_resolution().await;
                    }
                } else {
                    let _ = child.kill().await;
                }
            });
        }

        #[cfg(target_os = "android")]
        {
            // Android suggestion notifications are posted and canceled by KronisDaemonService
            // via ALERT_NOTIFICATION_ID so mesh resolution on any device dismisses them cleanly.
            let _ = (&summary, &body);
        }

        #[cfg(all(not(target_os = "linux"), not(target_os = "android")))]
        {
            let _ = (summary, body);
        }
    }

    pub async fn widget_status(&self) -> WidgetStatusResponse {
        let space = self.space.lock().await.clone();
        let st = self.status.lock().await.clone();
        let now = now_ms();

        let today = Local::now().date_naive();
        let local_ms_for_date = |d: chrono::NaiveDate| -> i64 {
            let naive = d.and_hms_opt(0, 0, 0).unwrap_or_default();
            Local
                .from_local_datetime(&naive)
                .single()
                .or_else(|| Local.from_local_datetime(&naive).earliest())
                .map(|dt| dt.timestamp_millis())
                .unwrap_or_else(|| now - (now % 86_400_000))
        };
        let window_start_ms = local_ms_for_date(today);
        let window_end_ms = window_start_ms + 86_400_000;
        let week_start_date = today - chrono::Duration::days(6);
        let week_start_ms = local_ms_for_date(week_start_date);

        let today_str = today.format("%Y-%m-%d").to_string();
        let (active_block, type_colors, today_blocks, week_blocks, daily_health) = {
            let db = self.db.lock().await;
            let active = db.active_timeblock(&space).ok().flatten();
            let mut colors: HashMap<String, String> = HashMap::new();
            if let Ok(nodes) = db.list_nodes_by_kind("ActivityType", &space) {
                for n in nodes {
                    if let Ok(p) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
                        colors.insert(p.name, p.color_hex);
                    }
                }
            }
            let today_rows = db
                .query_timeblocks_overlapping(window_start_ms, window_end_ms, &space)
                .unwrap_or_default();
            let week_rows = db
                .query_timeblocks_overlapping(week_start_ms, now.max(window_end_ms), &space)
                .unwrap_or_default();
            let health = db.get_or_default_daily_health(&space, &today_str);
            (active, colors, today_rows, week_rows, health)
        };
        let settings = load_settings_file(&self.data_dir);
        let (gps_suppressed, static_zone, gps_enabled, _) = self.check_static_zone(None).await;
        let workout_active = active_block
            .as_ref()
            .map(|b| is_workout_activity(&b.payload.activity_type))
            .unwrap_or(false);
        let last_phone_ms = *self.last_phone_gps_ms.lock().await;
        let phone_gps_active = workout_active && !gps_suppressed && (now - last_phone_ms < 25_000);

        let color_for = |act: &str| -> String {
            type_colors
                .get(act)
                .cloned()
                .unwrap_or_else(|| "#6c63ff".to_string())
        };

        let mut arc_blocks: Vec<WidgetArcSegment> = today_blocks
            .iter()
            .map(|b| WidgetArcSegment {
                activity_type: b.payload.activity_type.clone(),
                title: b.payload.title.clone(),
                color_hex: color_for(&b.payload.activity_type),
                start_ms: b.payload.start_ms,
                end_ms: b.payload.end_ms,
            })
            .collect();
        if let Some(ref act) = active_block
            && !arc_blocks.iter().any(|s| s.start_ms == act.payload.start_ms && s.activity_type == act.payload.activity_type) {
                arc_blocks.push(WidgetArcSegment {
                    activity_type: act.payload.activity_type.clone(),
                    title: act.payload.title.clone(),
                    color_hex: color_for(&act.payload.activity_type),
                    start_ms: act.payload.start_ms,
                    end_ms: act.payload.end_ms,
                });
            }

        // Compute 7-day stacked bars + cumulative breakdown
        let mut totals_by_type: HashMap<String, i64> = HashMap::new();
        let mut total_week_ms: i64 = 0;
        let mut graph_days: Vec<WidgetDayBar> = Vec::with_capacity(7);
        for offset in 0..7 {
            let day = week_start_date + chrono::Duration::days(offset);
            let d_start = local_ms_for_date(day);
            let d_end = (d_start + 86_400_000).min(now);
            let mut per_type: HashMap<String, i64> = HashMap::new();
            let mut day_total: i64 = 0;
            if d_end > d_start {
                for b in &week_blocks {
                    let s = b.payload.start_ms.max(d_start);
                    let e = b.payload.end_ms.unwrap_or(now).min(d_end);
                    if e > s {
                        let dur = e - s;
                        day_total += dur;
                        total_week_ms += dur;
                        *per_type.entry(b.payload.activity_type.clone()).or_insert(0) += dur;
                        *totals_by_type.entry(b.payload.activity_type.clone()).or_insert(0) += dur;
                    }
                }
            }
            let mut segments: Vec<WidgetDaySegment> = per_type
                .into_iter()
                .map(|(act, duration_ms)| WidgetDaySegment {
                    color_hex: color_for(&act),
                    activity_type: act,
                    duration_ms,
                })
                .collect();
            segments.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
            graph_days.push(WidgetDayBar {
                day_label: day.format("%a").to_string(),
                total_ms: day_total,
                segments,
            });
        }

        let mut graph_breakdown: Vec<WidgetGraphSlice> = totals_by_type
            .into_iter()
            .map(|(act, duration_ms)| WidgetGraphSlice {
                label: human_activity_label(&act),
                color_hex: color_for(&act),
                activity_type: act,
                duration_ms,
                percentage: if total_week_ms > 0 {
                    duration_ms as f64 / total_week_ms as f64
                } else {
                    0.0
                },
            })
            .collect();
        graph_breakdown.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
        graph_breakdown.truncate(5);

        let active_dto = active_block.map(|b| {
            let color_hex = color_for(&b.payload.activity_type);
            WidgetActiveBlock {
                id: b.id,
                activity_type: b.payload.activity_type,
                title: b.payload.title,
                color_hex,
                start_ms: b.payload.start_ms,
                source: b.payload.source,
            }
        });

        let default_quick_keys = [
            "coding",
            "study.pathology",
            "clinical.microscopy",
            "study.anki",
            "break.rest",
            "workout",
            "break.meal",
            "sleep",
        ];
        let mut usage_freq: HashMap<String, (usize, i64)> = HashMap::new();
        for b in &week_blocks {
            let e = usage_freq.entry(b.payload.activity_type.clone()).or_insert((0, 0));
            e.0 += 1;
            e.1 = e.1.max(b.payload.start_ms);
        }
        let mut ranked_types: Vec<(String, usize, i64)> = type_colors
            .keys()
            .filter_map(|name| {
                usage_freq
                    .get(name)
                    .map(|(cnt, ts)| (name.clone(), *cnt, *ts))
            })
            .collect();
        ranked_types.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut quick_keys: Vec<String> = ranked_types
            .into_iter()
            .take(8)
            .map(|(name, _, _)| name)
            .collect();
        for fallback in default_quick_keys {
            if quick_keys.len() >= 8 {
                break;
            }
            if !quick_keys.iter().any(|k| k == fallback) {
                quick_keys.push(fallback.to_string());
            }
        }
        let quick_labels = quick_keys
            .into_iter()
            .map(|name| WidgetQuickLabel {
                label: human_activity_label(&name),
                color_hex: color_for(&name),
                name,
            })
            .collect();

        let mut sun = cached_sun_hours_or_fallback();
        #[cfg(not(target_os = "android"))]
        if sun.source == "offline_fallback" {
            static LAST_SUN_REFRESH_MS: std::sync::atomic::AtomicI64 =
                std::sync::atomic::AtomicI64::new(0);
            let prev = LAST_SUN_REFRESH_MS.load(Ordering::Relaxed);
            if now - prev >= 6 * 3_600_000
                && LAST_SUN_REFRESH_MS
                    .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                sun = refresh_sun_cache().await;
            }
        }
        let day_span = (window_end_ms - window_start_ms).max(1) as f64;
        let sunrise_frac = ((sun.sunrise_ms - window_start_ms) as f64 / day_span).clamp(0.0, 1.0);
        let sunset_frac = ((sun.sunset_ms - window_start_ms) as f64 / day_span).clamp(0.0, 1.0);

        WidgetStatusResponse {
            online: true,
            now_ms: now,
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            device_kind: self.device_kind.clone(),
            location_zone: st.context_zone,
            active_block: active_dto,
            pending_alert: st.pending_alert,
            priority_device_name: st.priority_device_name,
            latest_hr_bpm: st.latest_hr_bpm,
            latest_battery_pct: st.latest_battery_pct,
            latest_motion_pattern: st.latest_motion_pattern,
            total_events: st.total_events,
            quick_labels,
            window_start_ms,
            window_end_ms,
            sunrise_frac,
            sunset_frac,
            sunrise_label: sun.sunrise_label,
            sunset_label: sun.sunset_label,
            arc_blocks,
            graph_breakdown,
            graph_days,
            daily_steps: daily_health.steps,
            daily_kcal: daily_health.active_kcal,
            workout_active,
            gps_tracking_enabled: gps_enabled,
            phone_gps_active,
            gps_suppressed,
            static_zone,
            static_zones: settings.static_zones,
        }
    }
}

pub fn spawn_background_services(
    runtime: Arc<LiveRuntime>,
    signing_key: Arc<SigningKey>,
) {
    let init_rt = runtime.clone();
    tokio::spawn(async move {
        let _ = refresh_sun_cache().await;
        init_rt.refresh_gps_hub_hint().await;
    });

    let hub_rt = runtime.clone();
    let hub_self_pubkey_hex = pubkey_hex(&signing_key.verifying_key());
    tokio::spawn(async move {
        let cfg = load_mesh_config_file(&hub_rt.data_dir);
        let configured_addr = cfg.hub_addr;
        let bound = match TcpListener::bind(&configured_addr).await {
            Ok(listener) => Ok((listener, configured_addr)),
            Err(first_err) if configured_addr != "0.0.0.0:11210" => {
                match TcpListener::bind("0.0.0.0:11210").await {
                    Ok(listener) => Ok((listener, "0.0.0.0:11210".to_string())),
                    Err(_) => Err((first_err, configured_addr)),
                }
            }
            Err(err) => Err((err, configured_addr)),
        };
        match bound {
            Ok((listener, addr)) => {
                {
                    let mut st = hub_rt.status.lock().await;
                    st.hub_running = true;
                    st.hub_addr = addr.clone();
                    st.hub_error = None;
                }
                hub_rt.emit_event("kronis-updated", &now_ms());
                let self_pubkey_hex = hub_self_pubkey_hex;
                loop {
                    let Ok((stream, _peer)) = listener.accept().await else {
                        continue;
                    };
                    let dir = hub_rt.data_dir.clone();
                    let notify = hub_rt.wake_notify.clone();
                    let own_pk = self_pubkey_hex.clone();
                    tokio::spawn(async move {
                        let mesh_cfg = load_mesh_config_file(&dir);
                        let allowlist: std::collections::HashSet<String> = mesh_cfg
                            .trusted_pubkeys
                            .into_iter()
                            .chain(std::iter::once(own_pk))
                            .map(|k| k.trim().to_ascii_lowercase())
                            .filter(|k| !k.is_empty())
                            .collect();
                        let trust_opt = if mesh_cfg.require_signed_hub {
                            Some(&allowlist)
                        } else {
                            None
                        };
                        if handle_connection_with_trust(
                            stream,
                            &dir,
                            mesh_cfg.require_signed_hub,
                            trust_opt,
                        )
                        .await
                        .is_ok()
                        {
                            notify.notify_one();
                        }
                    });
                }
            }
            Err((err, addr)) => {
                let mut st = hub_rt.status.lock().await;
                st.hub_running = false;
                st.hub_addr = addr;
                st.hub_error = Some(err.to_string());
                hub_rt.emit_event("kronis-updated", &now_ms());
            }
        }
    });

    let sync_rt = runtime.clone();
    tokio::spawn(async move {
        let sync_state = SyncServerState::new(signing_key.clone(), sync_rt.db.clone());
        let server_notify = sync_state.notify.clone();
        *sync_rt.sync_state.lock().await = Some(sync_state.clone());
        sync_rt.refresh_space_authorization().await;

        let forward_wake = sync_rt.wake_notify.clone();
        let merge_rt = sync_rt.clone();
        let observed_state = sync_state.clone();
        tokio::spawn(async move {
            loop {
                server_notify.notified().await;
                for (pk, observed_addr) in observed_state.observed_peer_addrs().await {
                    let _ = update_mesh_peer_addr_by_pubkey(
                        &merge_rt.data_dir,
                        &pk,
                        observed_addr,
                    );
                }
                let space = merge_rt.space.lock().await.clone();
                {
                    let db = merge_rt.db.lock().await;
                    let _ = db.merge_adjacent_same_type_blocks(&space, 60_000);
                }
                let _ = merge_rt.evaluate_priority_alert().await;
                let _ = merge_rt.refresh_synced_theme().await;
                merge_rt.emit_event("kronis-updated", &now_ms());
                // Avoid waking Android's worker loop on every inbound desktop peer sync.
                if !cfg!(target_os = "android") {
                    forward_wake.notify_one();
                }
            }
        });

        match TcpListener::bind("0.0.0.0:11204").await {
            Ok(listener) => {
                {
                    let mut st = sync_rt.status.lock().await;
                    st.sync_running = true;
                    st.sync_addr = "0.0.0.0:11204".to_string();
                    st.sync_error = None;
                }
                sync_rt.emit_event("kronis-updated", &now_ms());
                crate::mdns::spawn_mdns_service(
                    sync_rt.data_dir.clone(),
                    pubkey_hex(&signing_key.verifying_key()),
                    sync_rt.device_id.clone(),
                    sync_rt.device_name.clone(),
                    11204,
                    sync_rt.wake_notify.clone(),
                );
                let _ = serve_sync(listener, sync_state).await;
            }
            Err(err) => {
                let mut st = sync_rt.status.lock().await;
                st.sync_running = false;
                st.sync_error = Some(err.to_string());
                sync_rt.emit_event("kronis-updated", &now_ms());
            }
        }
    });

    let widget_rt = runtime.clone();
    tokio::spawn(async move {
        if let Ok(listener) = TcpListener::bind(WIDGET_HTTP_ADDR).await {
            loop {
                let Ok((stream, _peer)) = listener.accept().await else {
                    continue;
                };
                let rt = widget_rt.clone();
                tokio::spawn(async move {
                    handle_widget_http(stream, rt).await;
                });
            }
        }
    });

    let worker_rt = runtime;
    tokio::spawn(async move {
        let _ = worker_rt.run_once(false).await;
        loop {
            let sleep_secs = if cfg!(target_os = "android") {
                if !ANDROID_SCREEN_ON.load(Ordering::Relaxed) {
                    600
                } else if ANDROID_UI_FOREGROUND.load(Ordering::Relaxed) {
                    30
                } else {
                    180
                }
            } else {
                6
            };
            tokio::select! {
                _ = worker_rt.wake_notify.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(sleep_secs)) => {}
            }
            let _ = worker_rt.run_once(false).await;
        }
    });
}

fn hub_event_to_ai(ev: &HubEvent) -> AiEvent {
    AiEvent {
        ts_ms: ev.ts_ms,
        kind: ev.kind.clone(),
        values: ev.values.clone(),
        value: ev.value,
        state: ev.state.clone(),
        flag: ev.flag,
        extra: ev.extra.clone(),
    }
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_jsonl_files(&p, out, depth + 1);
        } else if meta.is_file() && p.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            out.push(p);
        }
    }
}

async fn handle_widget_http(
    mut stream: TcpStream,
    runtime: Arc<LiveRuntime>,
) {
    let mut reader = TokioBufReader::new(&mut stream);
    let mut request_line = String::new();
    let read_req = tokio::time::timeout(
        Duration::from_secs(3),
        reader.read_line(&mut request_line),
    )
    .await;
    if !matches!(read_req, Ok(Ok(n)) if n > 0) || request_line.len() > 8192 {
        return;
    }

    let mut host_header: Option<String> = None;
    let mut origin_header: Option<String> = None;
    let mut auth_header: Option<String> = None;
    let mut line = String::new();
    for _ in 0..64 {
        line.clear();
        let res = tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line)).await;
        match res {
            Ok(Ok(n)) if n > 0 && line.len() <= 8192 => {
                if line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().to_string();
                    match key.as_str() {
                        "host" => host_header = Some(val),
                        "origin" => origin_header = Some(val),
                        "authorization" => auth_header = Some(val),
                        _ => {}
                    }
                }
            }
            _ => break,
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_target = parts.next().unwrap_or("/status");
    let (path, query_str) = raw_target
        .split_once('?')
        .unwrap_or((raw_target, ""));
    let query = parse_query(query_str);

    if let Some(ref origin) = origin_header
        && !origin.is_empty()
    {
        let _ = write_http_json(&mut stream, 403, r#"{"error":"cross_origin_forbidden"}"#).await;
        return;
    }
    if let Some(ref host) = host_header {
        let h = host.to_ascii_lowercase();
        let valid_host = h.starts_with("127.0.0.1")
            || h.starts_with("localhost")
            || h.starts_with("[::1]");
        if !valid_host {
            let _ = write_http_json(&mut stream, 403, r#"{"error":"invalid_host"}"#).await;
            return;
        }
    }

    let expected_token = crate::security::load_or_create_ipc_token(&runtime.data_dir)
        .unwrap_or_default();
    let supplied_token = auth_header
        .as_deref()
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
        .unwrap_or("");
    if expected_token.is_empty() || supplied_token != expected_token {
        let _ = write_http_json(&mut stream, 401, r#"{"error":"unauthorized"}"#).await;
        return;
    }

    let mutating_route = matches!(
        path,
        "/ai-pass" | "/reload" | "/sync" | "/gps" | "/static-zone" | "/switch" | "/resolve"
    );
    if mutating_route && method != "POST" {
        let _ = write_http_json(&mut stream, 405, r#"{"error":"method_not_allowed"}"#).await;
        return;
    }

    match path {
        "/status" => {
            let status = runtime.widget_status().await;
            if let Ok(body) = serde_json::to_string(&status) {
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        "/lite-status" => {
            let st = runtime.status.lock().await.clone();
            let settings = load_settings_file(&runtime.data_dir);
            let space = runtime.space.lock().await.clone();
            let active_tb = {
                let db = runtime.db.lock().await;
                db.active_timeblock(&space).ok().flatten()
            };
            let workout_active = active_tb
                .as_ref()
                .map(|b| is_workout_activity(&b.payload.activity_type))
                .unwrap_or(false);
            let (gps_suppressed, _, gps_enabled, _) = runtime.check_static_zone(None).await;
            let body = serde_json::json!({
                "online": true,
                "workout_active": workout_active,
                "gps_tracking_enabled": gps_enabled,
                "gps_suppressed": gps_suppressed || !gps_enabled,
                "static_zones": settings.static_zones,
                "pending_alert": st.pending_alert,
            })
            .to_string();
            let _ = write_http_json(&mut stream, 200, &body).await;
        }
        "/telemetry" => {
            let snap = runtime.snapshot().await;
            if let Ok(body) = serde_json::to_string(&snap) {
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        "/ai-pass" => {
            let _ = runtime
                .touch_device_presence(
                    &runtime.device_id,
                    &runtime.device_name,
                    &runtime.device_kind,
                    Some("0.0.0.0:11204".to_string()),
                    true,
                )
                .await;
            match runtime.run_once(true).await {
                Ok(snap) => {
                    if let Ok(body) = serde_json::to_string(&snap) {
                        let _ = write_http_json(&mut stream, 200, &body).await;
                    }
                }
                Err(err) => {
                    let body = serde_json::json!({ "error": err }).to_string();
                    let _ = write_http_json(&mut stream, 500, &body).await;
                }
            }
        }
        "/reload" => {
            let reloaded_settings = load_settings_file(&runtime.data_dir);
            {
                *runtime.owner.lock().await = reloaded_settings.owner.clone();
                *runtime.space.lock().await = reloaded_settings.space.clone();
                let db = runtime.db.lock().await;
                let _ = db.seed_day_one(&reloaded_settings.owner, &reloaded_settings.space);
            }
            runtime.refresh_space_authorization().await;
            let _ = runtime.evaluate_priority_alert().await;
            runtime.refresh_gps_hub_hint().await;
            let _ = runtime.refresh_synced_theme().await;
            runtime.request_immediate_sync();
            let _ = write_http_json(&mut stream, 200, r#"{"ok":true}"#).await;
        }
        "/sync" => {
            let changes = runtime.sync_peers_now().await;
            let _ = runtime.evaluate_priority_alert().await;
            runtime.wake_notify.notify_one();
            let body = serde_json::json!({ "ok": true, "applied_changes": changes }).to_string();
            let _ = write_http_json(&mut stream, 200, &body).await;
        }
        "/fitness" => {
            let days = query
                .get("days")
                .and_then(|d| d.parse::<usize>().ok())
                .unwrap_or(14)
                .clamp(1, 90);
            let space = runtime.space.lock().await.clone();
            let today_local = Local::now().date_naive().format("%Y-%m-%d").to_string();
            let snap = {
                let db = runtime.db.lock().await;
                db.get_fitness_snapshot(&space, &today_local, days)
            };
            match snap {
                Ok(dto) => {
                    if let Ok(body) = serde_json::to_string(&dto) {
                        let _ = write_http_json(&mut stream, 200, &body).await;
                    }
                }
                Err(err) => {
                    let body = serde_json::json!({ "error": err.to_string() }).to_string();
                    let _ = write_http_json(&mut stream, 500, &body).await;
                }
            }
        }
        "/gps" => {
            let lat = query.get("lat").and_then(|s| s.parse::<f64>().ok());
            let lon = query.get("lon").and_then(|s| s.parse::<f64>().ok());
            let ele = query.get("ele").and_then(|s| s.parse::<f64>().ok());
            let speed = query.get("speed").and_then(|s| s.parse::<f64>().ok());
            let ts = query
                .get("ts_ms")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or_else(now_ms);
            let provider = query
                .get("provider")
                .cloned()
                .unwrap_or_else(|| "phone".to_string());

            if let (Some(lat_v), Some(lon_v)) = (lat, lon) {
                if !is_valid_coord(lat_v, lon_v) {
                    let body = serde_json::json!({ "ok": false, "error": "invalid lat/lon range" }).to_string();
                    let _ = write_http_json(&mut stream, 400, &body).await;
                    return;
                }
                *runtime.last_known_coord.lock().await = Some((lat_v, lon_v, ts));
                if provider == "phone" {
                    *runtime.last_phone_gps_ms.lock().await = ts;
                }
                let (suppressed, zone_name, gps_enabled, weight_kg) =
                    runtime.check_static_zone(Some((lat_v, lon_v))).await;
                let owner = runtime.owner.lock().await.clone();
                let space = runtime.space.lock().await.clone();
                let current_hr = runtime.status.lock().await.latest_hr_bpm;
                let mut recorded = false;
                let mut workout_active = false;

                {
                    let db = runtime.db.lock().await;
                    if let Ok(Some(tb)) = db.active_timeblock(&space)
                        && is_workout_activity(&tb.payload.activity_type) {
                            workout_active = true;
                            let gps_src = if !gps_enabled || suppressed {
                                "suppressed_static_zone"
                            } else {
                                provider.as_str()
                            };
                            if let Ok(Some(session_id)) = db.sync_workout_from_timeblock(
                                &owner,
                                &space,
                                Some(&tb),
                                gps_src,
                                zone_name.as_deref(),
                                0,
                                &[],
                                weight_kg,
                                ts,
                            )
                                && gps_enabled && !suppressed {
                                    recorded = db
                                        .append_workout_route_point(
                                            &owner,
                                            &space,
                                            &session_id,
                                            RoutePoint {
                                                ts_ms: ts,
                                                lat: lat_v,
                                                lon: lon_v,
                                                ele_m: ele,
                                                hr_bpm: current_hr,
                                                speed_mps: speed,
                                            },
                                            &provider,
                                        )
                                        .unwrap_or(false);
                                }
                        }
                }
                runtime.refresh_gps_hub_hint().await;
                if recorded {
                    runtime.emit_event("kronis-updated", &now_ms());
                }
                let body = serde_json::json!({
                    "ok": true,
                    "workout_active": workout_active,
                    "gps_suppressed": suppressed || !gps_enabled,
                    "static_zone": zone_name,
                    "recorded": recorded
                })
                .to_string();
                let _ = write_http_json(&mut stream, 200, &body).await;
            } else {
                let body = serde_json::json!({ "ok": false, "error": "missing lat/lon" }).to_string();
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        "/static-zone" => {
            let name = query
                .get("name")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Home".to_string());
            let radius_m = query
                .get("radius_m")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(150.0)
                .clamp(25.0, 5000.0);
            let explicit_lat = query.get("lat").and_then(|s| s.parse::<f64>().ok());
            let explicit_lon = query.get("lon").and_then(|s| s.parse::<f64>().ok());
            let coord = match (explicit_lat, explicit_lon) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => runtime
                    .last_known_coord
                    .lock()
                    .await
                    .map(|(a, b, _)| (a, b)),
            };
            if let Some((lat, lon)) = coord {
                if !is_valid_coord(lat, lon) {
                    let body = serde_json::json!({ "ok": false, "error": "invalid lat/lon range" }).to_string();
                    let _ = write_http_json(&mut stream, 400, &body).await;
                    return;
                }
                let mut settings = load_settings_file(&runtime.data_dir);
                settings
                    .static_zones
                    .retain(|z| !z.name.eq_ignore_ascii_case(&name));
                settings.static_zones.push(StaticSafeZone {
                    name: name.clone(),
                    lat,
                    lon,
                    radius_m,
                });
                let _ = save_settings_file(&runtime.data_dir, &settings);
                runtime.refresh_gps_hub_hint().await;
                let body = serde_json::json!({ "ok": true, "static_zones": settings.static_zones }).to_string();
                let _ = write_http_json(&mut stream, 200, &body).await;
            } else {
                let body = serde_json::json!({ "ok": false, "error": "no GPS fix available yet" }).to_string();
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        "/switch" => {
            if let Some(label) = query.get("label").filter(|s| !s.is_empty()) {
                let owner = runtime.owner.lock().await.clone();
                let space = runtime.space.lock().await.clone();
                let ts = now_ms();
                let clean_label = label.trim().to_string();
                let title = human_activity_label(&clean_label);
                {
                    let db = runtime.db.lock().await;
                    let micro_payload = MicroLabelPayload {
                        label: clean_label.clone(),
                        context: "widget".to_string(),
                        target_node_id: None,
                        is_negative: false,
                        ts_ms: ts,
                    };
                    if let Ok(val) = serde_json::to_value(&micro_payload) {
                        let _ = db.upsert_node(&Node {
                            id: new_uuid_v7(),
                            kind: "MicroLabel".to_string(),
                            space: space.clone(),
                            owner: owner.clone(),
                            created_at: ts,
                            updated_at: ts,
                            deleted: false,
                            payload: val,
                        });
                    }
                    let _ = db.start_or_switch_timeblock(
                        &owner,
                        &space,
                        ts,
                        &clean_label,
                        &title,
                        "widget",
                        vec![format!("widget:{clean_label}")],
                    );
                }
                let _ = runtime
                    .touch_device_presence(
                        &runtime.device_id,
                        &runtime.device_name,
                        &runtime.device_kind,
                        Some("0.0.0.0:11204".to_string()),
                        true,
                    )
                    .await;
                let _ = runtime.evaluate_priority_alert().await;
                runtime.refresh_gps_hub_hint().await;
                runtime.request_immediate_sync();
                runtime.emit_event("kronis-updated", &now_ms());
            }
            let status = runtime.widget_status().await;
            if let Ok(body) = serde_json::to_string(&status) {
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        "/resolve" => {
            if let Some(inf_id) = query.get("id").filter(|s| !s.is_empty()) {
                let accept = query
                    .get("accept")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
                let owner = runtime.owner.lock().await.clone();
                let space = runtime.space.lock().await.clone();
                let ts = now_ms();
                let resolved = {
                    let db = runtime.db.lock().await;
                    resolve_inference_in_db(&db, &owner, &space, inf_id, accept, ts).is_ok()
                };
                if resolved {
                    let _ = runtime
                        .touch_device_presence(
                            &runtime.device_id,
                            &runtime.device_name,
                            &runtime.device_kind,
                            Some("0.0.0.0:11204".to_string()),
                            true,
                        )
                        .await;
                    runtime.broadcast_alert_resolution().await;
                    runtime.refresh_gps_hub_hint().await;
                    runtime.request_immediate_sync();
                }
            }
            let status = runtime.widget_status().await;
            if let Ok(body) = serde_json::to_string(&status) {
                let _ = write_http_json(&mut stream, 200, &body).await;
            }
        }
        _ => {
            let _ = write_http_json(&mut stream, 404, r#"{"error":"not_found"}"#).await;
        }
    }
}

async fn write_http_json(stream: &mut TcpStream, code: u16, body: &str) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "Not Found",
    };
    let header = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nCache-Control: no-store, no-cache, must-revalidate\r\nPragma: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body.as_bytes()).await?;
    }
    stream.flush().await
}

fn parse_query(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn telemetry_offsets_path(data_dir: &Path) -> PathBuf {
    data_dir.join("telemetry_offsets.json")
}

fn load_telemetry_offsets(data_dir: &Path) -> HashMap<PathBuf, u64> {
    let p = telemetry_offsets_path(data_dir);
    let Ok(raw) = std::fs::read_to_string(p) else {
        return HashMap::new();
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, u64>>(&raw) else {
        return HashMap::new();
    };
    map.into_iter().map(|(k, v)| (PathBuf::from(k), v)).collect()
}

fn save_telemetry_offsets(data_dir: &Path, offsets: &HashMap<PathBuf, u64>) {
    let serializable: HashMap<String, u64> = offsets
        .iter()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), *v))
        .collect();
    if let Ok(json) = serde_json::to_string(&serializable) {
        let dest = telemetry_offsets_path(data_dir);
        let tmp = data_dir.join(format!(".telemetry_offsets.tmp.{}", std::process::id()));
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, dest);
        }
    }
}

fn peer_cursor_key(peer: &MeshPeerDto, space: &str) -> String {
    if let Some(pk) = peer.pubkey_hex.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("pk:{}::{space}", pk.to_ascii_lowercase());
    }
    let id = peer.id.trim();
    if !id.is_empty() {
        return format!("id:{id}::{space}");
    }
    format!("{}::{space}", peer.addr.trim())
}

pub(crate) fn update_mesh_peer_addr_by_pubkey(
    data_dir: &Path,
    pubkey_hex: &str,
    new_addr: std::net::SocketAddr,
) -> bool {
    upsert_trusted_mesh_peer(data_dir, pubkey_hex, new_addr, None)
}

pub(crate) fn upsert_trusted_mesh_peer(
    data_dir: &Path,
    pubkey_hex: &str,
    new_addr: std::net::SocketAddr,
    label_opt: Option<&str>,
) -> bool {
    if new_addr.ip().is_loopback() || new_addr.ip().is_unspecified() {
        return false;
    }
    let target_pk = pubkey_hex.trim().to_ascii_lowercase();
    if target_pk.is_empty() {
        return false;
    }
    let label_clean = label_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut cfg = load_mesh_config_file(data_dir);
    let new_addr_str = new_addr.to_string();
    let new_ip = new_addr.ip();

    // 1. Exact pubkey match
    let mut matched_pk = false;
    let mut changed = false;
    for peer in &mut cfg.peers {
        let matches_pk = peer
            .pubkey_hex
            .as_deref()
            .map(|k| k.trim().to_ascii_lowercase() == target_pk)
            .unwrap_or(false);
        if matches_pk {
            matched_pk = true;
            if peer.addr.trim() != new_addr_str {
                peer.addr = new_addr_str.clone();
                changed = true;
            }
            if peer.label.trim().is_empty()
                && let Some(ref lbl) = label_clean
            {
                peer.label = lbl.clone();
                changed = true;
            }
        }
    }
    if matched_pk {
        if changed {
            let _ = save_mesh_config_file(data_dir, &cfg);
        }
        return changed;
    }

    // 2. Only adopt legacy entries or auto-insert if pubkey is trusted.
    let is_trusted = cfg
        .trusted_pubkeys
        .iter()
        .any(|k| k.trim().to_ascii_lowercase() == target_pk);
    if !is_trusted {
        return false;
    }

    // Adopt a legacy pubkey-less entry matching by IP or device label.
    for peer in &mut cfg.peers {
        let missing_pk = peer
            .pubkey_hex
            .as_deref()
            .map(|k| k.trim().is_empty())
            .unwrap_or(true);
        if !missing_pk {
            continue;
        }
        let ip_match = peer
            .addr
            .trim()
            .parse::<std::net::SocketAddr>()
            .map(|a| a.ip() == new_ip)
            .unwrap_or(false);
        let label_match = label_clean
            .as_deref()
            .map(|l| peer.label.trim().eq_ignore_ascii_case(l))
            .unwrap_or(false);
        if ip_match || label_match {
            peer.pubkey_hex = Some(target_pk);
            if peer.addr.trim() != new_addr_str {
                peer.addr = new_addr_str;
            }
            let _ = save_mesh_config_file(data_dir, &cfg);
            return true;
        }
    }

    // 3. Auto-insert trusted peer so manual pairing/IP entry is never needed.
    let short_pk = if target_pk.len() >= 8 {
        &target_pk[..8]
    } else {
        &target_pk
    };
    cfg.peers.push(MeshPeerDto {
        id: format!("peer-{short_pk}"),
        label: label_clean.unwrap_or_else(|| format!("kronis-{short_pk}")),
        addr: new_addr_str,
        added_at_ms: now_ms(),
        pubkey_hex: Some(target_pk),
    });
    let _ = save_mesh_config_file(data_dir, &cfg);
    true
}

fn backfill_mesh_peer_pubkey(data_dir: &Path, addr: &str, pubkey_hex: &str) -> bool {
    let target_addr = addr.trim();
    let pk = pubkey_hex.trim().to_ascii_lowercase();
    if target_addr.is_empty() || pk.is_empty() {
        return false;
    }
    let mut cfg = load_mesh_config_file(data_dir);
    let mut changed = false;
    for peer in &mut cfg.peers {
        let missing_pk = peer
            .pubkey_hex
            .as_deref()
            .map(|k| k.trim().is_empty())
            .unwrap_or(true);
        if missing_pk && peer.addr.trim() == target_addr {
            peer.pubkey_hex = Some(pk.clone());
            changed = true;
        }
    }
    if changed {
        let _ = save_mesh_config_file(data_dir, &cfg);
    }
    changed
}

fn sync_cursors_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sync_cursors.json")
}

fn load_sync_cursors(data_dir: &Path) -> HashMap<String, (i64, i64)> {
    let p = sync_cursors_path(data_dir);
    let Ok(raw) = std::fs::read_to_string(p) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_sync_cursors(data_dir: &Path, cursors: &HashMap<String, (i64, i64)>) {
    if let Ok(json) = serde_json::to_string(cursors) {
        let dest = sync_cursors_path(data_dir);
        let tmp = data_dir.join(format!(".sync_cursors.tmp.{}", std::process::id()));
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, dest);
        }
    }
}

fn telemetry_micro_label_id(
    device_id: &str,
    ts_ms: i64,
    context: &str,
    label: &str,
    is_negative: bool,
) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let feed = |b: u8, s1: &mut u64, s2: &mut u64| {
        *s1 ^= u64::from(b);
        *s1 = s1.wrapping_mul(0x100000001b3);
        *s2 = s2.wrapping_mul(0x100000001b3) ^ u64::from(b);
    };
    for part in [
        device_id.as_bytes(),
        &ts_ms.to_le_bytes(),
        context.as_bytes(),
        label.to_ascii_lowercase().as_bytes(),
        &[u8::from(is_negative)],
    ] {
        feed(0xff, &mut h1, &mut h2);
        for &b in part {
            feed(b, &mut h1, &mut h2);
        }
    }
    format!("ml:tel:{h1:016x}{h2:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn single_mesh_ai_leader_prefers_nixos_then_phone_then_cpu() {
        let dir = std::env::temp_dir().join(format!("kronis-ai-elect-{}", new_uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let test_cfg = crate::theme::AppSettingsDto {
            ai_backend: "pattern_fusion".to_string(),
            ..Default::default()
        };
        let _ = crate::theme::save_settings_file(&dir, &test_cfg);
        let db = Arc::new(Mutex::new(KronisDb::open(&dir.join("kronis.db")).unwrap()));
        {
            let lock = db.lock().await;
            lock.seed_day_one("dr42", "private").unwrap();
        }
        let owner = Arc::new(Mutex::new("dr42".to_string()));
        let space = Arc::new(Mutex::new("private".to_string()));
        let key = Arc::new(SigningKey::from_bytes(&[7u8; 32]));
        let rt = LiveRuntime::new(
            dir.clone(),
            db.clone(),
            owner,
            space,
            key,
            "dev-fedora".to_string(),
            "saheli-lappy".to_string(),
            "desktop".to_string(),
            "127.0.0.1:11210".to_string(),
            "home".to_string(),
        );
        let now = now_ms();

        // Phone (200) and NixOS (300) both live -> NixOS wins
        for (id, name, kind, tier, hb) in [
            ("dev-phone", "Nothing Phone 3a", "phone", 200u16, now),
            ("dev-nixos", "nixos", "desktop", 300u16, now),
        ] {
            let payload = DevicePresencePayload {
                device_id: id.to_string(),
                device_name: name.to_string(),
                device_kind: kind.to_string(),
                last_active_ms: now - 120_000,
                sync_addr: Some("0.0.0.0:11204".to_string()),
                location_zone: Some("home".to_string()),
                ai_tier: Some(tier),
                ai_role: None,
                ai_heartbeat_ms: Some(hb),
                system_one_ready: None,
                telemetry_context: None,
            };
            let node = Node {
                id: format!("presence-dr42-{id}"),
                kind: "DevicePresence".to_string(),
                space: "private".to_string(),
                owner: "dr42".to_string(),
                created_at: now,
                updated_at: now,
                deleted: false,
                payload: serde_json::to_value(payload).unwrap(),
            };
            db.lock().await.upsert_node(&node).unwrap();
        }

        let elected = rt.elect_ai_leader().await;
        assert_eq!(elected.device_id, "dev-nixos");
        assert!(!elected.is_self);

        // When NixOS heartbeat expires, Phone NPU (200) takes over
        let stale_nix = DevicePresencePayload {
            device_id: "dev-nixos".to_string(),
            device_name: "nixos".to_string(),
            device_kind: "desktop".to_string(),
            last_active_ms: now - 300_000,
            sync_addr: Some("0.0.0.0:11204".to_string()),
            location_zone: Some("home".to_string()),
            ai_tier: Some(300),
            ai_role: Some("nixos_gpu".to_string()),
            ai_heartbeat_ms: Some(now - AI_LEADER_TTL_MS - 5_000),
            system_one_ready: None,
            telemetry_context: None,
        };
        let nix_node = Node {
            id: "presence-dr42-dev-nixos".to_string(),
            kind: "DevicePresence".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: now,
            updated_at: now,
            deleted: false,
            payload: serde_json::to_value(stale_nix).unwrap(),
        };
        db.lock().await.upsert_node(&nix_node).unwrap();

        let failover_phone = rt.elect_ai_leader().await;
        assert_eq!(failover_phone.device_id, "dev-phone");
        assert!(!failover_phone.is_self);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn evaluate_ai_does_not_bounce_back_to_just_closed_block() {
        let dir = std::env::temp_dir().join(format!("kronis-ai-nobounce-{}", new_uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Arc::new(Mutex::new(KronisDb::open(&dir.join("kronis.db")).unwrap()));
        let now = now_ms();
        {
            let lock = db.lock().await;
            lock.seed_day_one("dr42", "private").unwrap();
            // User was doing academic admin, then manually switched to coffee 45s ago.
            lock.start_or_switch_timeblock(
                "dr42",
                "private",
                now - 600_000,
                "admin.academic",
                "Academic Admin",
                "manual",
                vec!["ui:manual".to_string(), "cluster:cluster-phys-0000".to_string()],
            )
            .unwrap();
            lock.start_or_switch_timeblock(
                "dr42",
                "private",
                now - 45_000,
                "break.meal",
                "Coffee",
                "manual",
                vec!["ui:manual".to_string()],
            )
            .unwrap();
        }

        let owner = Arc::new(Mutex::new("dr42".to_string()));
        let space = Arc::new(Mutex::new("private".to_string()));
        let key = Arc::new(SigningKey::from_bytes(&[9u8; 32]));
        let rt = LiveRuntime::new(
            dir.clone(),
            db.clone(),
            owner,
            space,
            key,
            "dev-fed".to_string(),
            "saheli-lappy".to_string(),
            "desktop".to_string(),
            "127.0.0.1:11210".to_string(),
            "home".to_string(),
        );

        // Push sedentary events spanning before & after switch
        {
            let mut buf = rt.rolling_events.lock().await;
            for offset in [-120_000i64, -90_000, -35_000, -15_000, -5_000] {
                buf.push_back(AiEvent {
                    ts_ms: now + offset,
                    kind: "accel".to_string(),
                    values: vec![0.1, 0.0, 9.81],
                    value: None,
                    state: None,
                    flag: None,
                    extra: Map::new(),
                });
            }
        }

        let ctx = DetectedContext {
            location_zone: "home".to_string(),
            active_app: None,
            screen_locked: false,
            is_night: false,
        };
        let emitted = rt.evaluate_ai(ctx, true, false).await;
        assert!(!emitted, "must not bounce back to admin.academic right after switching to Coffee");

        let pending = db
            .lock()
            .await
            .list_nodes_by_kind("ActivityInference", "private")
            .unwrap();
        assert!(pending.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn resolve_inference_and_watch_wrong_label_are_idempotent_and_exact() {
        let dir = std::env::temp_dir().join(format!("kronis-verdict-{}", new_uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Arc::new(Mutex::new(KronisDb::open(&dir.join("kronis.db")).unwrap()));
        let now = now_ms();
        let inf_id = new_uuid_v7();
        let tb_early = now - 600_000;
        let tb_late = now - 60_000;
        {
            let lock = db.lock().await;
            lock.seed_day_one("dr42", "private").unwrap();
            lock.start_or_switch_timeblock("dr42", "private", tb_early, "break.rest", "Rest", "manual", vec![])
                .unwrap();
            lock.start_or_switch_timeblock("dr42", "private", tb_late, "coding", "Coding", "manual", vec![])
                .unwrap();
            lock.upsert_node(&Node {
                id: inf_id.clone(),
                kind: "ActivityInference".to_string(),
                space: "private".to_string(),
                owner: "dr42".to_string(),
                created_at: now - 30_000,
                updated_at: now - 30_000,
                deleted: false,
                payload: serde_json::json!({
                    "label": "break.meal",
                    "confidence": 0.72,
                    "evidence": ["laya"],
                    "band": "propose",
                    "model_version": "laya"
                }),
            })
            .unwrap();

            // Resolving same inference twice produces one canonical MicroLabel row.
            let (m1, _) = resolve_inference_in_db(&lock, "dr42", "private", &inf_id, false, now - 10_000).unwrap();
            let (m2, _) = resolve_inference_in_db(&lock, "dr42", "private", &inf_id, false, now - 5_000).unwrap();
            assert_eq!(m1, m2);
            let mls = lock.list_nodes_by_kind("MicroLabel", "private").unwrap();
            assert_eq!(mls.len(), 1);
            assert_eq!(mls[0].payload["label"], "break.meal");
        }

        // Write a historical "Wrong label" telemetry event during tb_early and ingest twice via restart.
        let tel_file = dir.join("telemetry/dr42/watch-test/1.jsonl");
        std::fs::create_dir_all(tel_file.parent().unwrap()).unwrap();
        let line = serde_json::json!({
            "schema": 2,
            "device_id": "watch-test",
            "owner_id": "dr42",
            "sent_at_ms": tb_early + 10_000,
            "samples": [],
            "events": [{
                "ts_ms": tb_early + 10_000,
                "kind": "micro_label",
                "label": "Wrong label",
                "context": "watch",
                "is_negative": true
            }]
        })
        .to_string();
        std::fs::write(&tel_file, format!("{line}\n")).unwrap();

        let owner = Arc::new(Mutex::new("dr42".to_string()));
        let space = Arc::new(Mutex::new("private".to_string()));
        let key = Arc::new(SigningKey::from_bytes(&[3u8; 32]));
        let rt1 = LiveRuntime::new(
            dir.clone(),
            db.clone(),
            owner.clone(),
            space.clone(),
            key.clone(),
            "dev-fed".into(),
            "saheli-lappy".into(),
            "desktop".into(),
            "127.0.0.1:11210".into(),
            "home".into(),
        );
        let (b1, _, _) = rt1.ingest_new_jsonl_lines().await;
        assert_eq!(b1, 1);

        // Simulated restart with persisted offsets: 0 batches re-read!
        let rt2 = LiveRuntime::new(
            dir.clone(),
            db.clone(),
            owner,
            space,
            key,
            "dev-fed".into(),
            "saheli-lappy".into(),
            "desktop".into(),
            "127.0.0.1:11210".into(),
            "home".into(),
        );
        let (b2, _, _) = rt2.ingest_new_jsonl_lines().await;
        assert_eq!(b2, 0);

        let mls = db.lock().await.list_nodes_by_kind("MicroLabel", "private").unwrap();
        assert_eq!(mls.len(), 2);
        let watch_ml = mls.iter().find(|n| n.id.starts_with("ml:tel:")).unwrap();
        // Resolved actual activity label ("break.rest") instead of literal "Wrong label" or later "coding".
        assert_eq!(watch_ml.payload["label"], "break.rest");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn peer_addr_learning_and_cursor_keying_survive_ip_shift() {
        let dir = std::env::temp_dir().join(format!("kronis_peer_learn_{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let peer_pk = "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899";
        let peer = MeshPeerDto {
            id: "phone-1".to_string(),
            label: "Nothing Phone".to_string(),
            addr: "192.168.1.8:11204".to_string(),
            added_at_ms: 1,
            pubkey_hex: Some(peer_pk.to_string()),
        };
        let mut cfg = crate::theme::MeshConfigDto::default();
        cfg.peers.push(peer.clone());
        save_mesh_config_file(&dir, &cfg).unwrap();

        // Cursor key is tied to pubkey, not IP.
        let key_before = peer_cursor_key(&peer, "private");
        assert_eq!(key_before, format!("pk:{peer_pk}::private"));

        // Loopback & unknown pubkeys must be ignored.
        assert!(!update_mesh_peer_addr_by_pubkey(
            &dir,
            peer_pk,
            "127.0.0.1:11204".parse().unwrap()
        ));
        assert!(!update_mesh_peer_addr_by_pubkey(
            &dir,
            "deadbeef",
            "192.168.1.42:11204".parse().unwrap()
        ));

        // Known peer on a new LAN IP updates cleanly and preserves cursor key.
        assert!(update_mesh_peer_addr_by_pubkey(
            &dir,
            &peer_pk.to_ascii_uppercase(),
            "192.168.1.42:11204".parse().unwrap()
        ));
        let updated = load_mesh_config_file(&dir);
        assert_eq!(updated.peers[0].addr, "192.168.1.42:11204");
        assert_eq!(peer_cursor_key(&updated.peers[0], "private"), key_before);

        // No-op when address is unchanged.
        assert!(!update_mesh_peer_addr_by_pubkey(
            &dir,
            peer_pk,
            "192.168.1.42:11204".parse().unwrap()
        ));

        // Legacy peer with pubkey_hex=None gets adopted when trusted pubkey connects from same IP.
        let nix_pk = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";
        let phone_pk = "ffeeddccbbaa00998877665544332211ffeeddccbbaa00998877665544332211";
        let mut cfg2 = crate::theme::MeshConfigDto::default();
        cfg2.trusted_pubkeys.push(nix_pk.to_string());
        cfg2.trusted_pubkeys.push(phone_pk.to_string());
        cfg2.peers.push(MeshPeerDto {
            id: "peer-nix".to_string(),
            label: "nix-laptop".to_string(),
            addr: "192.168.1.128:11204".to_string(),
            added_at_ms: 1,
            pubkey_hex: None,
        });
        save_mesh_config_file(&dir, &cfg2).unwrap();

        assert!(upsert_trusted_mesh_peer(
            &dir,
            nix_pk,
            "192.168.1.128:11204".parse().unwrap(),
            Some("nixos")
        ));
        // Second trusted peer not listed in peers yet is auto-inserted without manual pairing.
        assert!(upsert_trusted_mesh_peer(
            &dir,
            phone_pk,
            "192.168.1.3:11204".parse().unwrap(),
            Some("nothing-a059")
        ));
        // Untrusted pubkey is never auto-inserted.
        assert!(!upsert_trusted_mesh_peer(
            &dir,
            "9999999999999999999999999999999999999999999999999999999999999999",
            "192.168.1.99:11204".parse().unwrap(),
            Some("stranger")
        ));

        let final_cfg = load_mesh_config_file(&dir);
        assert_eq!(final_cfg.peers.len(), 2);
        assert_eq!(
            final_cfg.peers[0].pubkey_hex.as_deref(),
            Some(nix_pk)
        );
        assert_eq!(final_cfg.peers[1].addr, "192.168.1.3:11204");
        assert_eq!(final_cfg.peers[1].label, "nothing-a059");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
