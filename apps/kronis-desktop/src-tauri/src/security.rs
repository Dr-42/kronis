use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use kronis_core::types::now_ms;
use kronis_sync::{random_salt_hex, salted_secret_hash_hex, verify_salted_secret_hash};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;

pub const LOCK_MODE_NONE: &str = "none";
pub const LOCK_MODE_PASSWORD: &str = "password";
pub const LOCK_MODE_PATTERN: &str = "pattern";
pub const LOCK_MODE_BIOMETRICS: &str = "biometrics";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceLockFile {
    #[serde(default = "default_none_mode")]
    pub mode: String,
    #[serde(default)]
    pub salt_hex: String,
    #[serde(default)]
    pub secret_hash_hex: String,
    #[serde(default)]
    pub updated_at_ms: i64,
}

fn default_none_mode() -> String {
    LOCK_MODE_NONE.to_string()
}

impl Default for DeviceLockFile {
    fn default() -> Self {
        Self {
            mode: default_none_mode(),
            salt_hex: String::new(),
            secret_hash_hex: String::new(),
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceLockStateDto {
    pub mode: String,
    pub locked: bool,
    pub biometrics_available: bool,
    pub biometrics_label: String,
    pub updated_at_ms: i64,
}

pub fn device_lock_path(data_dir: &Path) -> PathBuf {
    data_dir.join("device_lock.json")
}

pub fn load_device_lock_file(data_dir: &Path) -> DeviceLockFile {
    let path = device_lock_path(data_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return DeviceLockFile::default();
    };
    let mut parsed: DeviceLockFile = serde_json::from_str(&raw).unwrap_or_default();
    parsed.mode = normalize_lock_mode(&parsed.mode).to_string();
    if (parsed.mode == LOCK_MODE_PASSWORD || parsed.mode == LOCK_MODE_PATTERN)
        && (parsed.salt_hex.is_empty() || parsed.secret_hash_hex.is_empty())
    {
        parsed.mode = LOCK_MODE_NONE.to_string();
    }
    parsed
}

pub fn save_device_lock_file(data_dir: &Path, cfg: &DeviceLockFile) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let path = device_lock_path(data_dir);
    let raw = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| e.to_string())
}

pub fn initial_unlocked_state(data_dir: &Path) -> bool {
    load_device_lock_file(data_dir).mode == LOCK_MODE_NONE
}

pub fn normalize_lock_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "password" => LOCK_MODE_PASSWORD,
        "pattern" => LOCK_MODE_PATTERN,
        "biometrics" => LOCK_MODE_BIOMETRICS,
        _ => LOCK_MODE_NONE,
    }
}

/// Validates a 3x3 dot pattern (nodes 0..=8) with at least 4 unique dots.
/// Accepts `"0-1-2-5"`, `"0,1,2,5"`, or `"0125"`.
pub fn normalize_pattern_secret(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Pattern cannot be empty".to_string());
    }

    let tokens: Vec<String> = if trimmed.contains('-') || trimmed.contains(',') || trimmed.contains(' ') {
        trimmed
            .split(['-', ',', ' '])
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect()
    } else {
        trimmed.chars().map(|c| c.to_string()).collect()
    };

    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(tokens.len());
    for tok in tokens {
        let digit: u8 = tok
            .parse::<u8>()
            .map_err(|_| format!("Invalid pattern node: {tok}"))?;
        if digit > 8 {
            return Err(format!("Pattern node out of range (0-8): {digit}"));
        }
        if !seen.insert(digit) {
            return Err("Pattern nodes cannot repeat".to_string());
        }
        normalized.push(digit.to_string());
    }

    if normalized.len() < 4 {
        return Err("Connect at least 4 dots for pattern lock".to_string());
    }
    Ok(normalized.join("-"))
}

pub fn verify_lock_secret(cfg: &DeviceLockFile, raw_secret: &str) -> Result<bool, String> {
    match cfg.mode.as_str() {
        LOCK_MODE_NONE => Ok(true),
        LOCK_MODE_PASSWORD => Ok(verify_salted_secret_hash(
            &cfg.salt_hex,
            LOCK_MODE_PASSWORD,
            raw_secret,
            &cfg.secret_hash_hex,
        )),
        LOCK_MODE_PATTERN => {
            let Ok(canonical) = normalize_pattern_secret(raw_secret) else {
                return Ok(false);
            };
            Ok(verify_salted_secret_hash(
                &cfg.salt_hex,
                LOCK_MODE_PATTERN,
                &canonical,
                &cfg.secret_hash_hex,
            ))
        }
        LOCK_MODE_BIOMETRICS => Ok(false),
        _ => Ok(true),
    }
}

