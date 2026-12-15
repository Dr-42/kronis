use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr, UdpSocket};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingInvitePayload {
    pub v: u8,
    pub node_id: String,
    pub pubkey_hex: String,
    pub device_name: String,
    pub device_kind: String,
    pub owner: String,
    pub space: String,
    pub addrs: Vec<String>,
    pub hub_addrs: Vec<String>,
    pub issued_at_ms: i64,
    pub expires_at_ms: i64,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingInviteDto {
    pub invite_uri: String,
    pub payload: PairingInvitePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptPairingResultDto {
    pub paired_label: String,
    pub paired_addr: String,
    pub hub_addr: Option<String>,
    pub pubkey_hex: String,
    pub synced: bool,
    pub applied_changes: usize,
    pub sync_error: Option<String>,
}

fn canonical_invite_message(p: &PairingInvitePayload) -> String {
    format!(
        "kronis-pair-v1|{}|{}|{}|{}|{}|{}|{}|{}",
        p.v,
        p.node_id,
        p.pubkey_hex,
        p.device_name,
        p.space,
        p.addrs.join(","),
        p.issued_at_ms,
        p.expires_at_ms
    )
}

fn encode_hex(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    let trimmed = s.trim();
    if trimmed.len() % 2 != 0 {
        return Err("invalid hex length".to_string());
    }
    let mut out = Vec::with_capacity(trimmed.len() / 2);
    let bytes = trimmed.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| "invalid hex digit".to_string())?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| "invalid hex digit".to_string())?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() * 4 + 2) / 3);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64URL[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64URL[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64URL[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

fn b64url_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a' + 26) as u32),
        b'0'..=b'9' => Some((b - b'0' + 52) as u32),
        b'-' | b'+' => Some(62),
        b'_' | b'/' => Some(63),
        _ => None,
    }
}

fn base64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|&b| !b.is_ascii_whitespace() && b != b'=')
        .collect();
    if cleaned.len() % 4 == 1 {
        return Err("invalid base64url pairing payload".to_string());
    }
    let mut out = Vec::with_capacity((cleaned.len() * 3) / 4);
    for chunk in cleaned.chunks(4) {
        let c0 = b64url_val(chunk[0]).ok_or_else(|| "invalid base64url character".to_string())?;
        let c1 = b64url_val(chunk[1]).ok_or_else(|| "invalid base64url character".to_string())?;
        let c2 = if chunk.len() > 2 {
            b64url_val(chunk[2]).ok_or_else(|| "invalid base64url character".to_string())?
        } else {
            0
        };
        let c3 = if chunk.len() > 3 {
            b64url_val(chunk[3]).ok_or_else(|| "invalid base64url character".to_string())?
        } else {
            0
        };
        let triple = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
        out.push(((triple >> 16) & 0xff) as u8);
        if chunk.len() > 2 {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if chunk.len() > 3 {
            out.push((triple & 0xff) as u8);
        }
    }
    Ok(out)
}

pub fn discover_local_lan_ips() -> Vec<String> {
    let mut ips = Vec::new();
    let mut seen = HashSet::new();

    for probe in ["192.0.2.1:80", "10.255.255.254:80", "172.16.0.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
            && sock.connect(probe).is_ok()
            && let Ok(local) = sock.local_addr()
            && let IpAddr::V4(v4) = local.ip()
            && !v4.is_loopback()
            && !v4.is_unspecified()
            && !v4.is_link_local()
        {
            let s = v4.to_string();
            if seen.insert(s.clone()) {
                ips.push(s);
            }
        }
    }

    #[cfg(all(unix, not(target_os = "android")))]
    if let Ok(out) = std::process::Command::new("hostname").arg("-I").output()
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for tok in stdout.split_whitespace() {
            if let Ok(v4) = tok.parse::<std::net::Ipv4Addr>()
                && !v4.is_loopback()
                && !v4.is_unspecified()
                && !v4.is_link_local()
            {
                let s = v4.to_string();
                if seen.insert(s.clone()) {
                    ips.push(s);
                }
            }
        }
    }

    if ips.is_empty() {
        ips.push("127.0.0.1".to_string());
    }
    ips.truncate(6);
    ips
}

