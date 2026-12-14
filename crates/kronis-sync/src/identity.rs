use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};

use crate::error::{Result, SyncError};

/// Atomically writes sensitive file bytes with private permissions (`0600` file, `0700` dir on Unix).
pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let tmp_path = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp_path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Generates a fresh Ed25519 signing keypair using OS randomness.
pub fn generate_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

/// Loads an Ed25519 `SigningKey` from `path` (`node.key`, 32 raw bytes),
/// or generates and persists a new keypair if the file does not exist.
pub fn load_or_generate_signing_key(path: &Path) -> Result<SigningKey> {
    if path.exists() {
        let bytes = fs::read(path)?;
        let arr: [u8; 32] = bytes.try_into().map_err(|v: Vec<u8>| {
            SyncError::Crypto(format!(
                "expected 32-byte node key at {}, found {} bytes",
                path.display(),
                v.len()
            ))
        })?;
        return Ok(SigningKey::from_bytes(&arr));
    }

    let signing_key = generate_signing_key();
    write_private_file(path, &signing_key.to_bytes())?;
    Ok(signing_key)
}

/// Returns the lowercase hex-encoded SHA-256 fingerprint of an Ed25519 public key.
pub fn pubkey_fingerprint(vk: &VerifyingKey) -> String {
    let mut h = Sha256::new();
    h.update(vk.to_bytes());
    hex::encode(h.finalize())
}

/// Returns the lowercase hex encoding of the 32-byte verifying key.
pub fn pubkey_hex(vk: &VerifyingKey) -> String {
    hex::encode(vk.to_bytes())
}

/// Parses a 32-byte Ed25519 verifying key from hex.
pub fn parse_verifying_key_hex(hex_str: &str) -> Result<VerifyingKey> {
    let bytes = hex::decode(hex_str)?;
    let arr: [u8; 32] = bytes.try_into().map_err(|v: Vec<u8>| {
        SyncError::Crypto(format!("expected 32-byte verifying key, got {}", v.len()))
    })?;
    VerifyingKey::from_bytes(&arr)
        .map_err(|e| SyncError::Crypto(format!("invalid ed25519 verifying key: {e}")))
}

/// Parses a 64-byte Ed25519 signature from hex.
pub fn parse_signature_hex(hex_str: &str) -> Result<Signature> {
    let bytes = hex::decode(hex_str)?;
    let arr: [u8; 64] = bytes.try_into().map_err(|v: Vec<u8>| {
        SyncError::Crypto(format!("expected 64-byte signature, got {}", v.len()))
    })?;
    Ok(Signature::from_bytes(&arr))
}

/// Computes the deterministic local user hash (`sha256(sub)`) from an OAuth subject claim.
pub fn user_hash_from_sub(sub: &str) -> String {
    let mut h = Sha256::new();
    h.update(sub.as_bytes());
    hex::encode(h.finalize())
}

/// Percent-encodes a string per RFC 3986 unreserved characters.
pub fn urlencoding_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Returns the default local data directory for Kronis (`~/.local/share/kronis` on Linux).
pub fn default_data_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty() {
            return PathBuf::from(xdg).join("kronis");
        }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty() {
            return PathBuf::from(home).join(".local/share/kronis");
        }
    PathBuf::from(".").join("kronis")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn key_generation_and_reload_roundtrip() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let key_path = std::env::temp_dir().join(format!("kronis_node_key_{nanos}.key"));

        let k1 = load_or_generate_signing_key(&key_path).expect("generate key");
        let k2 = load_or_generate_signing_key(&key_path).expect("reload key");
        assert_eq!(k1.to_bytes(), k2.to_bytes());
        assert_eq!(
            pubkey_fingerprint(&k1.verifying_key()),
            pubkey_fingerprint(&k2.verifying_key())
        );
        assert_eq!(pubkey_fingerprint(&k1.verifying_key()).len(), 64);

        let _ = fs::remove_file(key_path);
    }

    #[test]
    fn user_hash_is_deterministic_sha256() {
        let h1 = user_hash_from_sub("google-sub-12345");
        let h2 = user_hash_from_sub("google-sub-12345");
        let h3 = user_hash_from_sub("google-sub-99999");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 64);
    }
}
