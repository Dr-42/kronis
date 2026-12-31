pub mod ai_manager;
mod auth;
mod commands;
mod context_probe;
mod health_analytics;
mod live;
mod mdns;
mod pairing;
mod security;
mod sun;
pub mod theme;

use std::{
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::Duration,
};

use ed25519_dalek::SigningKey;
use kronis_core::KronisDb;
use kronis_sync::{load_or_generate_signing_key, pubkey_fingerprint};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

use crate::{
    commands::AppState,
    live::{spawn_background_services, LiveRuntime, LiveTelemetryDto},
    theme::{
        detect_device_kind, detect_device_name, load_mesh_config_file, load_settings_file,
        resolve_data_dir,
    },
};

#[derive(Clone)]
pub struct SharedCore {
    pub db: Arc<Mutex<KronisDb>>,
    pub data_dir: PathBuf,
    pub node_id: String,
    pub signing_key: Arc<SigningKey>,
    pub owner: Arc<Mutex<String>>,
    pub space: Arc<Mutex<String>>,
    pub live: Arc<LiveRuntime>,
}

static SHARED_CORE: OnceLock<SharedCore> = OnceLock::new();
static SERVICES_SPAWNED: AtomicBool = AtomicBool::new(false);

pub fn init_shared_core(data_dir: PathBuf) -> Result<SharedCore, String> {
    if let Some(existing) = SHARED_CORE.get() {
        return Ok(existing.clone());
    }

    let mut settings = load_settings_file(&data_dir);
    let mesh_cfg = load_mesh_config_file(&data_dir);
    let signing_key = Arc::new(
        load_or_generate_signing_key(&data_dir.join("node.key"))
            .map_err(|e| e.to_string())?,
    );
    let node_id = pubkey_fingerprint(&signing_key.verifying_key());

    let db_path = data_dir.join("kronis.db");
    let db = KronisDb::open(&db_path).map_err(|e| e.to_string())?;
    if !settings.onboarding_completed
        && let Ok(Some(legacy_owner)) = db.find_latest_timeblock_owner()
    {
        if !data_dir.join("settings.json").exists() || settings.owner == "local" {
            settings.owner = legacy_owner;
        }
        settings.onboarding_completed = true;
        let _ = crate::theme::save_settings_file(&data_dir, &settings);
    }
    let active_pack = kronis_core::ontology::load_ontology_pack_from_dir(&data_dir);
    db.seed_day_one_from_pack(&settings.owner, &settings.space, &active_pack)
        .map_err(|e| e.to_string())?;
    let _ = db.merge_adjacent_same_type_blocks(&settings.space, 60_000);

    let db_arc = Arc::new(Mutex::new(db));
    let owner_arc = Arc::new(Mutex::new(settings.owner.clone()));
    let space_arc = Arc::new(Mutex::new(settings.space.clone()));
    let device_name = detect_device_name();
    let device_kind = detect_device_kind();
    let live = LiveRuntime::new(
        data_dir.clone(),
        db_arc.clone(),
        owner_arc.clone(),
        space_arc.clone(),
        signing_key.clone(),
        node_id.clone(),
        device_name,
        device_kind,
        mesh_cfg.hub_addr,
        settings.location_zone,
    );

    let core = SharedCore {
        db: db_arc,
        data_dir,
        node_id,
        signing_key,
        owner: owner_arc,
        space: space_arc,
        live,
    };
    let _ = SHARED_CORE.set(core.clone());
    Ok(SHARED_CORE.get().cloned().unwrap_or(core))
}

pub fn ensure_inprocess_services(core: &SharedCore) {
    if !SERVICES_SPAWNED.swap(true, Ordering::SeqCst) {
        let rt = core.live.clone();
        let sk = core.signing_key.clone();
        spawn_background_services(rt, sk);
    }
}

fn is_external_daemon_running() -> bool {
    if SERVICES_SPAWNED.load(Ordering::SeqCst) {
        return false;
    }
    let Ok(addr) = "127.0.0.1:11214".parse::<SocketAddr>() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok()
}

fn spawn_daemon_ui_bridge(app: tauri::AppHandle, data_dir: PathBuf) {
    tauri::async_runtime::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_millis(900))
            .build()
        else {
            return;
        };
        let mut last_hash = String::new();
        let mut last_alert_id: Option<String> = None;
        loop {
            let mut req = client.get("http://127.0.0.1:11214/telemetry");
            if let Some(tok) = security::read_ipc_token(&data_dir) {
                req = req.bearer_auth(tok);
            }
            if let Ok(resp) = req.send().await
                && let Ok(dto) = resp.json::<LiveTelemetryDto>().await {
                    let alert_id = dto.pending_alert.as_ref().map(|a| a.inference_id.clone());
                    if alert_id != last_alert_id {
                        last_alert_id = alert_id.clone();
                        let _ = app.emit("kronis-block-alert", &dto.pending_alert);
                    }
                    let summary_key = format!(
                        "{}:{}:{:?}:{:?}:{:?}",
                        dto.total_events,
                        dto.devices.len(),
                        dto.latest_motion_pattern,
                        alert_id,
                        dto.active_theme
                    );
                    if summary_key != last_hash {
                        last_hash = summary_key;
                        let _ = app.emit("kronis-updated", chrono::Utc::now().timestamp_millis());
                    }
                }
            tokio::time::sleep(Duration::from_millis(1800)).await;
        }
    });
}

