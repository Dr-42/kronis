use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use kronis_core::types::now_ms;
use kronis_sync::{
    random_salt_hex, salted_secret_hash_hex, sanitize_avatar_url, verify_salted_secret_hash,
    write_private_file, AccountRegistry,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{commands::AppState, theme::load_settings_file};

pub const LOCK_MODE_NONE: &str = "none";
pub const LOCK_MODE_PASSWORD: &str = "password";
pub const LOCK_MODE_PATTERN: &str = "pattern";
pub const LOCK_MODE_BIOMETRICS: &str = "biometrics";

const MIN_PASSWORD_LEN: usize = 6;
const MAX_ATTEMPTS_BEFORE_BACKOFF: u32 = 5;

#[derive(Debug, Clone, Default)]
struct AndroidBiometricChallengeSlot {
    pending_nonce: Option<(String, i64)>,
    verified_nonce: Option<String>,
}

static ANDROID_BIOMETRIC_SLOT: OnceLock<std::sync::Mutex<AndroidBiometricChallengeSlot>> =
    OnceLock::new();

fn bio_slot() -> &'static std::sync::Mutex<AndroidBiometricChallengeSlot> {
    ANDROID_BIOMETRIC_SLOT.get_or_init(|| std::sync::Mutex::new(AndroidBiometricChallengeSlot::default()))
}

#[cfg(target_os = "android")]
pub fn verify_and_record_native_biometric_nonce(nonce: &str) -> bool {
    let clean = nonce.trim();
    if clean.is_empty() {
        return false;
    }
    let Ok(mut guard) = bio_slot().lock() else {
        return false;
    };
    let now = now_ms();
    if let Some((expected, expires_at)) = guard.pending_nonce.take()
        && expected == clean
        && now <= expires_at
    {
        guard.verified_nonce = Some(expected);
        return true;
    }
    false
}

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
    #[serde(default)]
    pub failed_attempts: u32,
    #[serde(default)]
    pub locked_until_ms: i64,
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
            failed_attempts: 0,
            locked_until_ms: 0,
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
    pub retry_after_sec: u64,
    pub display_name: String,
    pub avatar_url: Option<String>,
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
    let path = device_lock_path(data_dir);
    let raw = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    write_private_file(&path, raw.as_bytes()).map_err(|e| e.to_string())
}

pub fn load_or_create_ipc_token(data_dir: &Path) -> Result<String, String> {
    let path = data_dir.join("local_ipc.token");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return Ok(trimmed.to_string());
        }
    }
    let token = format!("{}{}", random_salt_hex(), random_salt_hex());
    write_private_file(&path, token.as_bytes()).map_err(|e| e.to_string())?;
    Ok(token)
}

