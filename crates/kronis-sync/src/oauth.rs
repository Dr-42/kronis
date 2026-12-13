use std::fs;
use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use kronis_core::types::now_ms;
use rand::RngCore;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{Result, SyncError};
use crate::identity::{urlencoding_encode, user_hash_from_sub};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkceAuthRequest {
    pub auth_url: String,
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GoogleTokenResponse {
    id_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoogleClaims {
    pub sub: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

/// Locally cached identity bootstrapped once from Google OAuth (or offline seed).
/// Once persisted, Kronis never requires network access or OAuth again.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalAccount {
    pub user_hash: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    pub node_pubkey_fingerprint: String,
    pub created_at_ms: i64,
}

impl LocalAccount {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path)?;
        let account: LocalAccount = serde_json::from_str(&raw)?;
        Ok(Some(account))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(path, raw)?;
        Ok(())
    }
}

/// Builds a Google OAuth 2.0 Authorization Code + PKCE (S256) URL.
pub fn build_pkce_auth_url(config: &OAuthConfig) -> PkceAuthRequest {
    let mut verifier_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut verifier_bytes);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

    let mut hasher = Sha256::new();
    hasher.update(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());

    let state = Uuid::new_v4().to_string();
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?\
         client_id={client_id}\
         &redirect_uri={redirect_uri}\
         &response_type=code\
         &scope=openid%20email%20profile\
         &code_challenge={code_challenge}\
         &code_challenge_method=S256\
         &state={state}",
        client_id = urlencoding_encode(&config.client_id),
        redirect_uri = urlencoding_encode(&config.redirect_uri),
        code_challenge = code_challenge,
        state = urlencoding_encode(&state),
    );

    PkceAuthRequest {
        auth_url,
        code_verifier,
        code_challenge,
        state,
    }
}

/// Extracts `GoogleClaims` (`sub`, `email`, `name`) from an OIDC `id_token` JWT payload.
pub fn decode_id_token_claims(id_token: &str) -> Result<GoogleClaims> {
    let mut parts = id_token.split('.');
    let _header = parts
        .next()
        .ok_or_else(|| SyncError::OAuth("malformed id_token: missing header".into()))?;
    let payload_b64 = parts
        .next()
        .ok_or_else(|| SyncError::OAuth("malformed id_token: missing payload".into()))?;
    if parts.next().is_none() {
        return Err(SyncError::OAuth(
            "malformed id_token: missing signature segment".into(),
        ));
    }

    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64)?;
    let claims: GoogleClaims = serde_json::from_slice(&payload_bytes)?;
    if claims.sub.is_empty() {
        return Err(SyncError::OAuth("id_token missing sub claim".into()));
    }
    Ok(claims)
}

pub fn account_from_sub(
    sub: &str,
    email: Option<String>,
    display_name: Option<String>,
    node_pubkey_fingerprint: &str,
) -> LocalAccount {
    LocalAccount {
        user_hash: user_hash_from_sub(sub),
        email,
        display_name,
        node_pubkey_fingerprint: node_pubkey_fingerprint.to_string(),
        created_at_ms: now_ms(),
    }
}

pub fn account_from_id_token(
    id_token: &str,
    node_pubkey_fingerprint: &str,
) -> Result<LocalAccount> {
    let claims = decode_id_token_claims(id_token)?;
    Ok(account_from_sub(
        &claims.sub,
        claims.email,
        claims.name,
        node_pubkey_fingerprint,
    ))
}

/// Exchanges a Google OAuth authorization code + PKCE `code_verifier` for an `id_token`,
/// derives the deterministic `user_hash`, and returns a cacheable `LocalAccount`.
pub async fn exchange_code_for_account(
    config: &OAuthConfig,
    code: &str,
    code_verifier: &str,
    node_pubkey_fingerprint: &str,
) -> Result<LocalAccount> {
    let client = Client::new();
    let mut form: Vec<(&str, &str)> = vec![
        ("code", code),
        ("client_id", config.client_id.as_str()),
        ("redirect_uri", config.redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", code_verifier),
    ];
    if let Some(secret) = config.client_secret.as_deref() {
        form.push(("client_secret", secret));
    }

    let res = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?;

    if !res.status().is_success() {
        let status = res.status();
        let err_body = res.text().await.unwrap_or_default();
        return Err(SyncError::OAuth(format!(
            "token exchange failed ({status}): {err_body}"
        )));
    }

    let token_res: GoogleTokenResponse = res.json().await?;
    account_from_id_token(&token_res.id_token, node_pubkey_fingerprint)
}

/// Loads an already-cached `LocalAccount`, or creates and persists an offline account
/// without touching the network.
pub fn load_or_create_offline_account(
    path: &Path,
    offline_subject: &str,
    display_name: Option<String>,
    node_pubkey_fingerprint: &str,
) -> Result<LocalAccount> {
    if let Some(existing) = LocalAccount::load(path)? {
        return Ok(existing);
    }
    let account = account_from_sub(
        offline_subject,
        None,
        display_name,
        node_pubkey_fingerprint,
    );
    account.save(path)?;
    Ok(account)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn builds_pkce_url_and_extracts_jwt_sub() {
        let cfg = OAuthConfig {
            client_id: "test-client.apps.googleusercontent.com".to_string(),
            client_secret: None,
            redirect_uri: "http://127.0.0.1:41234/callback".to_string(),
        };
        let req = build_pkce_auth_url(&cfg);
        assert!(req
            .auth_url
            .starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(req.auth_url.contains("code_challenge_method=S256"));
        assert!(req.auth_url.contains(&req.code_challenge));
        assert!(!req.code_verifier.is_empty());

        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            r#"{"sub":"10987654321","email":"dr42@example.org","name":"Dr-42"}"#,
        );
        let jwt = format!("{header}.{payload}.sig");
        let acc = account_from_id_token(&jwt, "fp-abc").expect("decode jwt");
        assert_eq!(acc.user_hash, user_hash_from_sub("10987654321"));
        assert_eq!(acc.email.as_deref(), Some("dr42@example.org"));
        assert_eq!(acc.display_name.as_deref(), Some("Dr-42"));
    }

    #[test]
    fn caches_local_account_for_offline_reuse() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kronis_account_{nanos}.json"));

        let created = load_or_create_offline_account(
            &path,
            "local-dr42",
            Some("Dr-42".into()),
            "node-fp-1",
        )
        .expect("create offline");
        let reloaded = LocalAccount::load(&path)
            .expect("load")
            .expect("cached exists");
        assert_eq!(created, reloaded);

        let _ = fs::remove_file(path);
    }
}