pub fn build_device_lock_file(
    mode: &str,
    secret: Option<&str>,
    biometrics_available: bool,
) -> Result<DeviceLockFile, String> {
    let normalized = normalize_lock_mode(mode);
    let now = now_ms();
    match normalized {
        LOCK_MODE_NONE => Ok(DeviceLockFile {
            mode: LOCK_MODE_NONE.to_string(),
            salt_hex: String::new(),
            secret_hash_hex: String::new(),
            updated_at_ms: now,
        }),
        LOCK_MODE_PASSWORD => {
            let pw = secret.unwrap_or_default();
            if pw.chars().count() < 4 {
                return Err("Password must be at least 4 characters".to_string());
            }
            let salt = random_salt_hex();
            let hash = salted_secret_hash_hex(&salt, LOCK_MODE_PASSWORD, pw);
            Ok(DeviceLockFile {
                mode: LOCK_MODE_PASSWORD.to_string(),
                salt_hex: salt,
                secret_hash_hex: hash,
                updated_at_ms: now,
            })
        }
        LOCK_MODE_PATTERN => {
            let canonical = normalize_pattern_secret(secret.unwrap_or_default())?;
            let salt = random_salt_hex();
            let hash = salted_secret_hash_hex(&salt, LOCK_MODE_PATTERN, &canonical);
            Ok(DeviceLockFile {
                mode: LOCK_MODE_PATTERN.to_string(),
                salt_hex: salt,
                secret_hash_hex: hash,
                updated_at_ms: now,
            })
        }
        LOCK_MODE_BIOMETRICS => {
            if !biometrics_available {
                return Err("Biometric authentication is not available on this device".to_string());
            }
            Ok(DeviceLockFile {
                mode: LOCK_MODE_BIOMETRICS.to_string(),
                salt_hex: String::new(),
                secret_hash_hex: String::new(),
                updated_at_ms: now,
            })
        }
        _ => unreachable!(),
    }
}

pub fn detect_biometrics_support() -> (bool, String) {
    #[cfg(target_os = "android")]
    {
        return (
            true,
            "Android BiometricPrompt (Fingerprint / Face / Device Credential)".to_string(),
        );
    }

    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        let user = std::env::var("USER").unwrap_or_else(|_| "root".to_string());
        if let Ok(out) = std::process::Command::new("fprintd-list")
            .arg(&user)
            .output()
            && out.status.success()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if stdout.contains("Fingerprints for user") && stdout.contains(" - ") {
                return (true, "Linux Fingerprint (fprintd)".to_string());
            }
        }
        return (
            false,
            "No enrolled fingerprint reader found on this Linux host (use Password or Pattern)"
                .to_string(),
        );
    }

    #[allow(unreachable_code)]
    (
        false,
        "Native biometrics unsupported on this host (use Password or Pattern)".to_string(),
    )
}

async fn verify_os_biometrics_blocking() -> Result<bool, String> {
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    {
        return tokio::task::spawn_blocking(|| {
            let status = std::process::Command::new("fprintd-verify")
                .status()
                .map_err(|e| format!("failed to start fprintd-verify: {e}"))?;
            Ok(status.success())
        })
        .await
        .map_err(|e| format!("biometric task join failed: {e}"))?;
    }

    #[allow(unreachable_code)]
    Err("Use native Android BiometricPrompt on this device".to_string())
}

fn dto_from(cfg: &DeviceLockFile, unlocked: bool) -> DeviceLockStateDto {
    let (biometrics_available, biometrics_label) = detect_biometrics_support();
    DeviceLockStateDto {
        mode: cfg.mode.clone(),
        locked: cfg.mode != LOCK_MODE_NONE && !unlocked,
        biometrics_available,
        biometrics_label,
        updated_at_ms: cfg.updated_at_ms,
    }
}

#[tauri::command]
pub async fn get_device_lock_state(
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let cfg = load_device_lock_file(&state.data_dir);
    let unlocked = *state.device_unlocked.lock().await;
    Ok(dto_from(&cfg, unlocked))
}

