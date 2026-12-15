use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const DEFAULT_HUB_ADDR: &str = "0.0.0.0:11210";
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024; // 4 MiB
const MAX_CONCURRENT_HUB_CONNS: usize = 32;
const MIN_VALID_TS_MS: i64 = 1_577_836_800_000; // 2020-01-01
const MAX_VALID_TS_MS: i64 = 4_102_444_800_000; // 2100-01-01

#[derive(Debug, Error)]
pub enum HubError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("bad length: {0}")]
    BadLength(usize),

    #[error("invalid utf-8 payload: {0}")]
    Utf8(#[from] std::str::Utf8Error),

    #[error("unsupported schema: {0}")]
    UnsupportedSchema(u32),

    #[error("signature error: {0}")]
    Signature(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MotionSample {
    pub ts_ms: i64,
    pub ax: f64,
    pub ay: f64,
    pub az: f64,
    #[serde(default)]
    pub gx: Option<f64>,
    #[serde(default)]
    pub gy: Option<f64>,
    #[serde(default)]
    pub gz: Option<f64>,
    #[serde(default)]
    pub hr: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TelemetryEvent {
    pub ts_ms: i64,
    #[serde(alias = "type")]
    pub kind: String,
    #[serde(default)]
    pub values: Vec<f64>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub flag: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TelemetryBatch {
    pub schema: u32,
    #[serde(alias = "device")]
    pub device_id: String,
    #[serde(alias = "owner")]
    pub owner_id: String,
    #[serde(default)]
    pub sent_at_ms: Option<i64>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub pubkey: Option<String>,
    #[serde(default)]
    pub samples: Vec<MotionSample>,
    #[serde(default)]
    pub events: Vec<TelemetryEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingBlockAlert {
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
    pub created_at_ms: i64,
}

pub fn pending_alert_path(data_dir: &Path) -> PathBuf {
    data_dir.join("pending_alert.json")
}

pub fn write_pending_alert(data_dir: &Path, alert: &PendingBlockAlert) -> Result<(), HubError> {
    let path = pending_alert_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string(alert)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn clear_pending_alert(data_dir: &Path) {
    let path = pending_alert_path(data_dir);
    let _ = fs::remove_file(path);
}

pub fn read_pending_alert(data_dir: &Path) -> Option<PendingBlockAlert> {
    let path = pending_alert_path(data_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HubWatchQuickPick {
    pub name: String,
    pub label: String,
    pub color_hex: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HubArcSpan {
    pub s: f64,
    pub e: f64,
    pub c: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub past: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HubGpsHint {
    pub workout_active: bool,
    pub phone_gps_active: bool,
    pub gps_suppressed: bool,
    #[serde(default)]
    pub static_zone: Option<String>,
    #[serde(default)]
    pub phone_gps_last_ms: i64,
    #[serde(default)]
    pub active_title: Option<String>,
    #[serde(default)]
    pub active_color: Option<String>,
    #[serde(default)]
    pub active_icon: Option<String>,
    #[serde(default)]
    pub active_icon_path: Option<String>,
    #[serde(default)]
    pub active_start_ms: Option<i64>,
    #[serde(default)]
    pub daily_steps: u64,
    #[serde(default)]
    pub daily_kcal: f64,
    #[serde(default)]
    pub latest_hr_bpm: Option<f64>,
    #[serde(default)]
    pub sunrise_frac: f64,
    #[serde(default)]
    pub sunset_frac: f64,
    #[serde(default)]
    pub arc_summary: Vec<HubArcSpan>,
    #[serde(default)]
    pub active_theme: Option<String>,
    #[serde(default)]
    pub watch_menu_mode: Option<String>,
    #[serde(default)]
    pub watch_quick_picks: Vec<HubWatchQuickPick>,
    #[serde(default)]
    pub known_hub_hosts: Vec<String>,
}

pub fn hub_hint_path(data_dir: &Path) -> PathBuf {
    data_dir.join("hub_hint.json")
}

pub fn write_hub_hint(data_dir: &Path, hint: &HubGpsHint) -> Result<(), HubError> {
    let path = hub_hint_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string(hint)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn read_hub_hint(data_dir: &Path) -> Option<HubGpsHint> {
    let path = hub_hint_path(data_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

#[derive(Debug, Clone)]
pub struct HubConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub require_signature: bool,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            bind_addr: DEFAULT_HUB_ADDR.to_string(),
            data_dir: PathBuf::from("."),
            require_signature: false,
        }
    }
}

/// Sanitizes an owner or device identifier for filesystem path segments:
/// keeps `[A-Za-z0-9-_]`, replaces any other character with `_`, and maps empty to `"_"`.
pub fn sanitize_segment(input: &str) -> String {
    if input.is_empty() {
        return "_".to_string();
    }
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Canonical batch metadata string covered by Ed25519 signatures:
/// `device_id:owner_id:schema:nonce`.
pub fn canonical_batch_message(
    device_id: &str,
    owner_id: &str,
    schema: u32,
    nonce: Option<&str>,
) -> String {
    format!(
        "{}:{}:{}:{}",
        device_id,
        owner_id,
        schema,
        nonce.unwrap_or("")
    )
}

/// Signs a `TelemetryBatch` in-place with the provided Ed25519 `SigningKey`.
pub fn sign_batch(batch: &mut TelemetryBatch, signing_key: &SigningKey, nonce: impl Into<String>) {
    let nonce_str = nonce.into();
    batch.nonce = Some(nonce_str.clone());
    batch.pubkey = Some(hex::encode(signing_key.verifying_key().to_bytes()));
    let msg = canonical_batch_message(
        &batch.device_id,
        &batch.owner_id,
        batch.schema,
        Some(&nonce_str),
    );
    let sig: Signature = signing_key.sign(msg.as_bytes());
    batch.signature = Some(hex::encode(sig.to_bytes()));
}

/// Verifies the optional Ed25519 signature on a `TelemetryBatch`.
/// - When both `signature` and `pubkey` are `None`: succeeds unless `require_signature` is true.
/// - When only one is present: returns `HubError::Signature`.
/// - When both are present: verifies the hex Ed25519 signature over `device_id:owner_id:schema:nonce`.
pub fn verify_batch_signature(
    batch: &TelemetryBatch,
    require_signature: bool,
) -> Result<(), HubError> {
    match (&batch.signature, &batch.pubkey) {
        (None, None) => {
            if require_signature {
                Err(HubError::Signature(
                    "signature and pubkey are required".to_string(),
                ))
            } else {
                Ok(())
            }
        }
        (Some(_), None) | (None, Some(_)) => Err(HubError::Signature(
            "signature and pubkey must both be provided".to_string(),
        )),
        (Some(sig_hex), Some(pk_hex)) => {
            let pk_bytes = hex::decode(pk_hex)
                .map_err(|e| HubError::Signature(format!("invalid pubkey hex: {e}")))?;
            let pk_arr: [u8; 32] = pk_bytes
                .try_into()
                .map_err(|_| HubError::Signature("pubkey must be 32 bytes".to_string()))?;
            let vk = VerifyingKey::from_bytes(&pk_arr)
                .map_err(|e| HubError::Signature(format!("invalid ed25519 pubkey: {e}")))?;

            let sig_bytes = hex::decode(sig_hex)
                .map_err(|e| HubError::Signature(format!("invalid signature hex: {e}")))?;
            let sig_arr: [u8; 64] = sig_bytes
                .try_into()
                .map_err(|_| HubError::Signature("signature must be 64 bytes".to_string()))?;
            let sig = Signature::from_bytes(&sig_arr);

            let canonical = canonical_batch_message(
                &batch.device_id,
                &batch.owner_id,
                batch.schema,
                batch.nonce.as_deref(),
            );
            vk.verify(canonical.as_bytes(), &sig)
                .map_err(|e| HubError::Signature(format!("signature verification failed: {e}")))
        }
    }
}

/// Verifies batch signature and (when `require_signature` is true and `trusted_pubkeys`
/// is supplied) enforces that the signer's hex Ed25519 pubkey is in the allowlist.
pub fn verify_batch_signature_with_trust(
    batch: &TelemetryBatch,
    require_signature: bool,
    trusted_pubkeys: Option<&HashSet<String>>,
) -> Result<(), HubError> {
    verify_batch_signature(batch, require_signature)?;
    if require_signature
        && let Some(allowlist) = trusted_pubkeys
    {
        let pk = batch.pubkey.as_deref().ok_or_else(|| {
            HubError::Signature("signature and pubkey are required".to_string())
        })?;
        let trimmed = pk.trim();
        let trusted = allowlist.iter().any(|k| k.trim().eq_ignore_ascii_case(trimmed));
        if !trusted {
            return Err(HubError::Signature(
                "untrusted device pubkey (pair device first)".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn validate_batch(batch: &TelemetryBatch, require_signature: bool) -> Result<(), HubError> {
    validate_batch_with_trust(batch, require_signature, None)
}

pub fn validate_batch_with_trust(
    batch: &TelemetryBatch,
    require_signature: bool,
    trusted_pubkeys: Option<&HashSet<String>>,
) -> Result<(), HubError> {
    if batch.schema != 1 && batch.schema != 2 {
        return Err(HubError::UnsupportedSchema(batch.schema));
    }
    verify_batch_signature_with_trust(batch, require_signature, trusted_pubkeys)
}

fn batch_unix_day(batch: &TelemetryBatch) -> i64 {
    let ts_ms = match batch.schema {
        1 => batch
            .samples
            .first()
            .map(|s| s.ts_ms)
            .or(batch.sent_at_ms),
        2 => batch
            .events
            .first()
            .map(|e| e.ts_ms)
            .or(batch.sent_at_ms),
        _ => batch.sent_at_ms,
    };
    let unix_secs = match ts_ms.filter(|&ms| (MIN_VALID_TS_MS..=MAX_VALID_TS_MS).contains(&ms)) {
        Some(ms) => ms.div_euclid(1_000),
        None => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    };
    unix_secs.div_euclid(86_400)
}

pub fn batch_output_path(data_dir: &Path, batch: &TelemetryBatch) -> PathBuf {
    let owner = sanitize_segment(&batch.owner_id);
    let device = sanitize_segment(&batch.device_id);
    let day = batch_unix_day(batch);
    data_dir
        .join("telemetry")
        .join(owner)
        .join(device)
        .join(format!("{day}.jsonl"))
}

pub fn persist_batch(data_dir: &Path, batch: &TelemetryBatch) -> Result<PathBuf, HubError> {
    let path = batch_output_path(data_dir, batch);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(batch)?;
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(file, "{line}")?;
    file.flush()?;
    Ok(path)
}

async fn write_reply(stream: &mut TcpStream, msg: &str) {
    let _ = stream.write_all(msg.as_bytes()).await;
    let _ = stream.flush().await;
    let _ = stream.shutdown().await;
}

pub async fn handle_connection(
    stream: TcpStream,
    data_dir: &Path,
    require_signature: bool,
) -> Result<(), HubError> {
    handle_connection_with_trust(stream, data_dir, require_signature, None).await
}

pub async fn handle_connection_with_trust(
    mut stream: TcpStream,
    data_dir: &Path,
    require_signature: bool,
    trusted_pubkeys: Option<&HashSet<String>>,
) -> Result<(), HubError> {
    let mut len_buf = [0u8; 4];
    let read_hdr = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        stream.read_exact(&mut len_buf),
    )
    .await;
    match read_hdr {
        Err(_) => {
            write_reply(&mut stream, "error: read header timeout").await;
            return Err(HubError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "read header timeout",
            )));
        }
        Ok(Err(err)) => {
            if err.kind() == std::io::ErrorKind::UnexpectedEof {
                return Ok(());
            }
            return Err(HubError::Io(err));
        }
        Ok(Ok(_)) => {}
    }

    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        write_reply(&mut stream, "error: bad length").await;
        return Err(HubError::BadLength(len));
    }

    let mut payload = vec![0u8; len];
    match tokio::time::timeout(
        std::time::Duration::from_secs(15),
        stream.read_exact(&mut payload),
    )
    .await
    {
        Err(_) => {
            write_reply(&mut stream, "error: read payload timeout").await;
            return Err(HubError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "read payload timeout",
            )));
        }
        Ok(Err(err)) => {
            write_reply(&mut stream, &format!("error: incomplete frame: {err}")).await;
            return Err(HubError::Io(err));
        }
        Ok(Ok(_)) => {}
    }

    let json_str = match std::str::from_utf8(&payload) {
        Ok(s) => s,
        Err(err) => {
            write_reply(&mut stream, &format!("error: invalid utf-8: {err}")).await;
            return Err(HubError::Utf8(err));
        }
    };

    let batch: TelemetryBatch = match serde_json::from_str(json_str) {
        Ok(b) => b,
        Err(err) => {
            write_reply(&mut stream, &format!("error: invalid json: {err}")).await;
            return Err(HubError::Json(err));
        }
    };

    if let Err(err) = validate_batch_with_trust(&batch, require_signature, trusted_pubkeys) {
        write_reply(&mut stream, &format!("error: {err}")).await;
        return Err(err);
    }

    if let Err(err) = persist_batch(data_dir, &batch) {
        write_reply(&mut stream, &format!("error: persistence failed: {err}")).await;
        return Err(err);
    }

    let alert_opt = read_pending_alert(data_dir);
    let hint_opt = read_hub_hint(data_dir);
    if alert_opt.is_some() || hint_opt.is_some() {
        let mut obj = match alert_opt.and_then(|a| serde_json::to_value(a).ok()) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        if let Some(hint) = hint_opt {
            obj.insert("workout_active".to_string(), Value::Bool(hint.workout_active));
            obj.insert("phone_gps_active".to_string(), Value::Bool(hint.phone_gps_active));
            obj.insert("gps_suppressed".to_string(), Value::Bool(hint.gps_suppressed));
            if let Some(zone) = hint.static_zone {
                obj.insert("static_zone".to_string(), Value::String(zone));
            }
            obj.insert(
                "phone_gps_last_ms".to_string(),
                Value::Number(serde_json::Number::from(hint.phone_gps_last_ms)),
            );
            if let Some(title) = hint.active_title {
                obj.insert("active_title".to_string(), Value::String(title));
            }
            if let Some(color) = hint.active_color {
                obj.insert("active_color".to_string(), Value::String(color));
            }
            if let Some(icon) = hint.active_icon {
                obj.insert("active_icon".to_string(), Value::String(icon));
            }
            if let Some(icon_path) = hint.active_icon_path {
                obj.insert("active_icon_path".to_string(), Value::String(icon_path));
            }
            if let Some(start_ms) = hint.active_start_ms {
                obj.insert(
                    "active_start_ms".to_string(),
                    Value::Number(serde_json::Number::from(start_ms)),
                );
            }
            obj.insert(
                "daily_steps".to_string(),
                Value::Number(serde_json::Number::from(hint.daily_steps)),
            );
            if let Some(kcal_num) = serde_json::Number::from_f64(hint.daily_kcal) {
                obj.insert("daily_kcal".to_string(), Value::Number(kcal_num));
            }
            if let Some(hr) = hint.latest_hr_bpm
                && hr > 0.0
                && let Some(hr_num) = serde_json::Number::from_f64(hr)
            {
                obj.insert("latest_hr_bpm".to_string(), Value::Number(hr_num));
            }
            if let Some(sr) = serde_json::Number::from_f64(hint.sunrise_frac) {
                obj.insert("sunrise_frac".to_string(), Value::Number(sr));
            }
            if let Some(ss) = serde_json::Number::from_f64(hint.sunset_frac) {
                obj.insert("sunset_frac".to_string(), Value::Number(ss));
            }
            if !hint.arc_summary.is_empty()
                && let Ok(arr) = serde_json::to_value(hint.arc_summary)
            {
                obj.insert("arc_summary".to_string(), arr);
            }
            if let Some(theme) = hint.active_theme {
                obj.insert("active_theme".to_string(), Value::String(theme));
            }
            if let Some(mode) = hint.watch_menu_mode {
                obj.insert("watch_menu_mode".to_string(), Value::String(mode));
            }
            if !hint.watch_quick_picks.is_empty()
                && let Ok(arr) = serde_json::to_value(hint.watch_quick_picks)
            {
                obj.insert("watch_quick_picks".to_string(), arr);
            }
            if !hint.known_hub_hosts.is_empty()
                && let Ok(arr) = serde_json::to_value(hint.known_hub_hosts)
            {
                obj.insert("known_hub_hosts".to_string(), arr);
            }
        }
        if let Ok(reply_json) = serde_json::to_string(&Value::Object(obj)) {
            write_reply(&mut stream, &format!("ok {reply_json}")).await;
            return Ok(());
        }
    }

    write_reply(&mut stream, "ok").await;
    Ok(())
}

pub async fn serve_listener(
    listener: TcpListener,
    data_dir: PathBuf,
    require_signature: bool,
) -> Result<(), HubError> {
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_HUB_CONNS));
    loop {
        let (stream, _addr) = listener.accept().await?;
        let Ok(permit) = sem.clone().acquire_owned().await else {
            break;
        };
        let dir = data_dir.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(20),
                handle_connection(stream, &dir, require_signature),
            )
            .await;
        });
    }
    Ok(())
}

pub async fn run_hub(config: HubConfig) -> Result<(), HubError> {
    let listener = TcpListener::bind(&config.bind_addr).await?;
    serve_listener(listener, config.data_dir, config.require_signature).await
}

pub async fn send_raw_frame_tcp(addr: SocketAddr, payload: &[u8]) -> Result<String, HubError> {
    let mut stream = TcpStream::connect(addr).await?;
    let len_u32 = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    stream.write_all(&len_u32.to_be_bytes()).await?;
    stream.write_all(payload).await?;
    stream.flush().await?;

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await?;
    Ok(String::from_utf8_lossy(&resp).into_owned())
}

pub async fn send_batch_tcp(
    addr: SocketAddr,
    batch: &TelemetryBatch,
) -> Result<String, HubError> {
    let json = serde_json::to_vec(batch)?;
    send_raw_frame_tcp(addr, &json).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("kronis_hub_{tag}_{nanos}"))
    }

    #[test]
    fn sanitizes_owner_and_device_segments() {
        assert_eq!(sanitize_segment(""), "_");
        assert_eq!(sanitize_segment("dr-42_watch"), "dr-42_watch");
        assert_eq!(sanitize_segment("../etc/passwd"), "___etc_passwd");
        assert_eq!(sanitize_segment("user@host.local"), "user_host_local");
    }

    #[test]
    fn signature_verification_succeeds_and_rejects_tampering() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let mut batch = TelemetryBatch {
            schema: 2,
            device_id: "watch-2r".to_string(),
            owner_id: "dr42".to_string(),
            sent_at_ms: Some(1_700_000_000_000),
            nonce: None,
            signature: None,
            pubkey: None,
            samples: vec![],
            events: vec![TelemetryEvent {
                ts_ms: 1_700_000_000_000,
                kind: "accel".to_string(),
                values: vec![0.1, 0.2, 9.8],
                value: None,
                state: None,
                flag: None,
                extra: Map::new(),
            }],
        };

        assert!(verify_batch_signature(&batch, false).is_ok());
        assert!(verify_batch_signature(&batch, true).is_err());

        sign_batch(&mut batch, &sk, "nonce-123");
        assert!(verify_batch_signature(&batch, true).is_ok());

        // Tampering with owner_id invalidates the canonical metadata signature.
        batch.owner_id = "attacker".to_string();
        assert!(verify_batch_signature(&batch, true).is_err());
    }

    #[tokio::test]
    async fn tcp_roundtrip_schema1_schema2_bad_length_and_signed() {
        let dir = temp_dir("roundtrip");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let server_dir = dir.clone();
        let handle = tokio::spawn(async move {
            let _ = serve_listener(listener, server_dir, false).await;
        });

        // 1. Schema 1 batch
        let day_ms = 1_700_006_400_000i64; // 1_700_006_400 / 86_400 = 19676
        let batch1 = TelemetryBatch {
            schema: 1,
            device_id: "watch/01".to_string(),
            owner_id: "dr.42".to_string(),
            sent_at_ms: Some(day_ms),
            nonce: None,
            signature: None,
            pubkey: None,
            samples: vec![MotionSample {
                ts_ms: day_ms,
                ax: 0.0,
                ay: 0.0,
                az: 9.81,
                gx: Some(0.01),
                gy: Some(0.0),
                gz: Some(0.0),
                hr: Some(68.0),
                extra: Map::new(),
            }],
            events: vec![],
        };
        let reply1 = send_batch_tcp(addr, &batch1).await.expect("send schema1");
        assert_eq!(reply1, "ok");

        // 2. Schema 2 batch with signature
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let mut batch2 = TelemetryBatch {
            schema: 2,
            device_id: "OPWWE234".to_string(),
            owner_id: "dr42".to_string(),
            sent_at_ms: Some(day_ms),
            nonce: None,
            signature: None,
            pubkey: None,
            samples: vec![],
            events: vec![TelemetryEvent {
                ts_ms: day_ms,
                kind: "heart_rate".to_string(),
                values: vec![74.0],
                value: None,
                state: None,
                flag: None,
                extra: Map::new(),
            }],
        };
        sign_batch(&mut batch2, &sk, "n-1");
        let reply2 = send_batch_tcp(addr, &batch2).await.expect("send schema2");
        assert_eq!(reply2, "ok");

        // 3. Invalid signature rejected
        let mut bad_sig = batch2.clone();
        bad_sig.device_id = "tampered".to_string();
        let reply_bad_sig = send_batch_tcp(addr, &bad_sig)
            .await
            .expect("send bad sig");
        assert!(reply_bad_sig.starts_with("error:"), "got {reply_bad_sig}");

        // 4. Bad length (0 and > MAX_FRAME_BYTES)
        let reply_zero = send_raw_frame_tcp(addr, &[]).await.expect("send 0 len");
        assert_eq!(reply_zero, "error: bad length");

        let mut stream = TcpStream::connect(addr).await.expect("connect");
        let over_len = (MAX_FRAME_BYTES as u32) + 1;
        stream
            .write_all(&over_len.to_be_bytes())
            .await
            .expect("write header");
        stream.flush().await.expect("flush");
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).await.expect("read resp");
        assert_eq!(String::from_utf8_lossy(&resp), "error: bad length");

        // Verify persisted JSONL files
        let p1 = dir.join("telemetry/dr_42/watch_01/19676.jsonl");
        let p2 = dir.join("telemetry/dr42/OPWWE234/19676.jsonl");
        assert!(p1.exists(), "missing {}", p1.display());
        assert!(p2.exists(), "missing {}", p2.display());
        let content2 = fs::read_to_string(&p2).expect("read p2");
        assert_eq!(content2.lines().count(), 1);

        handle.abort();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trust_allowlist_enforces_paired_pubkeys() {
        let trusted_sk = SigningKey::from_bytes(&[11u8; 32]);
        let rogue_sk = SigningKey::from_bytes(&[22u8; 32]);
        let trusted_pk = hex::encode(trusted_sk.verifying_key().to_bytes());
        let mut allowlist = HashSet::new();
        allowlist.insert(trusted_pk.to_uppercase());

        let mut batch = TelemetryBatch {
            schema: 2,
            device_id: "watch-1".to_string(),
            owner_id: "local".to_string(),
            sent_at_ms: Some(1_700_006_400_000),
            nonce: None,
            signature: None,
            pubkey: None,
            samples: vec![],
            events: vec![],
        };
        assert!(validate_batch_with_trust(&batch, true, Some(&allowlist)).is_err());

        sign_batch(&mut batch, &trusted_sk, "n-trusted");
        assert!(validate_batch_with_trust(&batch, true, Some(&allowlist)).is_ok());

        sign_batch(&mut batch, &rogue_sk, "n-rogue");
        let err = validate_batch_with_trust(&batch, true, Some(&allowlist)).unwrap_err();
        assert!(err.to_string().contains("untrusted"));
    }
}