pub fn build_signed_invite(
    signing_key: &SigningKey,
    node_id: &str,
    device_name: &str,
    device_kind: &str,
    owner: &str,
    space: &str,
    sync_port: u16,
    hub_port: u16,
    issued_at_ms: i64,
    ttl_ms: i64,
) -> Result<PairingInviteDto, String> {
    let lan_ips = discover_local_lan_ips();
    let addrs: Vec<String> = lan_ips.iter().map(|ip| format!("{ip}:{sync_port}")).collect();
    let hub_addrs: Vec<String> = lan_ips.iter().map(|ip| format!("{ip}:{hub_port}")).collect();
    let pubkey_hex = encode_hex(&signing_key.verifying_key().to_bytes());

    let mut payload = PairingInvitePayload {
        v: 1,
        node_id: node_id.to_string(),
        pubkey_hex,
        device_name: device_name.to_string(),
        device_kind: device_kind.to_string(),
        owner: owner.to_string(),
        space: space.to_string(),
        addrs,
        hub_addrs,
        issued_at_ms,
        expires_at_ms: issued_at_ms + ttl_ms.max(60_000),
        signature: String::new(),
    };
    let msg = canonical_invite_message(&payload);
    let sig = signing_key.sign(msg.as_bytes());
    payload.signature = encode_hex(&sig.to_bytes());

    let json = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    let invite_uri = format!("kronis://pair?data={}", base64url_encode(&json));
    Ok(PairingInviteDto {
        invite_uri,
        payload,
    })
}

pub fn decode_and_verify_invite(input: &str, now_ms: i64) -> Result<PairingInvitePayload, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Pairing invite cannot be empty".to_string());
    }

    let payload: PairingInvitePayload = if trimmed.starts_with('{') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid pairing JSON: {e}"))?
    } else {
        let encoded = if let Some(rest) = trimmed.strip_prefix("kronis://pair") {
            let query = rest
                .split_once('?')
                .map(|(_, q)| q)
                .ok_or_else(|| "invalid kronis://pair URI (missing query)".to_string())?;
            query
                .split('&')
                .find_map(|kv| kv.strip_prefix("data="))
                .ok_or_else(|| "invalid kronis://pair URI (missing data parameter)".to_string())?
        } else {
            trimmed
        };
        let decoded = base64url_decode(encoded)?;
        serde_json::from_slice(&decoded).map_err(|e| format!("invalid pairing payload: {e}"))?
    };

    if payload.v != 1 {
        return Err(format!("unsupported pairing invite version: {}", payload.v));
    }
    if payload.addrs.is_empty() {
        return Err("pairing invite contains no reachable addresses".to_string());
    }
    if payload.expires_at_ms < now_ms {
        return Err(
            "Pairing invite has expired. Generate a fresh invite on the source device.".to_string(),
        );
    }

    let pk_bytes = decode_hex(&payload.pubkey_hex)
        .map_err(|e| format!("invalid pairing pubkey hex: {e}"))?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| "pairing pubkey must be 32 bytes".to_string())?;
    let vk = VerifyingKey::from_bytes(&pk_arr)
        .map_err(|e| format!("invalid Ed25519 pairing pubkey: {e}"))?;

    let sig_bytes = decode_hex(&payload.signature)
        .map_err(|e| format!("invalid pairing signature hex: {e}"))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "pairing signature must be 64 bytes".to_string())?;
    let sig = Signature::from_bytes(&sig_arr);

    let msg = canonical_invite_message(&payload);
    vk.verify(msg.as_bytes(), &sig)
        .map_err(|e| format!("pairing signature verification failed: {e}"))?;

    Ok(payload)
}

pub async fn pick_reachable_addr(addrs: &[String]) -> Option<String> {
    for raw in addrs {
        let trimmed = raw.trim();
        let Ok(sock_addr) = trimmed.parse::<SocketAddr>() else {
            continue;
        };
        if let Ok(Ok(_)) = tokio::time::timeout(
            std::time::Duration::from_millis(450),
            tokio::net::TcpStream::connect(sock_addr),
        )
        .await
        {
            return Some(trimmed.to_string());
        }
    }
    addrs.first().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_invite_roundtrip_and_tamper_rejection() {
        let sk = SigningKey::from_bytes(&[9u8; 32]);
        let invite = build_signed_invite(
            &sk,
            "node-1",
            "Workstation",
            "linux_desktop",
            "local",
            "private",
            11204,
            11210,
            1_700_000_000_000,
            900_000,
        )
        .expect("build invite");

        assert!(invite.invite_uri.starts_with("kronis://pair?data="));
        let verified = decode_and_verify_invite(&invite.invite_uri, 1_700_000_100_000)
            .expect("verify invite");
        assert_eq!(verified.device_name, "Workstation");
        assert_eq!(verified.pubkey_hex, invite.payload.pubkey_hex);

        // Expired check
        let expired = decode_and_verify_invite(&invite.invite_uri, 1_700_001_000_000);
        assert!(expired.unwrap_err().contains("expired"));

        // Tamper check
        let mut tampered = invite.payload.clone();
        tampered.addrs = vec!["10.0.0.99:11204".to_string()];
        let tampered_json = serde_json::to_string(&tampered).unwrap();
        assert!(decode_and_verify_invite(&tampered_json, 1_700_000_100_000).is_err());
    }
}
