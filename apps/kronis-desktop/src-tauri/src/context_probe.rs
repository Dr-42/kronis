use std::path::Path;

use chrono::{Local, Timelike};

use crate::theme::load_settings_file;

#[derive(Debug, Clone)]
pub struct DetectedContext {
    pub location_zone: String,
    pub active_app: Option<String>,
    pub screen_locked: bool,
    pub is_night: bool,
}

pub async fn detect_device_context(data_dir: &Path, android_screen_on: bool) -> DetectedContext {
    let settings = load_settings_file(data_dir);
    let hour = Local::now().hour();
    let is_night = !(6..22).contains(&hour);

    #[cfg(target_os = "android")]
    {
        return DetectedContext {
            location_zone: settings.location_zone,
            active_app: if android_screen_on {
                Some("mobile_app".to_string())
            } else {
                None
            },
            screen_locked: !android_screen_on,
            is_night,
        };
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = android_screen_on;
        let screen_locked = detect_screen_locked().await;
        let active_app = if screen_locked {
            None
        } else {
            detect_desktop_active_app().await
        };
        DetectedContext {
            location_zone: settings.location_zone,
            active_app,
            screen_locked,
            is_night,
        }
    }
}

#[cfg(target_os = "linux")]
async fn detect_screen_locked() -> bool {
    for bin in ["qdbus-qt6", "qdbus"] {
        if let Ok(o) = tokio::process::Command::new(bin)
            .args([
                "org.freedesktop.ScreenSaver",
                "/ScreenSaver",
                "GetActive",
            ])
            .output()
            .await
            && o.status.success()
        {
            return String::from_utf8_lossy(&o.stdout).trim() == "true";
        }
    }
    for bin in ["qdbus-qt6", "qdbus"] {
        if let Ok(o) = tokio::process::Command::new(bin)
            .args([
                "--system",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/user/self",
                "org.freedesktop.DBus.Properties.Get",
                "org.freedesktop.login1.User",
                "IdleHint",
            ])
            .output()
            .await
            && o.status.success()
            && String::from_utf8_lossy(&o.stdout).trim() == "true"
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
async fn detect_screen_locked() -> bool {
    false
}

#[cfg(target_os = "windows")]
async fn detect_screen_locked() -> bool {
    false
}

#[cfg(target_os = "linux")]
async fn detect_desktop_active_app() -> Option<String> {
    if let Ok(out) = tokio::process::Command::new("xdotool")
        .args(["getactivewindow", "getwindowname"])
        .output()
        .await
        && out.status.success()
    {
        let title = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !title.is_empty() {
            return Some(categorize_app_signal(&title));
        }
    }

    // Wayland / headless compositor fallback: rank foreground GUI apps by live CPU%.
    if let Ok(out) = tokio::process::Command::new("ps")
        .args(["-eo", "pcpu,comm", "--sort=-pcpu", "--no-headers"])
        .output()
        .await
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines().take(25) {
            let mut cols = line.split_whitespace();
            let cpu: f64 = cols.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let comm = cols.next().unwrap_or("");
            if cpu < 0.8 {
                continue;
            }
            let lower = comm.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "ps" | "steam"
                    | "steamwebhelper"
                    | "kronis"
                    | "kronis-daemon"
                    | "kronis-desktop"
                    | "plasmashell"
                    | "kwin_wayland"
                    | "kwin_x11"
                    | "pipewire"
                    | "pipewire-pulse"
                    | "wireplumber"
                    | "pulseaudio"
                    | "systemd"
                    | "dbus-daemon"
                    | "dbus-broker"
                    | "kded6"
                    | "ksystemstats"
                    | "xwaylandvideobridge"
                    | "xdg-desktop-portal"
                    | "xdg-desktop-portal-kde"
                    | "language_server"
            ) || lower.starts_with("kworker")
                || lower.starts_with("irq/")
            {
                continue;
            }
            let cat = categorize_app_signal(&lower);
            if cat != "desktop_app" {
                return Some(cat);
            }
            if cpu >= 2.5 {
                let clean: String = lower
                    .chars()
                    .take(24)
                    .map(|ch| {
                        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                            ch
                        } else {
                            '_'
                        }
                    })
                    .collect();
                if !clean.is_empty() {
                    return Some(clean);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
async fn detect_desktop_active_app() -> Option<String> {
    if let Ok(out) = tokio::process::Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to get name of first application process whose frontmost is true",
        ])
        .output()
        .await
        && out.status.success()
    {
        let title = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !title.is_empty() {
            return Some(categorize_app_signal(&title));
        }
    }
    None
}

#[cfg(target_os = "windows")]
async fn detect_desktop_active_app() -> Option<String> {
    None
}

#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn categorize_app_signal(name_or_title: &str) -> String {
    let lower = name_or_title.to_ascii_lowercase();
    if ["zoom", "teams", "webex", "meet", "jitsi", "discord"]
        .iter()
        .any(|k| lower.contains(k))
    {
        "meeting".to_string()
    } else if ["anki"].iter().any(|k| lower.contains(k)) {
        "anki".to_string()
    } else if [
        "pdf_reader",
        "study_reader",
        "okular",
        "zathura",
        "evince",
        "xreader",
        "calibre",
        "preview",
        ".pdf",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        "pdf_reader".to_string()
    } else if [
        "nvim",
        "neovim",
        "code",
        "vscode",
        "rustrover",
        "intellij",
        "pycharm",
        "zed",
        "emacs",
        "helix",
        "antigravity",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        "vscode".to_string()
    } else if ["konsole", "kitty", "alacritty", "wezterm", "foot", "iterm", "terminal"]
        .iter()
        .any(|k| lower.contains(k))
    {
        "terminal".to_string()
    } else if ["firefox", "chromium", "chrome", "brave", "zen-bin", "librewolf", "safari", "edge"]
        .iter()
        .any(|k| lower.contains(k))
    {
        "browser".to_string()
    } else if ["gamescope", "lutris", "heroic", "retroarch", "wine64-preloader", "steam_app"]
        .iter()
        .any(|k| lower.contains(k))
    {
        "gaming".to_string()
    } else {
        "desktop_app".to_string()
    }
}