pub fn read_ipc_token(data_dir: &Path) -> Option<String> {
    fs::read_to_string(data_dir.join("local_ipc.token"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 32)
}

pub fn initial_unlocked_state(data_dir: &Path) -> bool {
    load_device_lock_file(data_dir).mode == LOCK_MODE_NONE
}

pub async fn require_unlocked(state: &AppState) -> Result<(), String> {
    if load_device_lock_file(&state.data_dir).mode == LOCK_MODE_NONE {
        return Ok(());
    }
    if *state.device_unlocked.lock().await {
        return Ok(());
    }
    Err("Device is locked. Unlock Kronis first.".to_string())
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
            failed_attempts: 0,
            locked_until_ms: 0,
        }),
        LOCK_MODE_PASSWORD => {
            let pw = secret.unwrap_or_default();
            if pw.chars().count() < MIN_PASSWORD_LEN {
                return Err(format!(
                    "Password must be at least {MIN_PASSWORD_LEN} characters"
                ));
            }
            let salt = random_salt_hex();
            let hash = salted_secret_hash_hex(&salt, LOCK_MODE_PASSWORD, pw);
            Ok(DeviceLockFile {
                mode: LOCK_MODE_PASSWORD.to_string(),
                salt_hex: salt,
                secret_hash_hex: hash,
                updated_at_ms: now,
                failed_attempts: 0,
                locked_until_ms: 0,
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
                failed_attempts: 0,
                locked_until_ms: 0,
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
                failed_attempts: 0,
                locked_until_ms: 0,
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

fn minimal_lock_banner_identity(data_dir: &Path) -> (String, Option<String>) {
    let settings = load_settings_file(data_dir);
    let reg = AccountRegistry::load(&data_dir.join("accounts.json")).unwrap_or_default();
    if let Some(active) = reg.active_account() {
        let name = active
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| settings.display_name.clone());
        return (name, sanitize_avatar_url(active.avatar_url.clone()));
    }
    (settings.display_name, None)
}

fn dto_from(data_dir: &Path, cfg: &DeviceLockFile, unlocked: bool) -> DeviceLockStateDto {
    let (biometrics_available, biometrics_label) = detect_biometrics_support();
    let now = now_ms();
    let retry_after_sec = if cfg.locked_until_ms > now {
        ((cfg.locked_until_ms - now) as u64).div_ceil(1_000)
    } else {
        0
    };
    let (display_name, avatar_url) = minimal_lock_banner_identity(data_dir);
    DeviceLockStateDto {
        mode: cfg.mode.clone(),
        locked: cfg.mode != LOCK_MODE_NONE && !unlocked,
        biometrics_available,
        biometrics_label,
        updated_at_ms: cfg.updated_at_ms,
        retry_after_sec,
        display_name,
        avatar_url,
    }
}

fn record_failed_attempt(data_dir: &Path, cfg: &mut DeviceLockFile) -> Result<u64, String> {
    let now = now_ms();
    cfg.failed_attempts = cfg.failed_attempts.saturating_add(1);
    if cfg.failed_attempts >= MAX_ATTEMPTS_BEFORE_BACKOFF {
        let exp = (cfg.failed_attempts - MAX_ATTEMPTS_BEFORE_BACKOFF).min(5);
        let backoff_ms = (30_000i64 * (1i64 << exp)).min(15 * 60_000);
        cfg.locked_until_ms = now + backoff_ms;
        save_device_lock_file(data_dir, cfg)?;
        return Ok((backoff_ms as u64).div_ceil(1_000));
    }
    save_device_lock_file(data_dir, cfg)?;
    Ok(0)
}

#[tauri::command]
pub async fn get_device_lock_state(
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let cfg = load_device_lock_file(&state.data_dir);
    let unlocked = *state.device_unlocked.lock().await;
    Ok(dto_from(&state.data_dir, &cfg, unlocked))
}

#[tauri::command]
pub async fn configure_device_lock(
    mode: String,
    secret: Option<String>,
    current_secret: Option<String>,
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let mut existing = load_device_lock_file(&state.data_dir);
    let is_unlocked = *state.device_unlocked.lock().await;

    if existing.mode != LOCK_MODE_NONE {
        if !is_unlocked {
            return Err("Unlock this device before changing app lock settings".to_string());
        }
        if existing.mode == LOCK_MODE_PASSWORD || existing.mode == LOCK_MODE_PATTERN {
            let now = now_ms();
            if existing.locked_until_ms > now {
                let wait = ((existing.locked_until_ms - now) as u64).div_ceil(1_000);
                return Err(format!("Too many failed attempts. Wait {wait}s."));
            }
            let supplied = current_secret.unwrap_or_default();
            if supplied.is_empty() {
                return Err("Enter your current password or pattern to change lock settings".to_string());
            }
            if !verify_lock_secret(&existing, &supplied)? {
                let retry = record_failed_attempt(&state.data_dir, &mut existing)?;
                return if retry > 0 {
                    Err(format!("Incorrect current lock secret. Locked for {retry}s."))
                } else {
                    Err("Incorrect current password or pattern".to_string())
                };
            }
        }
    }

    let (biometrics_available, _) = detect_biometrics_support();
    let next_cfg = build_device_lock_file(&mode, secret.as_deref(), biometrics_available)?;
    save_device_lock_file(&state.data_dir, &next_cfg)?;

    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&state.data_dir, &next_cfg, true))
}

