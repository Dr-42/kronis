use std::path::{Path, PathBuf};

use kronis_core::{types::now_ms, KronisDb, Node};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{nudge_daemon, AppState};

pub const VALID_THEMES: [&str; 12] = [
    "void",
    "plasma",
    "moss",
    "dusk",
    "paper",
    "copper",
    "abyss",
    "crimson",
    "nordic",
    "olive",
    "phosphor",
    "chalk",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ThemeFile {
    theme_id: String,
    #[serde(default)]
    updated_at: i64,
}

fn default_location_zone() -> String {
    "desk".to_string()
}

fn default_hub_addr() -> String {
    "0.0.0.0:11210".to_string()
}

fn default_true() -> bool {
    true
}

fn default_body_weight_kg() -> f64 {
    70.0
}

fn default_zone_radius_m() -> f64 {
    150.0
}

fn default_ai_backend() -> String {
    "system_one_http".to_string()
}

pub fn default_system_one_url() -> Option<String> {
    None
}

fn default_system_one_model() -> Option<String> {
    Some("laya-onnx-native".to_string())
}

pub const VALID_WATCH_MENU_MODES: [&str; 3] = ["grid", "wheel", "list"];

pub fn default_watch_menu_mode() -> String {
    "grid".to_string()
}

pub fn normalize_watch_menu_mode(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if VALID_WATCH_MENU_MODES.contains(&trimmed.as_str()) {
        trimmed
    } else {
        default_watch_menu_mode()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StaticSafeZone {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default = "default_zone_radius_m")]
    pub radius_m: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettingsDto {
    pub owner: String,
    pub space: String,
    pub display_name: String,
    #[serde(default = "default_hub_addr")]
    pub telemetry_hub_addr: String,
    #[serde(default = "default_location_zone")]
    pub location_zone: String,
    #[serde(default = "default_true")]
    pub gps_tracking_enabled: bool,
    #[serde(default = "default_body_weight_kg")]
    pub body_weight_kg: f64,
    #[serde(default)]
    pub static_zones: Vec<StaticSafeZone>,
    #[serde(default = "default_ai_backend")]
    pub ai_backend: String,
    #[serde(default = "default_system_one_url")]
    pub system_one_url: Option<String>,
    #[serde(default = "default_system_one_model")]
    pub system_one_model: Option<String>,
    #[serde(default = "default_watch_menu_mode")]
    pub watch_menu_mode: String,
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    #[serde(default)]
    pub oauth_client_secret: Option<String>,
    #[serde(default)]
    pub oauth_client_secret_configured: bool,
    #[serde(default)]
    pub ai_tier_override: Option<u16>,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default)]
    pub selected_pack_id: Option<String>,
}

