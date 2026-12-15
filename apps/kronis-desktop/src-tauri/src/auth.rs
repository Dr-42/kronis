use std::{collections::HashMap, sync::Arc, time::Duration};

use kronis_core::types::now_ms;
use kronis_sync::{
    account_from_sub, build_pkce_auth_url, exchange_code_for_account, issue_session_token,
    oauth_credentials_from_env, owner_handle_for_user_hash, pubkey_fingerprint,
    space_id_for_user_hash, AccountRegistry, LocalAccount, OAuthConfig,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::Mutex,
};

use crate::{
    commands::AppState,
    theme::{load_settings_file, save_settings_file},
};

#[derive(Debug, Clone)]
pub struct PendingOAuthSession {
    pub config: OAuthConfig,
    pub code_verifier: String,
    pub state: String,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSummaryDto {
    pub user_hash: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub auth_provider: String,
    pub space_id: String,
    pub created_at_ms: i64,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingOAuthInfoDto {
    pub redirect_uri: String,
    pub state: String,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStateDto {
    pub logged_in: bool,
    pub active_user_hash: Option<String>,
    pub active_owner: String,
    pub active_space: String,
    pub active_email: Option<String>,
    pub active_display_name: String,
    pub active_avatar_url: Option<String>,
    pub session_token: Option<String>,
    pub oauth_client_id_configured: bool,
    pub oauth_client_id: Option<String>,
    pub accounts: Vec<AccountSummaryDto>,
    pub pending_auth: Option<PendingOAuthInfoDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartOAuthResultDto {
    pub auth_url: String,
    pub redirect_uri: String,
    pub state: String,
    pub browser_opened: bool,
}

fn accounts_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("accounts.json")
}

fn load_registry(data_dir: &std::path::Path) -> Result<AccountRegistry, String> {
    AccountRegistry::load(&accounts_path(data_dir)).map_err(|e| e.to_string())
}

fn save_registry(data_dir: &std::path::Path, reg: &AccountRegistry) -> Result<(), String> {
    reg.save(&accounts_path(data_dir)).map_err(|e| e.to_string())
}

fn resolve_oauth_credentials(
    data_dir: &std::path::Path,
    override_id: Option<String>,
    override_secret: Option<String>,
) -> Result<(String, Option<String>), String> {
    let settings = load_settings_file(data_dir);
    let (env_id, env_secret) = oauth_credentials_from_env();

    let client_id = override_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| settings.oauth_client_id.clone().filter(|s| !s.trim().is_empty()))
        .or(env_id)
        .ok_or_else(|| {
            "Google OAuth Client ID is not configured. Enter your Desktop OAuth Client ID or set KRONIS_GOOGLE_CLIENT_ID.".to_string()
        })?;

    let client_secret = override_secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| settings.oauth_client_secret.filter(|s| !s.trim().is_empty()))
        .or(env_secret);

    Ok((client_id, client_secret))
}

#[derive(Clone)]
struct OAuthRuntimeHandles {
    data_dir: std::path::PathBuf,
    db: Arc<Mutex<kronis_core::KronisDb>>,
    live: Arc<crate::live::LiveRuntime>,
    owner: Arc<Mutex<String>>,
    space: Arc<Mutex<String>>,
    signing_key: Arc<ed25519_dalek::SigningKey>,
    daemon_managed: bool,
}

impl OAuthRuntimeHandles {
    fn from_state(state: &AppState) -> Self {
        Self {
            data_dir: state.data_dir.clone(),
            db: state.db.clone(),
            live: state.live.clone(),
            owner: state.owner.clone(),
            space: state.space.clone(),
            signing_key: state.signing_key.clone(),
            daemon_managed: state.daemon_managed,
        }
    }
}

async fn apply_registry_identity(
    rt: &OAuthRuntimeHandles,
    app: Option<&AppHandle>,
    reg: &AccountRegistry,
) -> Result<(), String> {
    let mut settings = load_settings_file(&rt.data_dir);
    if let Some(active) = reg.active_account() {
        let next_owner = owner_handle_for_user_hash(&active.user_hash);
        let next_space = if active.space_id.trim().is_empty() {
            space_id_for_user_hash(&active.user_hash)
        } else {
            active.space_id.clone()
        };
        settings.owner = next_owner.clone();
        settings.space = next_space.clone();
        if let Some(name) = active
            .display_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(active.email.as_deref())
        {
            settings.display_name = name.to_string();
        }
    } else {
        settings.owner = "local".to_string();
        settings.space = "private".to_string();
        if settings.display_name.trim().is_empty() {
            settings.display_name = "Local User".to_string();
        }
    }

    save_settings_file(&rt.data_dir, &settings)?;
    *rt.owner.lock().await = settings.owner.clone();
    *rt.space.lock().await = settings.space.clone();
    *rt.live.owner.lock().await = settings.owner.clone();
    *rt.live.space.lock().await = settings.space.clone();
    {
        let db = rt.db.lock().await;
        db.seed_day_one(&settings.owner, &settings.space)
            .map_err(|e| e.to_string())?;
    }

    if rt.daemon_managed {
        if let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
        {
            let mut req = client.post("http://127.0.0.1:11214/reload");
            if let Some(tok) = crate::security::read_ipc_token(&rt.data_dir) {
                req = req.bearer_auth(tok);
            }
            let _ = req.send().await;
        }
    } else {
        rt.live.refresh_space_authorization().await;
        let _ = rt.live.run_once(false).await;
    }

    if let Some(handle) = app {
        let _ = handle.emit("kronis-updated", now_ms());
    }
    Ok(())
}

pub fn build_auth_state_dto(
    state: &AppState,
    pending: Option<&PendingOAuthSession>,
    owner: &str,
    space: &str,
) -> Result<AuthStateDto, String> {
    let settings = load_settings_file(&state.data_dir);
    let (env_id, _) = oauth_credentials_from_env();
    let effective_client_id = settings
        .oauth_client_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or(env_id);

    let reg = load_registry(&state.data_dir)?;
    let active = reg.active_account().cloned();
    let active_hash = active.as_ref().map(|a| a.user_hash.clone());
    let session_token = active_hash
        .as_deref()
        .map(|h| issue_session_token(h, &state.signing_key, now_ms() / 1_000));

    let accounts = reg
        .accounts
        .iter()
        .map(|a| AccountSummaryDto {
            user_hash: a.user_hash.clone(),
            email: a.email.clone(),
            display_name: a.display_name.clone(),
            avatar_url: a.avatar_url.clone(),
            auth_provider: a.auth_provider.clone(),
            space_id: a.space_id.clone(),
            created_at_ms: a.created_at_ms,
            is_active: active_hash.as_deref() == Some(a.user_hash.as_str()),
        })
        .collect();

    Ok(AuthStateDto {
        logged_in: active.is_some(),
        active_user_hash: active_hash,
        active_owner: owner.to_string(),
        active_space: space.to_string(),
        active_email: active.as_ref().and_then(|a| a.email.clone()),
        active_display_name: active
            .as_ref()
            .and_then(|a| a.display_name.clone())
            .unwrap_or(settings.display_name),
        active_avatar_url: active.as_ref().and_then(|a| a.avatar_url.clone()),
        session_token,
        oauth_client_id_configured: effective_client_id.is_some(),
        oauth_client_id: effective_client_id,
        accounts,
        pending_auth: pending.map(|p| PendingOAuthInfoDto {
            redirect_uri: p.config.redirect_uri.clone(),
            state: p.state.clone(),
            started_at_ms: p.started_at_ms,
        }),
    })
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &input[i + 1..i + 3];
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn parse_oauth_query_params(raw_url_or_query: &str) -> HashMap<String, String> {
    let query = raw_url_or_query
        .split_once('?')
        .map(|(_, q)| q)
        .unwrap_or(raw_url_or_query);
    let query = query.split('#').next().unwrap_or(query);
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k.trim()), percent_decode(v.trim()));
        }
    }
    map
}

