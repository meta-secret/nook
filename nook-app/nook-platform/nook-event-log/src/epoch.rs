//! Cryptographic key epochs for device revocation and access changes.

use crate::canonical::EventId;
use crate::event::{VaultOperation, VaultOperationV2};

/// Identifies the epoch protecting private event payloads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyEpoch(pub EventId);

impl KeyEpoch {
    #[must_use]
    pub fn as_event_id(&self) -> &EventId {
        &self.0
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Why a new key epoch was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EpochRotationReason {
    Genesis,
    DeviceRevoked,
    AccessGrant,
    ConcurrentVaultMutation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpochTransition {
    Unchanged,
    Rotated(EpochRotationReason),
}

/// Rotation reasons of two concurrent event branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConcurrentEpochRotations {
    pub left: EpochRotationReason,
    pub right: EpochRotationReason,
}

impl From<EpochRotationReason> for &'static str {
    fn from(value: EpochRotationReason) -> Self {
        match value {
            EpochRotationReason::Genesis => "genesis",
            EpochRotationReason::DeviceRevoked => "device-revoked",
            EpochRotationReason::AccessGrant => "access-grant",
            EpochRotationReason::ConcurrentVaultMutation => "concurrent-vault-mutation",
        }
    }
}

/// Record of an epoch transition in the projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpochRecord {
    pub epoch: KeyEpoch,
    pub started_by: EventId,
    pub reason: EpochRotationReason,
}

/// Detect whether an operation starts a new key epoch.
impl From<&VaultOperationV2> for EpochTransition {
    fn from(operation: &VaultOperationV2) -> Self {
        match operation {
            VaultOperation::VaultImported { .. } => {
                EpochTransition::Rotated(EpochRotationReason::Genesis)
            }
            VaultOperation::DeviceRevoked { .. } => {
                EpochTransition::Rotated(EpochRotationReason::DeviceRevoked)
            }
            VaultOperation::EpochCheckpoint { .. }
            | VaultOperation::SecretCreated { .. }
            | VaultOperation::SecretDeleted { .. }
            | VaultOperation::SecretReplaced { .. }
            | VaultOperation::SecretConflictResolved { .. }
            | VaultOperation::JoinRequested { .. }
            | VaultOperation::JoinApproved { .. }
            | VaultOperation::SentinelParticipantEnrolled { .. }
            | VaultOperation::SentinelSharesIssued { .. }
            | VaultOperation::JoinDenied { .. }
            | VaultOperation::MemberRenamed { .. }
            | VaultOperation::VaultCleared
            | VaultOperation::VaultNamed { .. } => EpochTransition::Unchanged,
        }
    }
}

/// Genesis can never conflict with a concurrent rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpochOverlap {
    Compatible,
    SecurityConflict(ConcurrentEpochRotations),
}

impl From<ConcurrentEpochRotations> for EpochOverlap {
    fn from(request: ConcurrentEpochRotations) -> Self {
        use EpochRotationReason::{AccessGrant, ConcurrentVaultMutation, DeviceRevoked, Genesis};
        match (request.left, request.right) {
            (Genesis, Genesis | DeviceRevoked | AccessGrant | ConcurrentVaultMutation)
            | (DeviceRevoked | AccessGrant | ConcurrentVaultMutation, Genesis)
            | (AccessGrant | ConcurrentVaultMutation, AccessGrant | ConcurrentVaultMutation) => {
                Self::Compatible
            }
            (DeviceRevoked, DeviceRevoked | AccessGrant | ConcurrentVaultMutation)
            | (AccessGrant | ConcurrentVaultMutation, DeviceRevoked) => {
                Self::SecurityConflict(request)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_reasons_keep_their_public_names() -> serde_json::Result<()> {
        for reason in [
            EpochRotationReason::Genesis,
            EpochRotationReason::DeviceRevoked,
            EpochRotationReason::AccessGrant,
            EpochRotationReason::ConcurrentVaultMutation,
        ] {
            let value = serde_json::to_value(reason)?;
            assert_eq!(value, <&str>::from(reason));
            assert_eq!(
                serde_json::from_value::<EpochRotationReason>(value)?,
                reason
            );
        }
        assert!(serde_json::from_str::<EpochRotationReason>(r#""future""#).is_err());
        Ok(())
    }
    use crate::event;
    use crate::keyring_control::test_fixtures::Installation;

    #[test]
    fn genesis_and_revoke_rotations_do_not_conflict() {
        let pair = ConcurrentEpochRotations {
            left: EpochRotationReason::Genesis,
            right: EpochRotationReason::DeviceRevoked,
        };
        assert_eq!(EpochOverlap::from(pair), EpochOverlap::Compatible);
    }

    #[test]
    fn concurrent_access_grant_and_rotation_conflict() {
        let pair = ConcurrentEpochRotations {
            left: EpochRotationReason::AccessGrant,
            right: EpochRotationReason::DeviceRevoked,
        };
        assert_eq!(
            EpochOverlap::from(pair),
            EpochOverlap::SecurityConflict(pair)
        );
        let pair = ConcurrentEpochRotations {
            left: EpochRotationReason::AccessGrant,
            right: EpochRotationReason::AccessGrant,
        };
        assert_eq!(EpochOverlap::from(pair), EpochOverlap::Compatible);
        let pair = ConcurrentEpochRotations {
            left: EpochRotationReason::ConcurrentVaultMutation,
            right: EpochRotationReason::DeviceRevoked,
        };
        assert_eq!(
            EpochOverlap::from(pair),
            EpochOverlap::SecurityConflict(pair)
        );
    }

    #[test]
    fn operation_starts_epoch_maps_security_ops() -> anyhow::Result<()> {
        assert_eq!(
            EpochTransition::from(&VaultOperation::VaultImported {
                source_content_hash: nook_auth2::Sha256Hex::from_trusted("0".repeat(64)),
                secrets: Vec::new(),
            }),
            EpochTransition::Rotated(EpochRotationReason::Genesis)
        );
        assert_eq!(
            EpochTransition::from(&VaultOperation::DeviceRevoked {
                device_id: crate::AppId::parse("0123456789abcdef")?,
            }),
            EpochTransition::Rotated(EpochRotationReason::DeviceRevoked)
        );
        assert_eq!(
            EpochTransition::from(&VaultOperation::SecretCreated {
                secret: event::EncryptedSecretPayload {
                    id: crate::SecretId::from_vault_record("secret_epoch000001"),
                    secret_type: crate::SecretType::ApiKey,
                    ciphertext: crate::OpaqueCiphertext::from("c".to_owned()),
                    identity_fingerprint: crate::SecretFingerprint::from_trusted(
                        "test-identity".to_owned(),
                    ),
                    fingerprint: crate::SecretFingerprint::from_trusted("test-version".to_owned(),),
                },
            }),
            EpochTransition::Unchanged
        );
        assert_eq!(
            EpochTransition::from(&Installation::new()?.keys("Phone").sentinel_enrolment()),
            EpochTransition::Unchanged
        );
        assert_eq!(
            EpochTransition::from(&VaultOperation::SentinelSharesIssued { shares: Vec::new() }),
            EpochTransition::Unchanged
        );
        Ok(())
    }
}