impl Default for AppSettingsDto {
    fn default() -> Self {
        Self {
            owner: "local".to_string(),
            space: "private".to_string(),
            display_name: "Local User".to_string(),
            telemetry_hub_addr: default_hub_addr(),
            location_zone: default_location_zone(),
            gps_tracking_enabled: true,
            body_weight_kg: default_body_weight_kg(),
            static_zones: Vec::new(),
            ai_backend: default_ai_backend(),
            system_one_url: default_system_one_url(),
            system_one_model: default_system_one_model(),
            watch_menu_mode: default_watch_menu_mode(),
            oauth_client_id: None,
            oauth_client_secret: None,
            oauth_client_secret_configured: false,
            ai_tier_override: None,
            onboarding_completed: false,
            selected_pack_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshPeerDto {
    pub id: String,
    pub label: String,
    pub addr: String,
    pub added_at_ms: i64,
    #[serde(default)]
    pub pubkey_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshConfigDto {
    #[serde(default = "default_hub_addr")]
    pub hub_addr: String,
    #[serde(default)]
    pub peers: Vec<MeshPeerDto>,
    #[serde(default)]
    pub trusted_pubkeys: Vec<String>,
    #[serde(default)]
    pub require_signed_hub: bool,
}

impl Default for MeshConfigDto {
    fn default() -> Self {
        Self {
            hub_addr: default_hub_addr(),
            peers: Vec::new(),
            trusted_pubkeys: Vec::new(),
            require_signed_hub: false,
        }
    }
}

pub fn fallback_ai_tier_for_device(device_kind: &str, device_name: &str) -> (u16, &'static str) {
    let lower_name = device_name.to_ascii_lowercase();
    let lower_kind = device_kind.to_ascii_lowercase();
    if lower_name.contains("nixos") {
        (300, "nixos_gpu")
    } else if lower_kind == "phone" || lower_kind == "android" {
        (200, "phone_npu")
    } else if lower_kind == "watch" {
        (10, "watch")
    } else {
        (100, "desktop_cpu")
    }
}

pub fn detect_ai_tier_and_role(
    settings: &AppSettingsDto,
    device_kind: &str,
    device_name: &str,
) -> (u16, &'static str) {
    if let Some(ov) = settings.ai_tier_override {
        let role = match ov {
            250.. => "nixos_gpu",
            150..=249 => "phone_npu",
            50..=149 => "desktop_cpu",
            _ => "watch",
        };
        return (ov, role);
    }
    if cfg!(target_os = "android") {
        return (200, "phone_npu");
    }
    let has_discrete_gpu = Path::new("/dev/nvidia0").exists()
        || Path::new("/proc/driver/nvidia/version").exists();
    let is_gpu_host = has_discrete_gpu
        || Path::new("/etc/NIXOS").exists()
        || std::fs::read_to_string("/etc/os-release")
            .map(|s| s.to_ascii_lowercase().contains("id=nixos"))
            .unwrap_or(false)
        || device_name.to_ascii_lowercase().contains("nixos")
        || device_name.to_ascii_lowercase().contains("gpu");
    if is_gpu_host {
        return (300, "workstation_gpu");
    }
    fallback_ai_tier_for_device(device_kind, device_name)
}

pub fn detect_device_kind() -> String {
    if cfg!(target_os = "android") {
        "phone".to_string()
    } else {
        "desktop".to_string()
    }
}

pub fn detect_device_name() -> String {
    if cfg!(target_os = "android") {
        return "Android Phone".to_string();
    }
    if let Ok(name) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(name) = std::env::var("HOSTNAME") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "Linux Desktop".to_string()
}

pub fn resolve_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("failed resolving app_local_data_dir: {e}"))?;
    if !dir.exists() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed creating app_local_data_dir: {e}"))?;
    }
    Ok(dir)
}

#[allow(dead_code)]
pub fn resolve_linux_data_dir() -> Result<PathBuf, String> {
    let base = if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            PathBuf::from(xdg)
        } else {
            let home = std::env::var("HOME")
                .map_err(|_| "HOME environment variable is unset".to_string())?;
            PathBuf::from(home).join(".local").join("share")
        }
    } else {
        let home = std::env::var("HOME")
            .map_err(|_| "HOME environment variable is unset".to_string())?;
        PathBuf::from(home).join(".local").join("share")
    };
    let dir = base.join("org.dr42.kronis");
    if !dir.exists() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed creating data dir {}: {e}", dir.display()))?;
    }
    Ok(dir)
}

pub fn load_settings_file(data_dir: &Path) -> AppSettingsDto {
    let path = data_dir.join("settings.json");
    if let Ok(raw) = std::fs::read_to_string(&path)
        && let Ok(parsed) = serde_json::from_str::<AppSettingsDto>(&raw) {
            return parsed;
        }
    AppSettingsDto::default()
}

pub fn save_settings_file(data_dir: &Path, settings: &AppSettingsDto) -> Result<(), String> {
    let path = data_dir.join("settings.json");
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    kronis_sync::write_private_file(&path, json.as_bytes()).map_err(|e| e.to_string())
}

pub fn load_mesh_config_file(data_dir: &Path) -> MeshConfigDto {
    let path = data_dir.join("mesh_config.json");
    if let Ok(raw) = std::fs::read_to_string(&path)
        && let Ok(parsed) = serde_json::from_str::<MeshConfigDto>(&raw) {
            return parsed;
        }
    MeshConfigDto::default()
}

pub fn save_mesh_config_file(data_dir: &Path, config: &MeshConfigDto) -> Result<(), String> {
    let path = data_dir.join("mesh_config.json");
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    kronis_sync::write_private_file(&path, json.as_bytes()).map_err(|e| e.to_string())
}

pub fn pref_theme_node_id(space: &str) -> String {
    format!("pref:{space}:ui_theme")
}

pub fn pref_watch_menu_node_id(space: &str) -> String {
    format!("pref:{space}:watch_menu")
}

pub fn read_synced_watch_menu_mode(db: &KronisDb, space: &str) -> Option<(String, i64)> {
    let node = db.get_node(&pref_watch_menu_node_id(space)).ok().flatten()?;
    if node.deleted {
        return None;
    }
    let mode = node
        .payload
        .get("watch_menu_mode")
        .and_then(|v| v.as_str())?;
    let normalized = normalize_watch_menu_mode(mode);
    Some((normalized, node.updated_at))
}

pub fn write_synced_watch_menu_mode(
    db: &KronisDb,
    owner: &str,
    space: &str,
    mode: &str,
    ts_ms: i64,
) -> Result<(), String> {
    let id = pref_watch_menu_node_id(space);
    let created_at = db
        .get_node(&id)
        .ok()
        .flatten()
        .map(|n| n.created_at)
        .unwrap_or(ts_ms);
    let normalized = normalize_watch_menu_mode(mode);
    let node = Node {
        id,
        kind: "UserPreference".to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at,
        updated_at: ts_ms,
        deleted: false,
        payload: serde_json::json!({
            "key": "watch_menu",
            "watch_menu_mode": normalized,
        }),
    };
    db.upsert_node(&node).map_err(|e| e.to_string())
}

