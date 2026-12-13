use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use serde::{Deserialize, Serialize};

use crate::error::{Result, SyncError};
use crate::identity::{parse_signature_hex, parse_verifying_key_hex, pubkey_hex};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpaceKind {
    Private,
    SharedHousehold,
    SharedLab,
    SharedCohort,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Person {
    pub user_hash: String,
    pub handle: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub device_id: String,
    pub owner_user_hash: String,
    pub device_kind: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub kind: SpaceKind,
    pub owner_user_hash: String,
    pub owner_pubkey_hex: String,
    #[serde(default)]
    pub member_pubkeys: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityRole {
    Owner,
    ReadWrite,
    ReadOnly,
}

impl CapabilityRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            CapabilityRole::Owner => "owner",
            CapabilityRole::ReadWrite => "read_write",
            CapabilityRole::ReadOnly => "read_only",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpaceCapability {
    pub space_id: String,
    pub grantor_pubkey_hex: String,
    pub grantee_pubkey_hex: String,
    pub role: CapabilityRole,
    pub issued_at_ms: i64,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    pub signature_hex: String,
}

impl SpaceCapability {
    fn canonical_payload(
        space_id: &str,
        grantor_pubkey_hex: &str,
        grantee_pubkey_hex: &str,
        role: CapabilityRole,
        issued_at_ms: i64,
        expires_at_ms: Option<i64>,
    ) -> String {
        let exp = expires_at_ms
            .map(|v| v.to_string())
            .unwrap_or_else(|| "none".to_string());
        format!(
            "kronis-space-cap:v1:{}:{}:{}:{}:{}:{}",
            space_id,
            grantor_pubkey_hex,
            grantee_pubkey_hex,
            role.as_str(),
            issued_at_ms,
            exp
        )
    }

    /// Issues and signs a `SpaceCapability` granting `grantee_pubkey_hex` access to `space_id`.
    pub fn issue(
        space_id: &str,
        grantor_key: &SigningKey,
        grantee_pubkey_hex: &str,
        role: CapabilityRole,
        issued_at_ms: i64,
        expires_at_ms: Option<i64>,
    ) -> Self {
        let grantor_hex = pubkey_hex(&grantor_key.verifying_key());
        let msg = Self::canonical_payload(
            space_id,
            &grantor_hex,
            grantee_pubkey_hex,
            role,
            issued_at_ms,
            expires_at_ms,
        );
        let sig: Signature = grantor_key.sign(msg.as_bytes());
        Self {
            space_id: space_id.to_string(),
            grantor_pubkey_hex: grantor_hex,
            grantee_pubkey_hex: grantee_pubkey_hex.to_string(),
            role,
            issued_at_ms,
            expires_at_ms,
            signature_hex: hex::encode(sig.to_bytes()),
        }
    }

    /// Verifies the Ed25519 signature and expiration timestamp of this capability.
    pub fn verify(&self, now_ms: i64) -> Result<()> {
        if let Some(exp) = self.expires_at_ms
            && now_ms > exp {
                return Err(SyncError::Unauthorized("space capability expired".into()));
            }
        let vk = parse_verifying_key_hex(&self.grantor_pubkey_hex)?;
        let sig = parse_signature_hex(&self.signature_hex)?;
        let msg = Self::canonical_payload(
            &self.space_id,
            &self.grantor_pubkey_hex,
            &self.grantee_pubkey_hex,
            self.role,
            self.issued_at_ms,
            self.expires_at_ms,
        );
        vk.verify(msg.as_bytes(), &sig).map_err(|e| {
            SyncError::Unauthorized(format!("invalid space capability signature: {e}"))
        })
    }
}

/// Authorizes `peer_pubkey_hex` for `space` using owner identity, explicit `member_pubkeys`,
/// or a valid owner-signed `SpaceCapability`.
pub fn authorize_peer_for_space(
    space: &Space,
    peer_pubkey_hex: &str,
    capability: Option<&SpaceCapability>,
    now_ms: i64,
) -> Result<()> {
    if peer_pubkey_hex == space.owner_pubkey_hex {
        return Ok(());
    }

    if space.member_pubkeys.iter().any(|k| k == peer_pubkey_hex) {
        return Ok(());
    }

    if let Some(cap) = capability {
        if cap.space_id != space.id {
            return Err(SyncError::Unauthorized(
                "capability space_id does not match requested space".into(),
            ));
        }
        if cap.grantee_pubkey_hex != peer_pubkey_hex {
            return Err(SyncError::Unauthorized(
                "capability grantee does not match peer pubkey".into(),
            ));
        }
        if cap.grantor_pubkey_hex != space.owner_pubkey_hex {
            return Err(SyncError::Unauthorized(
                "capability was not signed by space owner".into(),
            ));
        }
        cap.verify(now_ms)?;
        return Ok(());
    }

    let kind_label = match space.kind {
        SpaceKind::Private => "private",
        SpaceKind::SharedHousehold => "shared_household",
        SpaceKind::SharedLab => "shared_lab",
        SpaceKind::SharedCohort => "shared_cohort",
    };
    Err(SyncError::Unauthorized(format!(
        "peer {peer_pubkey_hex} is not authorized for {kind_label} space {}",
        space.id
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::generate_signing_key;

    #[test]
    fn private_and_shared_space_authorization() {
        let owner_key = generate_signing_key();
        let owner_pk = pubkey_hex(&owner_key.verifying_key());
        let peer_key = generate_signing_key();
        let peer_pk = pubkey_hex(&peer_key.verifying_key());
        let stranger_key = generate_signing_key();
        let stranger_pk = pubkey_hex(&stranger_key.verifying_key());

        let private_space = Space {
            id: "private".to_string(),
            name: "Private".to_string(),
            kind: SpaceKind::Private,
            owner_user_hash: "u1".to_string(),
            owner_pubkey_hex: owner_pk.clone(),
            member_pubkeys: vec![],
        };

        assert!(authorize_peer_for_space(&private_space, &owner_pk, None, 1000).is_ok());
        assert!(authorize_peer_for_space(&private_space, &stranger_pk, None, 1000).is_err());

        let lab_space = Space {
            id: "lab-path".to_string(),
            name: "Pathology Lab".to_string(),
            kind: SpaceKind::SharedLab,
            owner_user_hash: "u1".to_string(),
            owner_pubkey_hex: owner_pk,
            member_pubkeys: vec![],
        };

        let mut cap = SpaceCapability::issue(
            "lab-path",
            &owner_key,
            &peer_pk,
            CapabilityRole::ReadWrite,
            1000,
            Some(2000),
        );
        assert!(authorize_peer_for_space(&lab_space, &peer_pk, Some(&cap), 1500).is_ok());
        assert!(authorize_peer_for_space(&lab_space, &peer_pk, Some(&cap), 2500).is_err());
        assert!(authorize_peer_for_space(&lab_space, &stranger_pk, Some(&cap), 1500).is_err());

        // Forged capability signed by stranger must fail
        cap.signature_hex = "00".repeat(64);
        assert!(authorize_peer_for_space(&lab_space, &peer_pk, Some(&cap), 1500).is_err());
    }
}