#[cfg(target_os = "android")]
static ANDROID_DAEMON_RUNTIME: OnceLock<Arc<tokio::runtime::Runtime>> = OnceLock::new();

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_dr42_kronis_MainActivity_nativeNotifyBiometricUnlocked(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    nonce_jstr: jni::objects::JString,
) -> jni::sys::jboolean {
    let nonce: String = match env.get_string(&nonce_jstr) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    if security::verify_and_record_native_biometric_nonce(&nonce) {
        1
    } else {
        0
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_dr42_kronis_KronisDaemonService_nativeStartDaemon(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    data_dir_jstr: jni::objects::JString,
) -> jni::sys::jboolean {
    let dir_str: String = match env.get_string(&data_dir_jstr) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let data_dir = PathBuf::from(dir_str);
    let core = match init_shared_core(data_dir) {
        Ok(c) => c,
        Err(_) => return 0,
    };
    let rt = ANDROID_DAEMON_RUNTIME.get_or_init(|| {
        Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("android tokio runtime"),
        )
    });
    let _guard = rt.enter();
    ensure_inprocess_services(&core);
    1
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_dr42_kronis_KronisDaemonService_nativeSetPowerState(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    screen_on: jni::sys::jboolean,
    wifi_connected: jni::sys::jboolean,
    ui_foreground: jni::sys::jboolean,
) {
    let was_screen = crate::live::set_android_power_state(
        screen_on != 0,
        wifi_connected != 0,
        ui_foreground != 0,
    );
    if !was_screen
        && screen_on != 0
        && let Some(core) = SHARED_CORE.get()
    {
        core.live.wake_notify.notify_one();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = resolve_data_dir(&handle).map_err(std::io::Error::other)?;
            let initial_unlocked = security::initial_unlocked_state(&data_dir);
            let core = init_shared_core(data_dir).map_err(std::io::Error::other)?;
            core.live.set_app_handle(Some(handle.clone()));

            let daemon_managed = is_external_daemon_running();
            if daemon_managed {
                spawn_daemon_ui_bridge(handle.clone(), core.data_dir.clone());
            } else {
                let core_spawn = core.clone();
                tauri::async_runtime::spawn(async move {
                    ensure_inprocess_services(&core_spawn);
                });
            }

            app.manage(AppState {
                db: core.db,
                data_dir: core.data_dir,
                node_id: core.node_id,
                signing_key: core.signing_key,
                owner: core.owner,
                space: core.space,
                live: core.live,
                daemon_managed,
                pending_oauth: Arc::new(Mutex::new(None)),
                device_unlocked: Arc::new(Mutex::new(initial_unlocked)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_home_state,
            commands::get_live_telemetry,
            commands::run_ai_pass_now,
            commands::ping_device_activity,
            commands::switch_timeblock,
            commands::split_timeblock,
            commands::adjust_timeblock,
            commands::add_activity_type,
            commands::update_activity_type,
            commands::delete_activity_type,
            commands::list_cached_material_icons,
            commands::fetch_material_icon_from_web,
            commands::record_micro_label,
            commands::resolve_inference,
            commands::get_analysis,
            commands::get_graph_snapshot,
            commands::import_legacy_data,
            commands::get_mesh_info,
            commands::save_mesh_config,
            commands::sync_with_peer,
            commands::create_pairing_invite,
            commands::accept_pairing_invite,
            commands::get_settings,
            commands::save_settings,
            auth::get_auth_state,
            auth::start_google_oauth,
            auth::complete_google_oauth_manual,
            auth::create_offline_user,
            auth::switch_user_account,
            auth::remove_user_account,
            security::get_device_lock_state,
            security::configure_device_lock,
            security::verify_device_unlock,
            security::begin_android_biometric_challenge,
            security::complete_android_biometric_unlock,
            security::lock_app_now,
            commands::get_fitness_snapshot,
            commands::get_health_telemetry_series,
            commands::get_ai_runtime_status,
            commands::download_laya_model,
            commands::list_ontology_packs,
            commands::apply_ontology_pack,
            commands::complete_onboarding,
            commands::pin_static_zone_now,
            sun::get_sun_hours,
            theme::get_theme,
            theme::save_theme,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kronis desktop application");
}