async fn finish_oauth_exchange(
    rt: &OAuthRuntimeHandles,
    pending: &PendingOAuthSession,
    code: &str,
    app: Option<&AppHandle>,
) -> Result<LocalAccount, String> {
    let fp = pubkey_fingerprint(&rt.signing_key.verifying_key());
    let account = exchange_code_for_account(&pending.config, code, &pending.code_verifier, &fp)
        .await
        .map_err(|e| e.to_string())?;

    let mut reg = load_registry(&rt.data_dir)?;
    reg.upsert_account(account.clone(), true);
    save_registry(&rt.data_dir, &reg)?;
    apply_registry_identity(rt, app, &reg).await?;
    Ok(account)
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

async fn write_oauth_html(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    title: &str,
    detail_safe: &str,
) {
    let safe_title = html_escape(title);
    let body = format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>{safe_title}</title>\
         <style>body{{background:#0a0a0c;color:#e2e2ea;font-family:monospace;display:grid;place-items:center;height:100vh;margin:0;}}\
         .card{{background:#111114;border:1px solid #2e2e38;border-radius:10px;padding:24px 28px;max-width:440px;}}\
         h1{{font-size:18px;margin:0 0 8px;color:#a49fff;}}p{{font-size:13px;color:#9a9ab0;line-height:1.5;}}</style>\
         </head><body><div class='card'><h1>{safe_title}</h1><p>{detail_safe}</p></div></body></html>"
    );
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
    let _ = stream.shutdown().await;
}

#[tauri::command]
pub async fn get_auth_state(state: State<'_, AppState>) -> Result<AuthStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    let pending = state.pending_oauth.lock().await.clone();
    build_auth_state_dto(&state, pending.as_ref(), &owner, &space)
}

#[tauri::command]
pub async fn start_google_oauth(
    client_id: Option<String>,
    client_secret: Option<String>,
    open_browser: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StartOAuthResultDto, String> {
    crate::security::require_unlocked(&state).await?;
    let (resolved_id, resolved_secret) =
        resolve_oauth_credentials(&state.data_dir, client_id, client_secret)?;

    // Persist client credentials if provided so subsequent sign-ins need zero re-entry.
    let mut settings = load_settings_file(&state.data_dir);
    if settings.oauth_client_id.as_deref() != Some(resolved_id.as_str())
        || settings.oauth_client_secret != resolved_secret
    {
        settings.oauth_client_id = Some(resolved_id.clone());
        settings.oauth_client_secret = resolved_secret.clone();
        let _ = save_settings_file(&state.data_dir, &settings);
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("failed binding OAuth loopback callback listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed reading OAuth callback port: {e}"))?
        .port();
    let redirect_uri = std::env::var("KRONIS_OAUTH_REDIRECT_URI")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}/auth/callback"));

    let oauth_cfg = OAuthConfig {
        client_id: resolved_id,
        client_secret: resolved_secret,
        redirect_uri: redirect_uri.clone(),
    };
    let pkce = build_pkce_auth_url(&oauth_cfg);
    let session = PendingOAuthSession {
        config: oauth_cfg,
        code_verifier: pkce.code_verifier,
        state: pkce.state.clone(),
        started_at_ms: now_ms(),
    };
    *state.pending_oauth.lock().await = Some(session.clone());

    let browser_opened = if open_browser.unwrap_or(true) {
        app.opener().open_url(&pkce.auth_url, None::<&str>).is_ok()
    } else {
        false
    };

    // Spawn ephemeral single-use loopback callback server.
    let rt = OAuthRuntimeHandles::from_state(&state);
    let pending_slot = state.pending_oauth.clone();
    let app_clone = app.clone();

    tokio::spawn(async move {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
        loop {
            let active_still_matches = pending_slot
                .lock()
                .await
                .as_ref()
                .map(|p| p.state == session.state)
                .unwrap_or(false);
            if !active_still_matches {
                return;
            }
            let accepted = tokio::time::timeout_at(deadline, listener.accept()).await;
            let Ok(Ok((mut stream, _peer))) = accepted else {
                return;
            };
            let mut reader = BufReader::new(&mut stream);
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).await.is_err() {
                continue;
            }
            let target = req_line.split_whitespace().nth(1).unwrap_or("");
            if target.starts_with("/favicon") {
                write_oauth_html(&mut stream, "404 Not Found", "Not Found", "Not found.").await;
                continue;
            }
            let params = parse_oauth_query_params(target);

            if let Some(err) = params.get("error") {
                write_oauth_html(
                    &mut stream,
                    "400 Bad Request",
                    "Google Sign-In Cancelled",
                    &format!("OAuth error: {}", html_escape(err)),
                )
                .await;
                return;
            }

            let Some(code) = params.get("code").filter(|c| !c.is_empty()) else {
                write_oauth_html(
                    &mut stream,
                    "400 Bad Request",
                    "Missing Authorization Code",
                    "Callback did not receive a Google OAuth code parameter.",
                )
                .await;
                continue;
            };
            let state_param = params.get("state").map(String::as_str).unwrap_or("");
            if state_param != session.state {
                write_oauth_html(
                    &mut stream,
                    "400 Bad Request",
                    "OAuth State Mismatch",
                    "CSRF state check failed. Retry signing in from Kronis.",
                )
                .await;
                return;
            }

            match finish_oauth_exchange(&rt, &session, code, Some(&app_clone)).await {
                Ok(acc) => {
                    *pending_slot.lock().await = None;
                    let who = html_escape(
                        &acc.email
                            .or(acc.display_name)
                            .unwrap_or_else(|| acc.space_id.clone()),
                    );
                    let safe_space = html_escape(&acc.space_id);
                    write_oauth_html(
                        &mut stream,
                        "200 OK",
                        "Signed In to Kronis",
                        &format!("Authenticated as <strong>{who}</strong> ({safe_space}). You can close this browser tab."),
                    )
                    .await;
                    return;
                }
                Err(err) => {
                    write_oauth_html(
                        &mut stream,
                        "502 Bad Gateway",
                        "Token Exchange Failed",
                        &format!("Could not verify Google OAuth code: {}", html_escape(&err)),
                    )
                    .await;
                    return;
                }
            }
        }
    });

    Ok(StartOAuthResultDto {
        auth_url: pkce.auth_url,
        redirect_uri,
        state: pkce.state,
        browser_opened,
    })
}

#[tauri::command]
pub async fn complete_google_oauth_manual(
    callback_input: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AuthStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let trimmed = callback_input.trim();
    if trimmed.is_empty() {
        return Err("callback URL cannot be empty".to_string());
    }
    let session = state
        .pending_oauth
        .lock()
        .await
        .clone()
        .ok_or_else(|| "no pending Google OAuth login; click Sign in with Google first".to_string())?;
    if now_ms() - session.started_at_ms > 180_000 {
        *state.pending_oauth.lock().await = None;
        return Err("Pending Google OAuth session expired. Start sign-in again.".to_string());
    }

    let params = parse_oauth_query_params(trimmed);
    let st = params
        .get("state")
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Paste the complete redirect URL including state= for CSRF verification".to_string())?;
    if st != session.state {
        return Err("OAuth CSRF state mismatch in pasted callback URL".to_string());
    }
    let code = params
        .get("code")
        .cloned()
        .filter(|c| !c.is_empty())
        .ok_or_else(|| "no 'code=' parameter found in callback URL".to_string())?;

    let rt = OAuthRuntimeHandles::from_state(&state);
    finish_oauth_exchange(&rt, &session, &code, Some(&app)).await?;
    *state.pending_oauth.lock().await = None;

    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    build_auth_state_dto(&state, None, &owner, &space)
}

#[tauri::command]
pub async fn create_offline_user(
    display_name: String,
    handle: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AuthStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let clean_name = display_name.trim();
    if clean_name.is_empty() {
        return Err("display_name cannot be empty".to_string());
    }
    let handle_seed = handle
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            clean_name
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect()
        });
    let fp = pubkey_fingerprint(&state.signing_key.verifying_key());
    let account = account_from_sub(
        &format!("local:{handle_seed}"),
        None,
        Some(clean_name.to_string()),
        &fp,
    );

    let mut reg = load_registry(&state.data_dir)?;
    reg.upsert_account(account, true);
    save_registry(&state.data_dir, &reg)?;
    let rt = OAuthRuntimeHandles::from_state(&state);
    apply_registry_identity(&rt, Some(&app), &reg).await?;

    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    let pending = state.pending_oauth.lock().await.clone();
    build_auth_state_dto(&state, pending.as_ref(), &owner, &space)
}

#[tauri::command]
pub async fn switch_user_account(
    user_hash: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AuthStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let mut reg = load_registry(&state.data_dir)?;
    let target = user_hash.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if !reg.switch_active(target) {
        return Err("requested user account not found".to_string());
    }
    save_registry(&state.data_dir, &reg)?;
    let rt = OAuthRuntimeHandles::from_state(&state);
    apply_registry_identity(&rt, Some(&app), &reg).await?;

    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    let pending = state.pending_oauth.lock().await.clone();
    build_auth_state_dto(&state, pending.as_ref(), &owner, &space)
}

#[tauri::command]
pub async fn remove_user_account(
    user_hash: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AuthStateDto, String> {
    crate::security::require_unlocked(&state).await?;
    let mut reg = load_registry(&state.data_dir)?;
    if !reg.remove_account(user_hash.trim()) {
        return Err("account not found".to_string());
    }
    save_registry(&state.data_dir, &reg)?;
    let rt = OAuthRuntimeHandles::from_state(&state);
    apply_registry_identity(&rt, Some(&app), &reg).await?;

    let owner = state.owner.lock().await.clone();
    let space = state.space.lock().await.clone();
    let pending = state.pending_oauth.lock().await.clone();
    build_auth_state_dto(&state, pending.as_ref(), &owner, &space)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_decodes_google_callback_query_params() {
        let params = parse_oauth_query_params(
            "http://127.0.0.1:41235/auth/callback?state=csrf-123&code=4%2F0AQlEd8%2Babc&scope=email%20profile",
        );
        assert_eq!(params.get("state").map(String::as_str), Some("csrf-123"));
        assert_eq!(
            params.get("code").map(String::as_str),
            Some("4/0AQlEd8+abc")
        );
    }
}
