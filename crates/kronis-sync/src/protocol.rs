use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use kronis_core::{types::now_ms, CrrChange, KronisDb};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Notify, RwLock, Semaphore};
use uuid::Uuid;

use crate::error::{Result, SyncError};
use crate::identity::{parse_signature_hex, parse_verifying_key_hex, pubkey_hex};
use crate::space::{authorize_peer_for_space, CapabilityRole, Space, SpaceCapability};

pub const MAX_SYNC_FRAME_BYTES: usize = 16 * 1024 * 1024; // 16 MiB
pub const MAX_PREAUTH_FRAME_BYTES: usize = 16 * 1024; // 16 KiB
pub const DEFAULT_SYNC_PORT: u16 = 11204;
const MAX_CONCURRENT_SYNC_CONNS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SyncMsg {
    Challenge {
        nonce: String,
    },
    ChallengeResponse {
        nonce: String,
        signature: String,
        verifying_key: String,
    },
    SyncRequest {
        space: String,
        since_db_version: i64,
        peer_pubkey: String,
        #[serde(default)]
        local_node_count: Option<usize>,
        #[serde(default)]
        needs_full_repair: bool,
        #[serde(default)]
        listen_port: Option<u16>,
    },
    SyncPush {
        space: String,
        since_db_version: i64,
        peer_pubkey: String,
        changes: Vec<CrrChange>,
        #[serde(default)]
        local_node_count: Option<usize>,
        #[serde(default)]
        needs_full_repair: bool,
        #[serde(default)]
        listen_port: Option<u16>,
    },
    SyncChanges {
        changes: Vec<CrrChange>,
        max_db_version: i64,
    },
    Error {
        message: String,
    },
}

#[derive(Clone)]
pub struct SpaceRegistration {
    pub space: Space,
    pub capabilities: Vec<SpaceCapability>,
    pub db: Option<Arc<Mutex<KronisDb>>>,
}

#[derive(Clone)]
pub struct SyncServerState {
    pub signing_key: Arc<SigningKey>,
    pub db: Arc<Mutex<KronisDb>>,
    pub spaces: Arc<RwLock<HashMap<String, SpaceRegistration>>>,
    pub notify: Arc<Notify>,
    /// Latest authenticated inbound reachable address per peer pubkey (lowercase hex).
    pub observed_peers: Arc<RwLock<HashMap<String, SocketAddr>>>,
}

