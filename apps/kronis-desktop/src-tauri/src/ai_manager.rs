use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "android"))]
use std::time::{Duration, Instant};

use kronis_ai::resolve_laya_model_dir;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
#[cfg(not(target_os = "android"))]
use tauri::Emitter;

use crate::theme::load_settings_file;

pub const LAYA_MODEL_REPO_URL: &str = "https://huggingface.co/receptron/laya-onnx";
const LAYA_ESTIMATED_BYTES: u64 = 1_610_000_000;

static DOWNLOAD_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[cfg(not(target_os = "android"))]
struct DownloadGuard;

#[cfg(not(target_os = "android"))]
impl Drop for DownloadGuard {
    fn drop(&mut self) {
        DOWNLOAD_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "android"))]
static ONESHOT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(not(target_os = "android"))]
pub fn parse_laya_oneshot_args() -> Option<Option<PathBuf>> {
    let mut args = std::env::args().skip(1);
    let mut is_oneshot = false;
    let mut data_dir: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        if arg == "--laya-oneshot" {
            is_oneshot = true;
        } else if arg == "--data-dir" {
            if let Some(val) = args.next() {
                data_dir = Some(PathBuf::from(val));
            }
        }
    }
    if is_oneshot {
        Some(data_dir)
    } else {
        None
    }
}

#[cfg(not(target_os = "android"))]
pub fn run_laya_oneshot_stdio(data_dir: &Path) -> i32 {
    use std::io::Read;
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return 1;
    }
    let Ok(req) =
        serde_json::from_str::<kronis_ai::system_one::SystemOneDecisionRequest>(&raw)
    else {
        return 1;
    };
    let Some(engine) = kronis_ai::NativeLayaEngine::try_load_default(Some(data_dir)) else {
        return 2;
    };
    let Ok(resp) = engine.decide(&req) else {
        return 1;
    };
    if serde_json::to_writer(std::io::stdout(), &resp).is_err() {
        return 1;
    }
    0
}

#[cfg(not(target_os = "android"))]
pub async fn evaluate_laya_oneshot(
    data_dir: &Path,
    req: &kronis_ai::system_one::SystemOneDecisionRequest,
) -> Option<kronis_ai::system_one::SystemOneDecisionResponse> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    if resolve_laya_model_dir(Some(data_dir)).is_none()
        || kronis_ai::laya_native::resolve_onnxruntime_dylib_path(Some(data_dir)).is_none()
    {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let payload = serde_json::to_vec(req).ok()?;
    let _guard = ONESHOT_LOCK.lock().await;

    let mut child = tokio::process::Command::new(exe)
        .arg("--laya-oneshot")
        .arg("--data-dir")
        .arg(data_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&payload).await;
        let _ = stdin.shutdown().await;
    }

    let out = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRuntimeStatusDto {
    pub platform: String,
    pub native_laya_supported: bool,
    pub model_ready: bool,
    pub ort_dylib_ready: bool,
    pub engine_ready: bool,
    pub active_backend: String,
    pub model_dir: Option<String>,
    pub ort_dylib_path: Option<String>,
    pub target_model_dir: String,
    pub model_repo_url: String,
    pub estimated_download_bytes: u64,
    pub download_in_progress: bool,
    pub system_one_enabled: bool,
    pub system_one_url: String,
}

#[cfg_attr(target_os = "android", allow(dead_code))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayaDownloadProgressDto {
    pub file: String,
    pub file_index: usize,
    pub total_files: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub progress_pct: f64,
    pub done: bool,
    pub error: Option<String>,
}

fn ort_dylib_path_opt(data_dir: &Path) -> Option<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        kronis_ai::laya_native::resolve_onnxruntime_dylib_path(Some(data_dir))
    }
    #[cfg(target_os = "android")]
    {
        let _ = data_dir;
        None
    }
}

pub fn build_ai_runtime_status(data_dir: &Path) -> AiRuntimeStatusDto {
    let settings = load_settings_file(data_dir);
    let native_laya_supported = !cfg!(target_os = "android");
    let model_dir = resolve_laya_model_dir(Some(data_dir));
    let ort_dylib = ort_dylib_path_opt(data_dir);
    let model_ready = model_dir.is_some();
    let ort_dylib_ready = ort_dylib.is_some();
    let engine_ready = native_laya_supported && model_ready && ort_dylib_ready;
    let system_one_enabled = settings.ai_backend != "pattern_fusion";
    let sys1_url = settings.system_one_url.clone().unwrap_or_default();
    let active_backend = if !system_one_enabled {
        "pattern_fusion (offline)".to_string()
    } else if engine_ready {
        "laya-onnx (native)".to_string()
    } else if !sys1_url.trim().is_empty() && sys1_url.trim() != "disabled" {
        "system-one (http)".to_string()
    } else {
        "cluster+rules (offline)".to_string()
    };

    AiRuntimeStatusDto {
        platform: std::env::consts::OS.to_string(),
        native_laya_supported,
        model_ready,
        ort_dylib_ready,
        engine_ready,
        active_backend,
        model_dir: model_dir.map(|p| p.display().to_string()),
        ort_dylib_path: ort_dylib.map(|p| p.display().to_string()),
        target_model_dir: data_dir.join("models/laya-onnx").display().to_string(),
        model_repo_url: LAYA_MODEL_REPO_URL.to_string(),
        estimated_download_bytes: LAYA_ESTIMATED_BYTES,
        download_in_progress: DOWNLOAD_IN_PROGRESS.load(Ordering::SeqCst),
        system_one_enabled,
        system_one_url: sys1_url,
    }
}