pub fn resolve_effective_watch_menu_mode(data_dir: &Path, db: &KronisDb) -> String {
    let local = load_settings_file(data_dir);
    let local_ts = std::fs::metadata(data_dir.join("settings.json"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    if let Some((synced_mode, synced_ts)) = read_synced_watch_menu_mode(db, &local.space)
        && synced_ts > local_ts
    {
        return synced_mode;
    }
    normalize_watch_menu_mode(&local.watch_menu_mode)
}

pub fn load_local_theme_file(data_dir: &Path) -> Option<(String, i64)> {
    let path = data_dir.join("theme.json");
    if !path.exists() {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let parsed = serde_json::from_str::<ThemeFile>(&raw).ok()?;
    if VALID_THEMES.contains(&parsed.theme_id.as_str()) {
        Some((parsed.theme_id, parsed.updated_at))
    } else {
        None
    }
}

pub fn write_local_theme_file(data_dir: &Path, theme_id: &str, updated_at: i64) -> Result<(), String> {
    let path = data_dir.join("theme.json");
    let json = serde_json::to_string_pretty(&ThemeFile {
        theme_id: theme_id.to_string(),
        updated_at,
    })
    .map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

pub fn read_synced_theme(db: &KronisDb, space: &str) -> Option<(String, i64)> {
    let node = db.get_node(&pref_theme_node_id(space)).ok().flatten()?;
    if node.deleted {
        return None;
    }
    let theme_id = node
        .payload
        .get("theme_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())?;
    if VALID_THEMES.contains(&theme_id.as_str()) {
        Some((theme_id, node.updated_at))
    } else {
        None
    }
}

pub fn write_synced_theme(
    db: &KronisDb,
    owner: &str,
    space: &str,
    theme_id: &str,
    ts_ms: i64,
) -> Result<(), String> {
    let id = pref_theme_node_id(space);
    let created_at = db
        .get_node(&id)
        .ok()
        .flatten()
        .map(|n| n.created_at)
        .unwrap_or(ts_ms);
    let node = Node {
        id,
        kind: "UserPreference".to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at,
        updated_at: ts_ms,
        deleted: false,
        payload: serde_json::json!({
            "key": "ui_theme",
            "theme_id": theme_id,
        }),
    };
    db.upsert_node(&node).map_err(|e| e.to_string())
}

pub fn resolve_effective_theme(data_dir: &Path, db: &KronisDb, owner: &str, space: &str) -> String {
    let local = load_local_theme_file(data_dir);
    let synced = read_synced_theme(db, space);
    match (local, synced) {
        (Some((l_theme, l_ts)), Some((s_theme, s_ts))) => {
            if s_ts >= l_ts {
                if s_theme != l_theme || s_ts > l_ts {
                    let _ = write_local_theme_file(data_dir, &s_theme, s_ts);
                }
                s_theme
            } else {
                let _ = write_synced_theme(db, owner, space, &l_theme, l_ts);
                l_theme
            }
        }
        (None, Some((s_theme, s_ts))) => {
            let _ = write_local_theme_file(data_dir, &s_theme, s_ts);
            s_theme
        }
        (Some((l_theme, l_ts)), None) => {
            let sync_ts = if l_ts > 0 { l_ts } else { now_ms() };
            let _ = write_synced_theme(db, owner, space, &l_theme, sync_ts);
            l_theme
        }
        (None, None) => "void".to_string(),
    }
}

#[tauri::command]
pub async fn get_theme(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let dir = resolve_data_dir(&app)?;
    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    let db = state.db.lock().await;
    Ok(resolve_effective_theme(&dir, &db, &owner, &space))
}

#[tauri::command]
pub async fn save_theme(
    theme_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::security::require_unlocked(&state).await?;
    if !VALID_THEMES.contains(&theme_id.as_str()) {
        return Err(format!("unsupported theme: {theme_id}"));
    }
    let dir = resolve_data_dir(&app)?;
    let ts_ms = now_ms();
    write_local_theme_file(&dir, &theme_id, ts_ms)?;
    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    {
        let db = state.db.lock().await;
        write_synced_theme(&db, &owner, &space, &theme_id, ts_ms)?;
    }
    {
        let mut live_st = state.live.status.lock().await;
        live_st.active_theme = Some(theme_id);
    }
    let _ = app.emit("kronis-updated", ts_ms);
    if state.daemon_managed {
        nudge_daemon(&state.data_dir, "/reload").await;
    } else {
        state.live.wake_notify.notify_one();
    }
    Ok(())
}