impl SyncServerState {
    pub fn new(signing_key: Arc<SigningKey>, db: Arc<Mutex<KronisDb>>) -> Self {
        Self {
            signing_key,
            db,
            spaces: Arc::new(RwLock::new(HashMap::new())),
            notify: Arc::new(Notify::new()),
            observed_peers: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn observed_peer_addrs(&self) -> Vec<(String, SocketAddr)> {
        let guard = self.observed_peers.read().await;
        guard.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    pub async fn register_space(
        &self,
        space: Space,
        capabilities: Vec<SpaceCapability>,
        space_db: Option<Arc<Mutex<KronisDb>>>,
    ) {
        let mut guard = self.spaces.write().await;
        guard.insert(
            space.id.clone(),
            SpaceRegistration {
                space,
                capabilities,
                db: space_db,
            },
        );
    }

    pub async fn grant_capability(&self, capability: SpaceCapability) -> bool {
        let mut guard = self.spaces.write().await;
        if let Some(reg) = guard.get_mut(&capability.space_id) {
            reg.capabilities.push(capability);
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone)]
pub struct SyncPullResult {
    pub applied_changes: usize,
    pub max_db_version: i64,
    pub peer_pubkey: String,
}

/// Writes a length-prefixed (`[4-byte BE u32 len][UTF-8 JSON]`) `SyncMsg` frame.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, msg: &SyncMsg) -> Result<()> {
    let payload = serde_json::to_vec(msg)?;
    if payload.is_empty() || payload.len() > MAX_SYNC_FRAME_BYTES {
        return Err(SyncError::Protocol(format!(
            "outbound frame size {} exceeds limit",
            payload.len()
        )));
    }
    let len_u32 = u32::try_from(payload.len())
        .map_err(|_| SyncError::Protocol("outbound frame exceeds u32 length".into()))?;
    writer.write_all(&len_u32.to_be_bytes()).await?;
    writer.write_all(&payload).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads a length-prefixed (`[4-byte BE u32 len][UTF-8 JSON]`) `SyncMsg` frame bounded by `max_bytes`.
pub async fn read_frame_capped<R: AsyncRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<SyncMsg> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_bytes {
        return Err(SyncError::Protocol(format!("invalid frame length: {len}")));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    let msg: SyncMsg = serde_json::from_slice(&buf)?;
    Ok(msg)
}

/// Reads a length-prefixed (`[4-byte BE u32 len][UTF-8 JSON]`) `SyncMsg` frame using `read_exact`.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<SyncMsg> {
    read_frame_capped(reader, MAX_SYNC_FRAME_BYTES).await
}

fn verify_challenge_response(
    expected_nonce: &str,
    nonce: &str,
    signature_hex: &str,
    verifying_key_hex: &str,
) -> Result<String> {
    if nonce != expected_nonce {
        return Err(SyncError::Crypto("challenge nonce mismatch".into()));
    }
    let vk = parse_verifying_key_hex(verifying_key_hex)?;
    let sig = parse_signature_hex(signature_hex)?;
    vk.verify(expected_nonce.as_bytes(), &sig)
        .map_err(|e| SyncError::Crypto(format!("challenge signature failed: {e}")))?;
    Ok(verifying_key_hex.to_string())
}

fn sign_challenge(signing_key: &SigningKey, nonce: &str) -> SyncMsg {
    let sig: Signature = signing_key.sign(nonce.as_bytes());
    SyncMsg::ChallengeResponse {
        nonce: nonce.to_string(),
        signature: hex::encode(sig.to_bytes()),
        verifying_key: pubkey_hex(&signing_key.verifying_key()),
    }
}

pub async fn handle_sync_connection(
    mut stream: TcpStream,
    state: &SyncServerState,
) -> Result<()> {
    // Step 1: Respond to client's challenge so client authenticates this server.
    let first = read_frame_capped(&mut stream, MAX_PREAUTH_FRAME_BYTES).await?;
    let client_nonce = match first {
        SyncMsg::Challenge { nonce } if !nonce.is_empty() && nonce.len() <= 128 => nonce,
        SyncMsg::Challenge { .. } => {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: "invalid Challenge nonce length".to_string(),
                },
            )
            .await;
            return Err(SyncError::Protocol("invalid Challenge nonce length".into()));
        }
        _ => {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: "expected Challenge".to_string(),
                },
            )
            .await;
            return Err(SyncError::Protocol("expected Challenge".into()));
        }
    };
    let server_resp = sign_challenge(&state.signing_key, &client_nonce);
    write_frame(&mut stream, &server_resp).await?;

    // Step 2: Challenge the client to verify its Ed25519 identity.
    let server_nonce = Uuid::new_v4().to_string();
    write_frame(
        &mut stream,
        &SyncMsg::Challenge {
            nonce: server_nonce.clone(),
        },
    )
    .await?;

    let client_resp = read_frame_capped(&mut stream, MAX_PREAUTH_FRAME_BYTES).await?;
    let authed_peer_pubkey = match client_resp {
        SyncMsg::ChallengeResponse {
            nonce,
            signature,
            verifying_key,
        } => match verify_challenge_response(&server_nonce, &nonce, &signature, &verifying_key) {
            Ok(pk) => pk,
            Err(err) => {
                let _ = write_frame(
                    &mut stream,
                    &SyncMsg::Error {
                        message: format!("authentication failed: {err}"),
                    },
                )
                .await;
                return Err(err);
            }
        },
        _ => {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: "expected ChallengeResponse".to_string(),
                },
            )
            .await;
            return Err(SyncError::Protocol("expected ChallengeResponse".into()));
        }
    };

    // Step 3: Receive SyncRequest / SyncPush and enforce Space authorization.
    let remote_ip = stream.peer_addr().ok().map(|a| a.ip());
    let req = read_frame(&mut stream).await?;
    let (
        space_id,
        since_db_version,
        peer_pubkey,
        incoming_changes,
        peer_node_count,
        peer_needs_repair,
        peer_listen_port,
    ) = match req {
        SyncMsg::SyncRequest {
            space,
            since_db_version,
            peer_pubkey,
            local_node_count,
            needs_full_repair,
            listen_port,
        } => (
            space,
            since_db_version,
            peer_pubkey,
            None,
            local_node_count,
            needs_full_repair,
            listen_port,
        ),
        SyncMsg::SyncPush {
            space,
            since_db_version,
            peer_pubkey,
            changes,
            local_node_count,
            needs_full_repair,
            listen_port,
        } => (
            space,
            since_db_version,
            peer_pubkey,
            Some(changes),
            local_node_count,
            needs_full_repair,
            listen_port,
        ),
        _ => {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: "expected SyncRequest or SyncPush".to_string(),
                },
            )
            .await;
            return Err(SyncError::Protocol(
                "expected SyncRequest or SyncPush".into(),
            ));
        }
    };

    if peer_pubkey != authed_peer_pubkey {
        let _ = write_frame(
            &mut stream,
            &SyncMsg::Error {
                message: "peer_pubkey does not match authenticated key".to_string(),
            },
        )
        .await;
        return Err(SyncError::Unauthorized(
            "peer_pubkey mismatch against authenticated session".into(),
        ));
    }

    let is_write = incoming_changes.is_some();
    let target_db = {
        let spaces_guard = state.spaces.read().await;
        let Some(reg) = spaces_guard.get(&space_id) else {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: format!("unknown space: {space_id}"),
                },
            )
            .await;
            return Err(SyncError::Unauthorized(format!("unknown space: {space_id}")));
        };

        let matching_cap = reg
            .capabilities
            .iter()
            .filter(|c| {
                c.grantee_pubkey_hex == peer_pubkey
                    && c.space_id == space_id
                    && c.expires_at_ms.map(|exp| exp > now_ms()).unwrap_or(true)
            })
            .max_by_key(|c| match c.role {
                CapabilityRole::Owner => 3u8,
                CapabilityRole::ReadWrite => 2u8,
                CapabilityRole::ReadOnly => 1u8,
            });

        if let Err(err) =
            authorize_peer_for_space(&reg.space, &peer_pubkey, matching_cap, now_ms())
        {
            let _ = write_frame(
                &mut stream,
                &SyncMsg::Error {
                    message: err.to_string(),
                },
            )
            .await;
            return Err(err);
        }

        let can_write = reg.space.owner_pubkey_hex == peer_pubkey
            || reg.space.member_pubkeys.iter().any(|k| k == &peer_pubkey)
            || matching_cap
                .map(|c| matches!(c.role, CapabilityRole::Owner | CapabilityRole::ReadWrite))
                .unwrap_or(false);
        if is_write && !can_write {
            let msg = format!("peer {peer_pubkey} has read-only access to {}", reg.space.id);
            let _ = write_frame(&mut stream, &SyncMsg::Error { message: msg.clone() }).await;
            return Err(SyncError::Unauthorized(msg));
        }

        reg.db.clone().unwrap_or_else(|| state.db.clone())
    };

    let mut peer_addr_updated = false;
    if let Some(ip) = remote_ip {
        let port = peer_listen_port.filter(|&p| p > 0).unwrap_or(DEFAULT_SYNC_PORT);
        let observed = SocketAddr::new(ip, port);
        let key = authed_peer_pubkey.trim().to_ascii_lowercase();
        let mut guard = state.observed_peers.write().await;
        if guard.get(&key).copied() != Some(observed) {
            guard.insert(key, observed);
            peer_addr_updated = true;
        }
    }

    let (changes, server_applied, effective_since) = {
        let mut db = target_db.lock().await;
        let applied = match incoming_changes {
            Some(ref inc) if !inc.is_empty() => db.apply_crr_changes(inc)?,
            _ => 0,
        };
        let cur_ver = db.db_version().unwrap_or(0);
        let server_node_count = db.count_active_nodes(&space_id).unwrap_or(0);
        let peer_looks_wiped = peer_needs_repair
            || peer_node_count
                .map(|cnt| server_node_count > 50 && cnt.saturating_mul(2) < server_node_count)
                .unwrap_or(false);
        let effective_since = if peer_looks_wiped || since_db_version > cur_ver {
            0
        } else {
            since_db_version
        };
        let out = if effective_since >= cur_ver {
            Vec::new()
        } else {
            db.extract_crr_changes(effective_since)?
        };
        (out, applied, effective_since)
    };
    if server_applied > 0 || peer_addr_updated {
        state.notify.notify_one();
    }
    let max_db_version = changes
        .iter()
        .map(|c| c.db_version)
        .max()
        .unwrap_or(effective_since);

    write_frame(
        &mut stream,
        &SyncMsg::SyncChanges {
            changes,
            max_db_version,
        },
    )
    .await?;

    Ok(())
}