#[cfg(target_os = "android")]
pub async fn download_laya_model_files(
    data_dir: &Path,
    _app: &AppHandle,
) -> Result<AiRuntimeStatusDto, String> {
    let _ = data_dir;
    Err("Native Laya ONNX download runs on desktop nodes; mobile uses offline Cluster + Rules or delegates inference to a paired desktop node.".to_string())
}

#[cfg(not(target_os = "android"))]
pub async fn download_laya_model_files(
    data_dir: &Path,
    app: &AppHandle,
) -> Result<AiRuntimeStatusDto, String> {
    use tokio::io::AsyncWriteExt;

    if DOWNLOAD_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("Laya ONNX model download is already running.".to_string());
    }
    let _guard = DownloadGuard;

    let files: [(&str, &str); 5] = [
        (
            "laya_config.json",
            "https://huggingface.co/receptron/laya-onnx/resolve/main/laya_config.json",
        ),
        (
            "laya.onnx",
            "https://huggingface.co/receptron/laya-onnx/resolve/main/laya.onnx",
        ),
        (
            "tokenizer/tokenizer_config.json",
            "https://huggingface.co/receptron/laya-onnx/resolve/main/tokenizer/tokenizer_config.json",
        ),
        (
            "tokenizer/tokenizer.json",
            "https://huggingface.co/receptron/laya-onnx/resolve/main/tokenizer/tokenizer.json",
        ),
        (
            "laya.onnx.data",
            "https://huggingface.co/receptron/laya-onnx/resolve/main/laya.onnx.data",
        ),
    ];

    let models_root = data_dir.join("models");
    let staging_dir = models_root.join(".laya-onnx.staging");
    let final_dir = models_root.join("laya-onnx");
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    std::fs::create_dir_all(staging_dir.join("tokenizer"))
        .map_err(|e| format!("failed creating model staging directory: {e}"))?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent("Kronis/0.1.0")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut total_expected = 0u64;
    for (_, url) in &files {
        if let Ok(resp) = client.head(*url).send().await
            && let Some(len) = resp.content_length()
        {
            total_expected = total_expected.saturating_add(len);
        }
    }
    if total_expected < 1_000_000_000 {
        total_expected = LAYA_ESTIMATED_BYTES;
    }

    let mut downloaded_total = 0u64;
    let total_files = files.len();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    for (idx, (rel_path, url)) in files.iter().enumerate() {
        let dest_path = staging_dir.join(rel_path);
        if let Some(parent) = dest_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }

        let mut resp = client
            .get(*url)
            .send()
            .await
            .map_err(|e| format!("failed downloading {rel_path}: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_msg = format!("HTTP {status} while downloading {rel_path}");
            let _ = app.emit(
                "kronis-laya-download",
                LayaDownloadProgressDto {
                    file: (*rel_path).to_string(),
                    file_index: idx + 1,
                    total_files,
                    downloaded_bytes: downloaded_total,
                    total_bytes: total_expected,
                    progress_pct: 0.0,
                    done: false,
                    error: Some(err_msg.clone()),
                },
            );
            return Err(err_msg);
        }

        let mut file = tokio::fs::File::create(&dest_path)
            .await
            .map_err(|e| format!("failed creating {}: {e}", dest_path.display()))?;

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("stream error on {rel_path}: {e}"))?
        {
            file.write_all(&chunk)
                .await
                .map_err(|e| format!("write error on {rel_path}: {e}"))?;
            downloaded_total = downloaded_total.saturating_add(chunk.len() as u64);
            if downloaded_total > total_expected {
                total_expected = downloaded_total;
            }
            if last_emit.elapsed() >= Duration::from_millis(160) {
                last_emit = Instant::now();
                let pct = ((downloaded_total as f64 / total_expected.max(1) as f64) * 100.0)
                    .clamp(0.0, 99.9);
                let _ = app.emit(
                    "kronis-laya-download",
                    LayaDownloadProgressDto {
                        file: (*rel_path).to_string(),
                        file_index: idx + 1,
                        total_files,
                        downloaded_bytes: downloaded_total,
                        total_bytes: total_expected,
                        progress_pct: pct,
                        done: false,
                        error: None,
                    },
                );
            }
        }
        file.flush()
            .await
            .map_err(|e| format!("flush error on {rel_path}: {e}"))?;
    }

    if final_dir.exists() {
        let backup_dir = models_root.join(".laya-onnx.old");
        if backup_dir.exists() {
            let _ = tokio::fs::remove_dir_all(&backup_dir).await;
        }
        tokio::fs::rename(&final_dir, &backup_dir)
            .await
            .map_err(|e| format!("failed rotating previous model dir: {e}"))?;
        if let Err(err) = tokio::fs::rename(&staging_dir, &final_dir).await {
            let _ = tokio::fs::rename(&backup_dir, &final_dir).await;
            return Err(format!("failed installing model dir: {err}"));
        }
        let _ = tokio::fs::remove_dir_all(&backup_dir).await;
    } else {
        tokio::fs::rename(&staging_dir, &final_dir)
            .await
            .map_err(|e| format!("failed installing model dir: {e}"))?;
    }

    let _ = app.emit(
        "kronis-laya-download",
        LayaDownloadProgressDto {
            file: "complete".to_string(),
            file_index: total_files,
            total_files,
            downloaded_bytes: downloaded_total,
            total_bytes: downloaded_total.max(1),
            progress_pct: 100.0,
            done: true,
            error: None,
        },
    );

    Ok(build_ai_runtime_status(data_dir))
}