#[tauri::command]
pub async fn configure_device_lock(
    mode: String,
    secret: Option<String>,
    current_secret: Option<String>,
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let existing = load_device_lock_file(&state.data_dir);
    let is_unlocked = *state.device_unlocked.lock().await;

    // If lock is active and session is still locked, require verification first.
    if existing.mode != LOCK_MODE_NONE && !is_unlocked {
        let supplied = current_secret.unwrap_or_default();
        if !verify_lock_secret(&existing, &supplied)? {
            return Err("Unlock this device before changing app lock settings".to_string());
        }
    }

    let (biometrics_available, _) = detect_biometrics_support();
    let next_cfg = build_device_lock_file(&mode, secret.as_deref(), biometrics_available)?;
    save_device_lock_file(&state.data_dir, &next_cfg)?;

    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&next_cfg, true))
}

#[tauri::command]
pub async fn verify_device_unlock(
    secret: Option<String>,
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let cfg = load_device_lock_file(&state.data_dir);
    let ok = match cfg.mode.as_str() {
        LOCK_MODE_NONE => true,
        LOCK_MODE_PASSWORD | LOCK_MODE_PATTERN => {
            verify_lock_secret(&cfg, secret.as_deref().unwrap_or_default())?
        }
        LOCK_MODE_BIOMETRICS => verify_os_biometrics_blocking().await?,
        _ => true,
    };
    if !ok {
        return Err("Incorrect credentials. Try again.".to_string());
    }
    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&cfg, true))
}

#[tauri::command]
pub async fn complete_android_biometric_unlock(
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    if !cfg!(target_os = "android") {
        return Err("Android biometric completion is only supported on Android".to_string());
    }
    let cfg = load_device_lock_file(&state.data_dir);
    if cfg.mode != LOCK_MODE_BIOMETRICS {
        return Err("Device lock mode is not set to biometrics".to_string());
    }
    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&cfg, true))
}

#[tauri::command]
pub async fn lock_app_now(state: State<'_, AppState>) -> Result<DeviceLockStateDto, String> {
    let cfg = load_device_lock_file(&state.data_dir);
    if cfg.mode != LOCK_MODE_NONE {
        *state.device_unlocked.lock().await = false;
    }
    let unlocked = *state.device_unlocked.lock().await;
    Ok(dto_from(&cfg, unlocked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn password_lock_salted_hash_verifies_and_rejects_wrong_input() {
        let cfg = build_device_lock_file("password", Some("hunter2"), false)
            .expect("build password lock");
        assert_eq!(cfg.mode, LOCK_MODE_PASSWORD);
        assert!(!cfg.salt_hex.is_empty());
        assert!(!cfg.secret_hash_hex.is_empty());
        assert!(verify_lock_secret(&cfg, "hunter2").expect("verify ok"));
        assert!(!verify_lock_secret(&cfg, "wrongpw").expect("verify bad"));
    }

    #[test]
    fn pattern_lock_normalizes_and_enforces_rules() {
        assert_eq!(
            normalize_pattern_secret("0, 1, 2, 5").expect("comma list"),
            "0-1-2-5"
        );
        assert_eq!(
            normalize_pattern_secret("01258").expect("compact digits"),
            "0-1-2-5-8"
        );
        assert!(normalize_pattern_secret("0-1-2").is_err(), "too short");
        assert!(normalize_pattern_secret("0-1-0-2").is_err(), "duplicate dot");
        assert!(normalize_pattern_secret("0-1-9-2").is_err(), "out of range");

        let cfg =
            build_device_lock_file("pattern", Some("0-1-4-7-8"), false).expect("build pattern");
        assert!(verify_lock_secret(&cfg, "0-1-4-7-8").expect("pattern ok"));
        assert!(verify_lock_secret(&cfg, "01478").expect("compact pattern ok"));
        assert!(!verify_lock_secret(&cfg, "0-1-4-7-6").expect("wrong pattern"));
    }

    #[test]
    fn none_mode_clears_credentials_and_persists_per_device() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("kronis_sec_test_{nanos}"));
        let locked = build_device_lock_file("password", Some("secret99"), false).unwrap();
        save_device_lock_file(&dir, &locked).unwrap();
        assert!(!initial_unlocked_state(&dir));

        let cleared = build_device_lock_file("none", None, false).unwrap();
        save_device_lock_file(&dir, &cleared).unwrap();
        assert!(initial_unlocked_state(&dir));

        let _ = fs::remove_dir_all(&dir);
    }
}