/// Runs the length-framed authenticated CRR sync server loop.
pub async fn serve_sync(listener: TcpListener, state: SyncServerState) -> Result<()> {
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_SYNC_CONNS));
    loop {
        let (stream, _addr) = listener.accept().await?;
        let Ok(permit) = sem.clone().acquire_owned().await else {
            break;
        };
        let st = state.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                handle_sync_connection(stream, &st),
            )
            .await;
        });
    }
    Ok(())
}

async fn client_authenticate(
    stream: &mut TcpStream,
    signing_key: &SigningKey,
    expected_peer_pubkey: Option<&str>,
) -> Result<String> {
    let client_nonce = Uuid::new_v4().to_string();
    write_frame(
        stream,
        &SyncMsg::Challenge {
            nonce: client_nonce.clone(),
        },
    )
    .await?;

    let peer_pubkey = match read_frame(stream).await? {
        SyncMsg::ChallengeResponse {
            nonce,
            signature,
            verifying_key,
        } => {
            let pk =
                verify_challenge_response(&client_nonce, &nonce, &signature, &verifying_key)?;
            if let Some(expected) = expected_peer_pubkey
                && pk != expected {
                    return Err(SyncError::Unauthorized(
                        "server verifying key did not match expected peer".into(),
                    ));
                }
            pk
        }
        SyncMsg::Error { message } => return Err(SyncError::Unauthorized(message)),
        _ => {
            return Err(SyncError::Protocol(
                "expected server ChallengeResponse".into(),
            ))
        }
    };

    let server_nonce = match read_frame(stream).await? {
        SyncMsg::Challenge { nonce } => nonce,
        SyncMsg::Error { message } => return Err(SyncError::Unauthorized(message)),
        _ => return Err(SyncError::Protocol("expected server Challenge".into())),
    };
    let my_resp = sign_challenge(signing_key, &server_nonce);
    write_frame(stream, &my_resp).await?;

    Ok(peer_pubkey)
}

