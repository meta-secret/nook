//! Event object inventory and traversal of versioned children inside signed operations.
//!
//! An event's wire schema belongs to the signed body. Object revisions select Rust
//! payloads without replacing that schema, inventing missing fields or re-signing.

use crate::{
    CreationRpId, EncryptedSecretPayload, EpochMetadataState, EpochMetadataStateVersions,
    EpochVaultName, EpochVaultNameVersions, IdentityControlOperation, IdentityControlOperationV1,
    IdentityControlOperationVersions, IdentityEvent, IdentityEventBody, IdentityMemberKeys,
    IdentityMountTarget, IdentityMountTargetVersions, IdentityProvenance, MemberDevice,
    MemberDeviceVersions, VaultEvent, VaultEventBody, VaultOperation, VaultOperationV1,
    VaultOperationVersions,
};
use nook_app_common::{MigrationError, VersionFamily, Versioned, VersionedObject};
use nook_auth2::{DeviceSigningPublicKeyVersions, RecoveryStrengthVersions, SecretTypeVersions};

/// Only the latest revision can appear in the current writer inventory.
///
/// ```compile_fail,E0271
/// use nook_app_common::Versioned;
/// use nook_event_log::IdentityEventV1;
/// let _ = IdentityEventV1::descriptor();
/// ```
///
/// Asking for the current payload of a V1 event returns the upgraded type.
///
/// ```compile_fail,E0308
/// use nook_app_common::{MigrationError, VersionFamily};
/// use nook_event_log::{IdentityEventV1, IdentityEventVersions};
/// fn stale(event: IdentityEventV1) -> Result<IdentityEventV1, MigrationError> {
///     IdentityEventVersions::V1(event).curr()
/// }
/// ```
pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<VersionedObject> {
        vec![
            VaultEvent::descriptor(),
            IdentityEvent::descriptor(),
            IdentityProvenance::descriptor(),
            CreationRpId::descriptor(),
            VaultOperation::descriptor(),
            EpochMetadataState::descriptor(),
            EpochVaultName::descriptor(),
            IdentityControlOperation::descriptor(),
            MemberDevice::descriptor(),
            IdentityMountTarget::descriptor(),
        ]
    }
}

impl EncryptedSecretPayload {
    fn curr(mut self) -> Result<Self, MigrationError> {
        self.secret_type = SecretTypeVersions::V1(self.secret_type).curr()?;
        Ok(self)
    }
}

impl VaultOperationV1 {
    pub(crate) fn migrate_children(self) -> Result<Self, MigrationError> {
        match self {
            Self::VaultImported {
                source_content_hash,
                secrets,
            } => Ok(Self::VaultImported {
                source_content_hash,
                secrets: secrets
                    .into_iter()
                    .map(EncryptedSecretPayload::curr)
                    .collect::<Result<_, _>>()?,
            }),
            Self::SecretCreated { secret } => Ok(Self::SecretCreated {
                secret: secret.curr()?,
            }),
            Self::SecretReplaced { old_id, new_secret } => Ok(Self::SecretReplaced {
                old_id,
                new_secret: new_secret.curr()?,
            }),
            Self::JoinRequested {
                device_id,
                encryption_public_key,
                signing_public_key,
                label,
            } => Ok(Self::JoinRequested {
                device_id,
                encryption_public_key,
                signing_public_key: DeviceSigningPublicKeyVersions::V1(signing_public_key)
                    .curr()?,
                label,
            }),
            Self::JoinApproved {
                device_id,
                encryption_public_key,
                signing_public_key,
                label,
                secrets_key_ciphertext,
                members_key_ciphertext,
            } => Ok(Self::JoinApproved {
                device_id,
                encryption_public_key,
                signing_public_key: DeviceSigningPublicKeyVersions::V1(signing_public_key)
                    .curr()?,
                label,
                secrets_key_ciphertext,
                members_key_ciphertext,
            }),
            Self::SentinelParticipantEnrolled {
                device_id,
                encryption_public_key,
                signing_public_key,
                label,
            } => Ok(Self::SentinelParticipantEnrolled {
                device_id,
                encryption_public_key,
                signing_public_key: DeviceSigningPublicKeyVersions::V1(signing_public_key)
                    .curr()?,
                label,
            }),
            Self::EpochCheckpoint {
                secrets,
                members_checkpoint_hash,
                rotated_meta_records,
                vault_name,
            } => Ok(Self::EpochCheckpoint {
                secrets: secrets
                    .into_iter()
                    .map(EncryptedSecretPayload::curr)
                    .collect::<Result<_, _>>()?,
                members_checkpoint_hash,
                rotated_meta_records: EpochMetadataStateVersions::V1(rotated_meta_records)
                    .curr()?,
                vault_name: EpochVaultNameVersions::V1(vault_name).curr()?,
            }),
            Self::SecretDeleted { .. }
            | Self::SecretConflictResolved { .. }
            | Self::SentinelSharesIssued { .. }
            | Self::JoinDenied { .. }
            | Self::MemberRenamed { .. }
            | Self::DeviceRevoked { .. }
            | Self::VaultCleared
            | Self::VaultNamed { .. } => Ok(self),
        }
    }
}

