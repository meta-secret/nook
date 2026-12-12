//! Event object inventory and traversal of versioned children inside signed operations.
//!
//! An event's wire schema belongs to the signed body. Object revisions select Rust
//! payloads without replacing that schema, inventing missing fields or re-signing.

use crate::{
    CreationRpId, EncryptedSecretPayload, EpochMetadataState, EpochMetadataStateVersions,
    EpochVaultName, EpochVaultNameVersions, IdentityControlOperation, IdentityControlOperationV1,
    IdentityEvent, IdentityMemberKeys, IdentityMountTarget, IdentityMountTargetVersions,
    IdentityProvenance, MemberDevice, MemberDeviceVersions, VaultEvent, VaultOperation,
    VaultOperationV1,
};
use nook_app_common::{MigrationError, VersionFamily, Versioned, VersionedObject};
use nook_auth2::{DeviceSigningPublicKeyVersions, RecoveryStrengthVersions, SecretTypeVersions};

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
    fn into_current(mut self) -> Result<Self, MigrationError> {
        self.secret_type = SecretTypeVersions::V1(self.secret_type).into_current()?;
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
                    .map(EncryptedSecretPayload::into_current)
                    .collect::<Result<_, _>>()?,
            }),
            Self::SecretCreated { secret } => Ok(Self::SecretCreated {
                secret: secret.into_current()?,
            }),
            Self::SecretReplaced { old_id, new_secret } => Ok(Self::SecretReplaced {
                old_id,
                new_secret: new_secret.into_current()?,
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
                    .into_current()?,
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
                    .into_current()?,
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
                    .into_current()?,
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
                    .map(EncryptedSecretPayload::into_current)
                    .collect::<Result<_, _>>()?,
                members_checkpoint_hash,
                rotated_meta_records: EpochMetadataStateVersions::V1(rotated_meta_records)
                    .into_current()?,
                vault_name: EpochVaultNameVersions::V1(vault_name).into_current()?,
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
    fn into_current(mut self) -> Result<Self, MigrationError> {
        self.signing_public_key =
            DeviceSigningPublicKeyVersions::V1(self.signing_public_key).into_current()?;
        Ok(self)
    }
}

impl IdentityControlOperationV1 {
    pub(crate) fn migrate_children(self) -> Result<Self, MigrationError> {
        match self {
            Self::IdentityCreated { founder } => Ok(Self::IdentityCreated {
                founder: founder.into_current()?,
            }),
            Self::MemberJoinRequested { member } => Ok(Self::MemberJoinRequested {
                member: member.into_current()?,
            }),
            Self::MemberApproved {
                member,
                vault_deks,
                device,
            } => Ok(Self::MemberApproved {
                member: member.into_current()?,
                vault_deks,
                device: MemberDeviceVersions::V1(device).into_current()?,
            }),
            Self::MemberInvited { mut invite } => {
                invite.signing_public_key =
                    DeviceSigningPublicKeyVersions::V1(invite.signing_public_key).into_current()?;
                Ok(Self::MemberInvited { invite })
            }
            Self::MemberJoinedByInvite {
                invite_id,
                member,
                invite_signature,
                vault_deks,
            } => Ok(Self::MemberJoinedByInvite {
                invite_id,
                member: member.into_current()?,
                invite_signature,
                vault_deks,
            }),
            Self::RecoveryKeyAdded {
                member,
                sealed_secret,
                strength,
            } => Ok(Self::RecoveryKeyAdded {
                member: member.into_current()?,
                sealed_secret,
                strength: RecoveryStrengthVersions::V1(strength).into_current()?,
            }),
            Self::ProviderMounted { mut mount } => {
                mount.target = IdentityMountTargetVersions::V1(mount.target).into_current()?;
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