async fn finish_client_pull(
    stream: &mut TcpStream,
    db: &mut KronisDb,
    peer_pubkey: String,
) -> Result<SyncPullResult> {
    match read_frame(stream).await? {
        SyncMsg::SyncChanges {
            changes,
            max_db_version,
        } => {
            let applied_changes = if changes.is_empty() {
                0
            } else {
                db.apply_crr_changes(&changes)?
            };
            Ok(SyncPullResult {
                applied_changes,
                max_db_version,
                peer_pubkey,
            })
        }
        SyncMsg::Error { message } => Err(SyncError::Unauthorized(message)),
        _ => Err(SyncError::Protocol("expected SyncChanges".into())),
    }
}

/// Connects to a peer, performs mutual Ed25519 challenge-response authentication,
/// requests `cr-sqlite` changes for `space` since `since_db_version`, and applies them locally.
pub async fn pull_from_peer(
    addr: SocketAddr,
    space: &str,
    since_db_version: i64,
    signing_key: &SigningKey,
    db: &mut KronisDb,
    expected_peer_pubkey: Option<&str>,
) -> Result<SyncPullResult> {
    let mut stream = TcpStream::connect(addr).await?;
    let peer_pubkey = client_authenticate(&mut stream, signing_key, expected_peer_pubkey).await?;

    let my_pubkey = pubkey_hex(&signing_key.verifying_key());
    write_frame(
        &mut stream,
        &SyncMsg::SyncRequest {
            space: space.to_string(),
            since_db_version,
            peer_pubkey: my_pubkey,
            local_node_count: db.count_active_nodes(space).ok(),
            needs_full_repair: db.has_partial_ghost_nodes(space).unwrap_or(false),
            listen_port: Some(DEFAULT_SYNC_PORT),
        },
    )
    .await?;

    finish_client_pull(&mut stream, db, peer_pubkey).await
}

