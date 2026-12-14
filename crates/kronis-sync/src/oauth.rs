use std::fs;
use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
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
    #[serde(default)]
    pub picture: Option<String>,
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
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub node_pubkey_fingerprint: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub auth_provider: String,
    #[serde(default)]
    pub space_id: String,
}

pub fn space_id_for_user_hash(user_hash: &str) -> String {
    let prefix: String = user_hash.chars().take(12).collect();
    if prefix.is_empty() {
        "private".to_string()
    } else {
        format!("u-{prefix}")
    }
}

pub fn owner_handle_for_user_hash(user_hash: &str) -> String {
    space_id_for_user_hash(user_hash)
}

/// Multi-user registry persisted in `accounts.json` so a single Kronis node can isolate and switch
/// cleanly between multiple Google OAuth and offline user spaces.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountRegistry {
    #[serde(default)]
    pub active_user_hash: Option<String>,
    #[serde(default)]
    pub accounts: Vec<LocalAccount>,
}

impl AccountRegistry {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let mut reg: AccountRegistry = serde_json::from_str(&raw)?;
        for acc in &mut reg.accounts {
            if acc.space_id.trim().is_empty() {
                acc.space_id = space_id_for_user_hash(&acc.user_hash);
            }
            if acc.auth_provider.trim().is_empty() {
                acc.auth_provider = if acc.email.is_some() {
                    "google_oauth".to_string()
                } else {
                    "offline".to_string()
                };
            }
        }
        Ok(reg)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(path, raw)?;
        Ok(())
    }

    pub fn active_account(&self) -> Option<&LocalAccount> {
        let active = self.active_user_hash.as_deref()?;
        self.accounts.iter().find(|a| a.user_hash == active)
    }

    pub fn upsert_account(&mut self, mut account: LocalAccount, activate: bool) {
        if account.space_id.trim().is_empty() {
            account.space_id = space_id_for_user_hash(&account.user_hash);
        }
        if account.auth_provider.trim().is_empty() {
            account.auth_provider = if account.email.is_some() {
                "google_oauth".to_string()
            } else {
                "offline".to_string()
            };
        }
        let hash = account.user_hash.clone();
        if let Some(existing) = self.accounts.iter_mut().find(|a| a.user_hash == hash) {
            *existing = account;
        } else {
            self.accounts.push(account);
        }
        if activate {
            self.active_user_hash = Some(hash);
        }
    }

    pub fn switch_active(&mut self, user_hash: Option<&str>) -> bool {
        match user_hash {
            None => {
                self.active_user_hash = None;
                true
            }
            Some(target) => {
                if self.accounts.iter().any(|a| a.user_hash == target) {
                    self.active_user_hash = Some(target.to_string());
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn remove_account(&mut self, user_hash: &str) -> bool {
        let before = self.accounts.len();
        self.accounts.retain(|a| a.user_hash != user_hash);
        if self.active_user_hash.as_deref() == Some(user_hash) {
            self.active_user_hash = None;
        }
        self.accounts.len() != before
    }
}

/// Issues a self-contained Ed25519-signed session token (`BASE64URL(user_hash:ts).BASE64URL(sig)`),
/// mirroring crdt-sql-rs's stateless verification format.
pub fn issue_session_token(
    user_hash: &str,
    signing_key: &SigningKey,
    issued_at_s: i64,
) -> String {
    let payload = format!("{user_hash}:{issued_at_s}");
    let sig: Signature = signing_key.sign(payload.as_bytes());
    format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(payload.as_bytes()),
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    )
}

/// Verifies a session token issued by `issue_session_token` and returns the embedded `user_hash`.
pub fn verify_session_token(token: &str, verifying_key: &VerifyingKey) -> Option<String> {
    let (payload_b64, sig_b64) = token.split_once('.')?;
    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
    let sig_arr: [u8; 64] = sig_bytes.try_into().ok()?;
    let sig = Signature::from_bytes(&sig_arr);
    verifying_key.verify(&payload_bytes, &sig).ok()?;
    let payload_str = std::str::from_utf8(&payload_bytes).ok()?;
    let (user_hash, _ts) = payload_str.split_once(':')?;
    if user_hash.is_empty() {
        None
    } else {
        Some(user_hash.to_string())
    }
}

pub fn oauth_credentials_from_env() -> (Option<String>, Option<String>) {
    let id = std::env::var("KRONIS_GOOGLE_CLIENT_ID")
        .ok()
        .or_else(|| std::env::var("GOOGLE_CLIENT_ID").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let secret = std::env::var("KRONIS_GOOGLE_CLIENT_SECRET")
        .ok()
        .or_else(|| std::env::var("GOOGLE_CLIENT_SECRET").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    (id, secret)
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
    let user_hash = user_hash_from_sub(sub);
    let auth_provider = if email.is_some() {
        "google_oauth".to_string()
    } else {
        "offline".to_string()
    };
    let space_id = space_id_for_user_hash(&user_hash);
    LocalAccount {
        user_hash,
        email,
        display_name,
        avatar_url: None,
        node_pubkey_fingerprint: node_pubkey_fingerprint.to_string(),
        created_at_ms: now_ms(),
        auth_provider,
        space_id,
    }
}

pub fn account_from_id_token(
    id_token: &str,
    node_pubkey_fingerprint: &str,
) -> Result<LocalAccount> {
    let claims = decode_id_token_claims(id_token)?;
    let mut account = account_from_sub(
        &claims.sub,
        claims.email,
        claims.name,
        node_pubkey_fingerprint,
    );
    account.avatar_url = claims.picture.filter(|s| !s.trim().is_empty());
    Ok(account)
}

pub fn random_salt_hex() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn salted_secret_hash_hex(salt_hex: &str, domain: &str, secret: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt_hex.as_bytes());
    hasher.update(b":");
    hasher.update(domain.as_bytes());
    hasher.update(b":");
    hasher.update(secret.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_salted_secret_hash(
    salt_hex: &str,
    domain: &str,
    secret: &str,
    expected_hex: &str,
) -> bool {
    let candidate = salted_secret_hash_hex(salt_hex, domain, secret);
    let a = candidate.as_bytes();
    let b = expected_hex.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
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

    #[test]
    fn account_registry_isolates_multi_user_spaces_and_switches() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kronis_accounts_{nanos}.json"));

        let mut reg = AccountRegistry::default();
        let alice = account_from_sub(
            "google-sub-alice",
            Some("alice@example.org".into()),
            Some("Alice".into()),
            "fp-1",
        );
        let bob = account_from_sub(
            "google-sub-bob",
            Some("bob@example.org".into()),
            Some("Bob".into()),
            "fp-1",
        );
        assert_ne!(alice.space_id, bob.space_id);
        assert!(alice.space_id.starts_with("u-"));

        reg.upsert_account(alice.clone(), true);
        reg.upsert_account(bob.clone(), false);
        assert_eq!(reg.active_account().map(|a| a.user_hash.as_str()), Some(alice.user_hash.as_str()));

        assert!(reg.switch_active(Some(&bob.user_hash)));
        reg.save(&path).expect("save registry");

        let reloaded = AccountRegistry::load(&path).expect("load registry");
        assert_eq!(reloaded.accounts.len(), 2);
        assert_eq!(reloaded.active_account().map(|a| a.space_id.as_str()), Some(bob.space_id.as_str()));

        let _ = fs::remove_file(path);
    }

    #[test]
    fn session_token_roundtrips_and_rejects_tampering() {
        let mut sk_bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut sk_bytes);
        let sk = SigningKey::from_bytes(&sk_bytes);
        let vk = sk.verifying_key();

        let token = issue_session_token("hash-abc", &sk, 1_797_000_000);
        assert_eq!(verify_session_token(&token, &vk).as_deref(), Some("hash-abc"));

        let tampered = format!("{token}x");
        assert_eq!(verify_session_token(&tampered, &vk), None);
    }
}