#[tauri::command]
pub async fn verify_device_unlock(
    secret: Option<String>,
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    let mut cfg = load_device_lock_file(&state.data_dir);
    let now = now_ms();
    if cfg.locked_until_ms > now {
        let wait = ((cfg.locked_until_ms - now) as u64).div_ceil(1_000);
        return Err(format!("Too many failed attempts. Try again in {wait}s."));
    }

    let ok = match cfg.mode.as_str() {
        LOCK_MODE_NONE => true,
        LOCK_MODE_PASSWORD | LOCK_MODE_PATTERN => {
            verify_lock_secret(&cfg, secret.as_deref().unwrap_or_default())?
        }
        LOCK_MODE_BIOMETRICS => verify_os_biometrics_blocking().await?,
        _ => true,
    };
    if !ok {
        let retry = record_failed_attempt(&state.data_dir, &mut cfg)?;
        return if retry > 0 {
            Err(format!("Too many failed attempts. Try again in {retry}s."))
        } else {
            Err("Incorrect credentials. Try again.".to_string())
        };
    }

    if cfg.failed_attempts > 0 || cfg.locked_until_ms > 0 {
        cfg.failed_attempts = 0;
        cfg.locked_until_ms = 0;
        let _ = save_device_lock_file(&state.data_dir, &cfg);
    }
    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&state.data_dir, &cfg, true))
}

#[tauri::command]
pub async fn begin_android_biometric_challenge(
    state: State<'_, AppState>,
) -> Result<String, String> {
    if !cfg!(target_os = "android") {
        return Err("Android biometric challenge is only supported on Android".to_string());
    }
    let cfg = load_device_lock_file(&state.data_dir);
    if cfg.mode != LOCK_MODE_BIOMETRICS {
        return Err("Device lock mode is not set to biometrics".to_string());
    }
    let nonce = format!("{}{}", random_salt_hex(), random_salt_hex());
    let mut guard = bio_slot()
        .lock()
        .map_err(|_| "biometric challenge lock poisoned".to_string())?;
    guard.pending_nonce = Some((nonce.clone(), now_ms() + 120_000));
    guard.verified_nonce = None;
    Ok(nonce)
}

#[tauri::command]
pub async fn complete_android_biometric_unlock(
    nonce: String,
    state: State<'_, AppState>,
) -> Result<DeviceLockStateDto, String> {
    if !cfg!(target_os = "android") {
        return Err("Android biometric completion is only supported on Android".to_string());
    }
    let cfg = load_device_lock_file(&state.data_dir);
    if cfg.mode != LOCK_MODE_BIOMETRICS {
        return Err("Device lock mode is not set to biometrics".to_string());
    }
    let verified = {
        let mut guard = bio_slot()
            .lock()
            .map_err(|_| "biometric challenge lock poisoned".to_string())?;
        let matches = guard.verified_nonce.as_deref() == Some(nonce.trim());
        if matches {
            guard.verified_nonce = None;
            guard.pending_nonce = None;
        }
        matches
    };
    if !verified {
        return Err("Biometric verification proof missing or expired".to_string());
    }
    *state.device_unlocked.lock().await = true;
    Ok(dto_from(&state.data_dir, &cfg, true))
}

#[tauri::command]
pub async fn lock_app_now(state: State<'_, AppState>) -> Result<DeviceLockStateDto, String> {
    let cfg = load_device_lock_file(&state.data_dir);
    if cfg.mode != LOCK_MODE_NONE {
        *state.device_unlocked.lock().await = false;
    }
    let unlocked = *state.device_unlocked.lock().await;
    Ok(dto_from(&state.data_dir, &cfg, unlocked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn password_lock_pbkdf2_hash_verifies_and_rejects_wrong_input() {
        let cfg = build_device_lock_file("password", Some("hunter29"), false)
            .expect("build password lock");
        assert_eq!(cfg.mode, LOCK_MODE_PASSWORD);
        assert!(cfg.secret_hash_hex.starts_with("pbkdf2-sha256$100000$"));
        assert!(verify_lock_secret(&cfg, "hunter29").expect("verify ok"));
        assert!(!verify_lock_secret(&cfg, "wrongpw").expect("verify bad"));
        assert!(build_device_lock_file("password", Some("1234"), false).is_err());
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
    fn backoff_lockout_triggers_after_five_failures() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("kronis_backoff_test_{nanos}"));
        let mut cfg = build_device_lock_file("password", Some("secret99"), false).unwrap();
        for _ in 0..4 {
            assert_eq!(record_failed_attempt(&dir, &mut cfg).unwrap(), 0);
        }
        let wait = record_failed_attempt(&dir, &mut cfg).unwrap();
        assert!(wait >= 30);
        assert!(cfg.locked_until_ms > now_ms());
        let _ = fs::remove_dir_all(&dir);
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