async fn send_push_over_network(
    addr: SocketAddr,
    space: &str,
    since_db_version: i64,
    signing_key: &SigningKey,
    local_changes: Vec<CrrChange>,
    expected_peer_pubkey: Option<&str>,
    local_node_count: Option<usize>,
    needs_full_repair: bool,
) -> Result<(String, Vec<CrrChange>, i64)> {
    let mut stream = TcpStream::connect(addr).await?;
    let peer_pubkey = client_authenticate(&mut stream, signing_key, expected_peer_pubkey).await?;

    let my_pubkey = pubkey_hex(&signing_key.verifying_key());
    write_frame(
        &mut stream,
        &SyncMsg::SyncPush {
            space: space.to_string(),
            since_db_version,
            peer_pubkey: my_pubkey,
            changes: local_changes,
            local_node_count,
            needs_full_repair,
            listen_port: Some(DEFAULT_SYNC_PORT),
        },
    )
    .await?;

    match read_frame(&mut stream).await? {
        SyncMsg::SyncChanges {
            changes,
            max_db_version,
        } => Ok((peer_pubkey, changes, max_db_version)),
        SyncMsg::Error { message } => Err(SyncError::Unauthorized(message)),
        _ => Err(SyncError::Protocol("expected SyncChanges".into())),
    }
}

/// Pushes local CRR deltas and pulls peer deltas over a single authenticated connection.
pub async fn sync_bidirectional(
    addr: SocketAddr,
    space: &str,
    since_db_version: i64,
    signing_key: &SigningKey,
    db: &mut KronisDb,
    expected_peer_pubkey: Option<&str>,
) -> Result<SyncPullResult> {
    let local_changes = db.extract_crr_changes(0)?;
    let local_node_count = db.count_active_nodes(space).ok();
    let needs_full_repair = db.has_partial_ghost_nodes(space).unwrap_or(false);
    let (peer_pubkey, changes, max_db_version) = send_push_over_network(
        addr,
        space,
        since_db_version,
        signing_key,
        local_changes,
        expected_peer_pubkey,
        local_node_count,
        needs_full_repair,
    )
    .await?;

    let applied_changes = if changes.is_empty() {
        0
    } else {
        db.apply_crr_changes(&changes)?
    };
    Ok(SyncPullResult {
        applied_changes,
        max_db_version,
        peer_pubkey,
    })
}

/// Deadlock-free bidirectional sync for shared async `KronisDb` handles:
/// never holds the DB mutex across network I/O.
pub async fn sync_bidirectional_shared(
    addr: SocketAddr,
    space: &str,
    since_db_version: i64,
    signing_key: &SigningKey,
    db: &Arc<Mutex<KronisDb>>,
    expected_peer_pubkey: Option<&str>,
) -> Result<SyncPullResult> {
    let (res, _) = sync_bidirectional_delta_shared(
        addr,
        space,
        since_db_version,
        0,
        signing_key,
        db,
        expected_peer_pubkey,
    )
    .await?;
    Ok(res)
}