impl IdentityMemberKeys {
    fn curr(mut self) -> Result<Self, MigrationError> {
        self.signing_public_key =
            DeviceSigningPublicKeyVersions::V1(self.signing_public_key).curr()?;
        Ok(self)
    }
}

impl IdentityControlOperationV1 {
    pub(crate) fn migrate_children(self) -> Result<Self, MigrationError> {
        match self {
            Self::IdentityCreated { founder } => Ok(Self::IdentityCreated {
                founder: founder.curr()?,
            }),
            Self::MemberJoinRequested { member } => Ok(Self::MemberJoinRequested {
                member: member.curr()?,
            }),
            Self::MemberApproved {
                member,
                vault_deks,
                device,
            } => Ok(Self::MemberApproved {
                member: member.curr()?,
                vault_deks,
                device: MemberDeviceVersions::V1(device).curr()?,
            }),
            Self::MemberInvited { mut invite } => {
                invite.signing_public_key =
                    DeviceSigningPublicKeyVersions::V1(invite.signing_public_key).curr()?;
                Ok(Self::MemberInvited { invite })
            }
            Self::MemberJoinedByInvite {
                invite_id,
                member,
                invite_signature,
                vault_deks,
            } => Ok(Self::MemberJoinedByInvite {
                invite_id,
                member: member.curr()?,
                invite_signature,
                vault_deks,
            }),
            Self::RecoveryKeyAdded {
                member,
                sealed_secret,
                strength,
            } => Ok(Self::RecoveryKeyAdded {
                member: member.curr()?,
                sealed_secret,
                strength: RecoveryStrengthVersions::V1(strength).curr()?,
            }),
            Self::ProviderMounted { mut mount } => {
                mount.target = IdentityMountTargetVersions::V1(mount.target).curr()?;
                Ok(Self::ProviderMounted { mount })
            }
            Self::MemberJoinDenied { .. }
            | Self::MemberRevoked { .. }
            | Self::MemberRenamed { .. }
            | Self::VaultRegistered { .. }
            | Self::VaultDekGranted { .. }
            | Self::VaultRemoved { .. }
            | Self::ProviderUnmounted { .. }
            | Self::IdentityNamed { .. }
            | Self::IdentityPublicNameSet { .. } => Ok(self),
        }
    }
}

/// The signed vault schema fixes the key and operation codecs. Keep these
/// conversions separate from extensible children, which carry their own tags.
impl VaultEventBody {
    pub(crate) fn resolve_signed_fields(mut self) -> Result<Self, MigrationError> {
        self.actor_signing_public_key =
            DeviceSigningPublicKeyVersions::V1(self.actor_signing_public_key).curr()?;
        self.operations = self
            .operations
            .into_iter()
            .map(VaultOperationVersions::V1)
            .map(VersionFamily::curr)
            .collect::<Result<_, _>>()?;
        Ok(self)
    }
}

/// The signed identity schema fixes the key and operation codecs. Keep these
/// conversions separate from extensible children, which carry their own tags.
impl IdentityEventBody {
    pub(crate) fn resolve_signed_fields(mut self) -> Result<Self, MigrationError> {
        self.actor_signing_public_key =
            DeviceSigningPublicKeyVersions::V1(self.actor_signing_public_key).curr()?;
        self.operations = self
            .operations
            .into_iter()
            .map(IdentityControlOperationVersions::V1)
            .map(VersionFamily::curr)
            .collect::<Result<_, _>>()?;
        Ok(self)
    }
}
