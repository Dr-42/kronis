use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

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
}

impl Default for AppSettingsDto {
    fn default() -> Self {
        Self {
            owner: "dr42".to_string(),
            space: "private".to_string(),
            display_name: "Dr-42".to_string(),
            telemetry_hub_addr: default_hub_addr(),
            location_zone: default_location_zone(),
            gps_tracking_enabled: true,
            body_weight_kg: default_body_weight_kg(),
            static_zones: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshPeerDto {
    pub id: String,
    pub label: String,
    pub addr: String,
    pub added_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshConfigDto {
    #[serde(default = "default_hub_addr")]
    pub hub_addr: String,
    #[serde(default)]
    pub peers: Vec<MeshPeerDto>,
    #[serde(default)]
    pub trusted_pubkeys: Vec<String>,
}

impl Default for MeshConfigDto {
    fn default() -> Self {
        Self {
            hub_addr: default_hub_addr(),
            peers: Vec::new(),
            trusted_pubkeys: Vec::new(),
        }
    }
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
    std::fs::write(&path, json).map_err(|e| e.to_string())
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
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_theme(app: AppHandle) -> Result<String, String> {
    let dir = resolve_data_dir(&app)?;
    let path = dir.join("theme.json");
    if !path.exists() {
        return Ok("void".to_string());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if let Ok(parsed) = serde_json::from_str::<ThemeFile>(&raw)
        && VALID_THEMES.contains(&parsed.theme_id.as_str()) {
            return Ok(parsed.theme_id);
        }
    Ok("void".to_string())
}

#[tauri::command]
pub fn save_theme(theme_id: String, app: AppHandle) -> Result<(), String> {
    if !VALID_THEMES.contains(&theme_id.as_str()) {
        return Err(format!("unsupported theme: {theme_id}"));
    }
    let dir = resolve_data_dir(&app)?;
    let path = dir.join("theme.json");
    let json = serde_json::to_string_pretty(&ThemeFile { theme_id }).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}