/// Incremental deadlock-free bidirectional sync using both remote and local CRR watermarks.
/// Returns the pull result and the local `db_version` snapshot captured before network I/O.
pub async fn sync_bidirectional_delta_shared(
    addr: SocketAddr,
    space: &str,
    since_remote_db_version: i64,
    since_local_db_version: i64,
    signing_key: &SigningKey,
    db: &Arc<Mutex<KronisDb>>,
    expected_peer_pubkey: Option<&str>,
) -> Result<(SyncPullResult, i64)> {
    let (local_changes, local_ver_before, local_node_count, needs_full_repair) = {
        let guard = db.lock().await;
        let cur_ver = guard.db_version().unwrap_or(0);
        let node_count = guard.count_active_nodes(space).ok();
        let has_ghosts = guard.has_partial_ghost_nodes(space).unwrap_or(false);
        let effective_local_since = if has_ghosts || since_local_db_version > cur_ver {
            0
        } else {
            since_local_db_version
        };
        let changes = if cur_ver > effective_local_since {
            guard.extract_crr_changes(effective_local_since)?
        } else {
            Vec::new()
        };
        (changes, cur_ver, node_count, has_ghosts)
    };
    let effective_remote_since = if needs_full_repair {
        0
    } else {
        since_remote_db_version
    };
    let (peer_pubkey, changes, max_db_version) = send_push_over_network(
        addr,
        space,
        effective_remote_since,
        signing_key,
        local_changes,
        expected_peer_pubkey,
        local_node_count,
        needs_full_repair,
    )
    .await?;

    let applied_changes = if changes.is_empty() {
        0
    } else {
        let mut guard = db.lock().await;
        guard.apply_crr_changes(&changes)?
    };
    Ok((
        SyncPullResult {
            applied_changes,
            max_db_version,
            peer_pubkey,
        },
        local_ver_before,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::generate_signing_key;
    use crate::space::{CapabilityRole, SpaceKind};
    use kronis_core::types::new_uuid_v7;
    use kronis_core::Node;
    use serde_json::json;

    #[tokio::test]
    async fn large_payload_roundtrips_over_length_framed_stream() {
        let (mut client, mut server) = tokio::io::duplex(256 * 1024);
        let big_changes: Vec<CrrChange> = (0..500)
            .map(|i| CrrChange {
                table: "nodes".to_string(),
                pk: vec![1, 2, 3, 4],
                cid: "payload".to_string(),
                val: Some(json!({"idx": i, "blob": "x".repeat(256)})),
                col_version: 1,
                db_version: i + 1,
                site_id: vec![9; 16],
                cl: 1,
                seq: i,
            })
            .collect();
        let msg = SyncMsg::SyncChanges {
            changes: big_changes.clone(),
            max_db_version: 500,
        };
        let encoded_len = serde_json::to_vec(&msg).expect("encode").len();
        assert!(encoded_len > 65_536, "must exceed legacy 64 KiB buffer");

        let writer = tokio::spawn(async move {
            write_frame(&mut client, &msg).await.expect("write frame");
        });
        let received = read_frame(&mut server).await.expect("read frame");
        writer.await.expect("writer join");

        match received {
            SyncMsg::SyncChanges {
                changes,
                max_db_version,
            } => {
                assert_eq!(changes.len(), 500);
                assert_eq!(max_db_version, 500);
            }
            other => panic!("unexpected msg: {other:?}"),
        }
    }

    #[tokio::test]
    async fn two_kronis_dbs_sync_crr_deltas_and_reject_unauthorized_private_peer() {
        let owner_key = Arc::new(generate_signing_key());
        let owner_pk = pubkey_hex(&owner_key.verifying_key());
        let device2_key = generate_signing_key();
        let device2_pk = pubkey_hex(&device2_key.verifying_key());
        let intruder_key = generate_signing_key();

        let db_a = KronisDb::open_in_memory().expect("open A");
        assert!(
            db_a.is_crsqlite_loaded(),
            "crsqlite extension must load for integration test"
        );
        let mut db_b = KronisDb::open_in_memory().expect("open B");
        let mut db_intruder = KronisDb::open_in_memory().expect("open intruder");

        let node_id = new_uuid_v7();
        let node = Node {
            id: node_id.clone(),
            kind: "pathology.case".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 10_000,
            updated_at: 10_000,
            deleted: false,
            payload: json!({"title": "Papillary thyroid carcinoma", "exam_relevance": 5}),
        };
        db_a.upsert_node(&node).expect("upsert on A");

        let state = SyncServerState::new(owner_key.clone(), Arc::new(Mutex::new(db_a)));
        let cap = SpaceCapability::issue(
            "private",
            &owner_key,
            &device2_pk,
            CapabilityRole::ReadWrite,
            9_000,
            None,
        );
        state
            .register_space(
                Space {
                    id: "private".to_string(),
                    name: "Private".to_string(),
                    kind: SpaceKind::Private,
                    owner_user_hash: "dr42".to_string(),
                    owner_pubkey_hex: owner_pk.clone(),
                    member_pubkeys: vec![],
                },
                vec![cap],
                None,
            )
            .await;

        let server_state = state.clone();
        let server_db = state.db.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let server_handle = tokio::spawn(async move {
            let _ = serve_sync(listener, state).await;
        });

        // Unauthorized peer is rejected for private space
        let err = pull_from_peer(addr, "private", 0, &intruder_key, &mut db_intruder, None)
            .await
            .expect_err("intruder must be rejected");
        assert!(matches!(err, SyncError::Unauthorized(_)), "got {err:?}");
        assert!(db_intruder.get_node(&node_id).expect("query").is_none());
        assert!(server_state.observed_peer_addrs().await.is_empty());

        // Authorized peer syncs CRR deltas successfully
        let res = pull_from_peer(
            addr,
            "private",
            0,
            &device2_key,
            &mut db_b,
            Some(&owner_pk),
        )
        .await
        .expect("authorized sync");
        assert!(res.applied_changes > 0);
        assert!(res.max_db_version > 0);
        let observed = server_state.observed_peer_addrs().await;
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].0, device2_pk);
        assert_eq!(observed[0].1.port(), DEFAULT_SYNC_PORT);

        let synced = db_b.get_node(&node_id).expect("get on B").expect("synced");
        assert_eq!(synced.payload["title"], "Papillary thyroid carcinoma");

        // Incremental pull since max_db_version yields 0 new changes
        let res2 = pull_from_peer(
            addr,
            "private",
            res.max_db_version,
            &device2_key,
            &mut db_b,
            Some(&owner_pk),
        )
        .await
        .expect("incremental sync");
        assert_eq!(res2.applied_changes, 0);

        // Bidirectional sync pushes B's own node to A while pulling nothing new
        let mut local_on_b = Node {
            id: new_uuid_v7(),
            kind: "Observation".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 2_000,
            updated_at: 2_000,
            deleted: false,
            payload: serde_json::json!({ "body": "Slide deck B" }),
        };
        local_on_b.updated_at = 2_001;
        db_b.upsert_node(&local_on_b).expect("insert on B");

        let res3 = sync_bidirectional(
            addr,
            "private",
            res.max_db_version,
            &device2_key,
            &mut db_b,
            Some(&owner_pk),
        )
        .await
        .expect("bidirectional sync");
        let _ = res3;
        let mirrored_on_a = server_db
            .lock()
            .await
            .get_node(&local_on_b.id)
            .expect("get on A");
        assert!(mirrored_on_a.is_some());
        assert_eq!(mirrored_on_a.unwrap().payload["body"], "Slide deck B");

        // Incremental delta sync with shared cursor reports 0 changes when idle
        let db_b_shared = Arc::new(Mutex::new(db_b));
        let (delta_res, ver_before) = sync_bidirectional_delta_shared(
            addr,
            "private",
            res.max_db_version,
            0,
            &device2_key,
            &db_b_shared,
            Some(&owner_pk),
        )
        .await
        .expect("delta sync 1");
        assert_eq!(delta_res.applied_changes, 0);
        let (delta_res2, _) = sync_bidirectional_delta_shared(
            addr,
            "private",
            delta_res.max_db_version,
            ver_before,
            &device2_key,
            &db_b_shared,
            Some(&owner_pk),
        )
        .await
        .expect("delta sync 2 idle");
        assert_eq!(delta_res2.applied_changes, 0);

        server_handle.abort();
    }

    #[tokio::test]
    async fn wiped_peer_with_stale_cursor_and_ghost_row_auto_heals_full_history() {
        let owner_key = generate_signing_key();
        let phone_key = generate_signing_key();
        let owner_pk = pubkey_hex(&owner_key.verifying_key());
        let phone_pk = pubkey_hex(&phone_key.verifying_key());

        let db_server = KronisDb::open_in_memory().expect("open server");
        if !db_server.is_crsqlite_loaded() {
            panic!("expected crsqlite loaded");
        }
        // Populate 60 historical nodes on the healthy desktop peer (>50 threshold).
        for i in 0..60 {
            db_server
                .upsert_node(&Node {
                    id: format!("hist-{i:03}"),
                    kind: "TimeBlock".to_string(),
                    space: "private".to_string(),
                    owner: "dr42".to_string(),
                    created_at: 1_000 + i,
                    updated_at: 1_000 + i,
                    deleted: false,
                    payload: json!({ "activity_type": "coding", "idx": i }),
                })
                .expect("seed server");
        }
        let server_ver = db_server.db_version().expect("server ver");

        let state = SyncServerState::new(Arc::new(owner_key.clone()), Arc::new(Mutex::new(db_server)));
        let cap = SpaceCapability::issue(
            "private",
            &owner_key,
            &phone_pk,
            CapabilityRole::ReadWrite,
            9_000,
            None,
        );
        state
            .register_space(
                Space {
                    id: "private".to_string(),
                    name: "Private".to_string(),
                    kind: SpaceKind::Private,
                    owner_user_hash: "dr42".to_string(),
                    owner_pubkey_hex: owner_pk.clone(),
                    member_pubkeys: vec![],
                },
                vec![cap],
                None,
            )
            .await;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server_handle = tokio::spawn(async move {
            let _ = serve_sync(listener, state).await;
        });

        // Simulate a wiped phone DB that ONLY received a partial column update (ghost row)
        // and still holds a stale high `since_remote` cursor right below server_ver.
        let db_phone = KronisDb::open_in_memory().expect("open phone");
        db_phone
            .conn()
            .execute(
                "INSERT INTO nodes (id, kind, space, owner, created_at, updated_at, deleted, payload)
                 VALUES ('hist-059', '', 'private', '', 0, 9999, 0, '{\"partial\":true}')",
                [],
            )
            .expect("insert ghost");
        assert!(db_phone.has_partial_ghost_nodes("private").unwrap());
        let db_phone_shared = Arc::new(Mutex::new(db_phone));

        let (res, _) = sync_bidirectional_delta_shared(
            addr,
            "private",
            server_ver, // stale cursor claiming phone is already up to date!
            server_ver,
            &phone_key,
            &db_phone_shared,
            Some(&owner_pk),
        )
        .await
        .expect("self-healing sync");
        assert!(res.applied_changes > 0);

        let guard = db_phone_shared.lock().await;
        assert!(
            !guard.has_partial_ghost_nodes("private").unwrap(),
            "ghost row must be repaired by full resync"
        );
        assert_eq!(
            guard.count_active_nodes("private").unwrap(),
            60,
            "all 60 historical nodes must be restored"
        );
        let repaired = guard.get_node("hist-059").unwrap().expect("hist-059");
        assert_eq!(repaired.kind, "TimeBlock");
        assert_eq!(repaired.owner, "dr42");

        server_handle.abort();
    }
}
