// Desktop binary entrypoint
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
fn has_nvidia_drm() -> bool {
    if std::path::Path::new("/proc/driver/nvidia/version").exists() {
        return true;
    }
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || name.contains('-') {
            return false;
        }
        std::fs::read_link(entry.path().join("device/driver"))
            .ok()
            .and_then(|target| target.file_name().map(|f| f == "nvidia"))
            .unwrap_or(false)
    })
}

/// WebKitGTK 2.54+ renders a blank black surface under Wayland on hybrid Intel/NVIDIA hosts;
/// route through XWayland (`GDK_BACKEND=x11`) when both displays and NVIDIA DRM are present.
#[cfg(target_os = "linux")]
fn configure_linux_webkit_backend() {
    if std::env::var_os("GDK_BACKEND").is_some() {
        return;
    }
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let has_x11 = std::env::var_os("DISPLAY").is_some();
    if has_wayland && has_x11 && has_nvidia_drm() {
        // SAFETY: Invoked at the top of main() before spawning any threads or initializing GTK.
        unsafe {
            std::env::set_var("GDK_BACKEND", "x11");
        }
    }
}

fn main() {
    #[cfg(not(target_os = "android"))]
    if let Some(dir_opt) = kronis_desktop_lib::ai_manager::parse_laya_oneshot_args() {
        let dir = dir_opt
            .or_else(|| kronis_desktop_lib::theme::resolve_linux_data_dir().ok())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        std::process::exit(kronis_desktop_lib::ai_manager::run_laya_oneshot_stdio(&dir));
    }

    #[cfg(target_os = "linux")]
    configure_linux_webkit_backend();

    kronis_desktop_lib::run()
}
