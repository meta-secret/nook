//! Multi-device vault membership and auth envelope errors.

use super::age_crypto::AgeCryptoError;
use super::validation::ValidationError;
use super::vault_crypto::VaultCryptoError;
use super::{
    CompressedPayloadError, DeviceIdentityFailure, JsonInputError, PayloadWriteError,
    SentinelPayloadError, SentinelShareError, SentinelSignatureError, SentinelThresholdError,
};
use crate::{KeyringId, SentinelParticipantCount, SentinelShareCount, SentinelThreshold};
use std::num::TryFromIntError;
use thiserror::Error;

pub type MultiDeviceResult<T> = Result<T, MultiDeviceError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(MultiDeviceErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(
    doc = "Why a keyring or device membership operation failed, without its identifiers."
)]
pub enum MultiDeviceError {
    #[error("Failed to generate key: {0}")]
    GenerateKey(#[source] getrandom::Error),

    #[error("Failed to generate id: {0}")]
    GenerateId(#[source] getrandom::Error),

    #[error("Invalid recipient public key.")]
    InvalidRecipientPublicKey,

    #[error("Invalid auth envelope JSON")]
    AuthEnvelopeJson(#[source] JsonInputError),

    #[error("Auth envelope missing age-armored secrets_key or members_key.")]
    AuthEnvelopeMissingKeys,

    #[error("Invalid device identity: {0}")]
    InvalidDeviceIdentity(#[from] DeviceIdentityFailure),

    #[error("Keyring label is required.")]
    #[strum_discriminants(serde(rename = "identityLabelEmpty"))]
    KeyringLabelEmpty,

    #[error("Keyring directory contains a duplicate keyring id.")]
    #[strum_discriminants(serde(rename = "duplicateIdentity"))]
    DuplicateKeyring,

    #[error("Keyring {keyring_id} was not found.")]
    #[strum_discriminants(serde(rename = "identityNotFound"))]
    KeyringNotFound { keyring_id: KeyringId },

    #[error("App key must be explicitly enrolled before it can join this keyring.")]
    #[strum_discriminants(serde(rename = "identityEnrollmentRequired"))]
    KeyringEnrollmentRequired,

    #[error("This app key was retired by local device recovery.")]
    RetiredAppKey,

    #[error("Vault {store_id} is already associated with another keyring.")]
    DuplicateVaultOwnership { store_id: String },

    #[error("This app key was revoked from keyring {keyring_id}.")]
    #[strum_discriminants(serde(rename = "appKeyRevokedFromIdentity"))]
    AppKeyRevokedFromKeyring { keyring_id: String },

    #[error("This app key is not a member of keyring {keyring_id}.")]
    #[strum_discriminants(serde(rename = "appKeyNotIdentityMember"))]
    AppKeyNotKeyringMember { keyring_id: KeyringId },

    #[error("Keyring {keyring_id} is already in use; it keeps its name.")]
    #[strum_discriminants(serde(rename = "identityAlreadyInUse"))]
    KeyringAlreadyInUse { keyring_id: KeyringId },

    #[error("Keyring {keyring_id} lists a signer for this key that its passkey does not derive.")]
    PasskeySignerNotListed { keyring_id: String },

    #[error("Keyring {keyring_id} already exists on this installation.")]
    #[strum_discriminants(serde(rename = "replicatedIdentityAlreadyLocal"))]
    ReplicatedKeyringAlreadyLocal { keyring_id: KeyringId },

    #[error(
        "This key already belongs to keyring {keyring_id}; join another keyring with its own key."
    )]
    #[strum_discriminants(serde(rename = "appKeyBelongsToAnotherIdentity"))]
    AppKeyBelongsToAnotherKeyring { keyring_id: KeyringId },

    #[error("Vault DEK epoch is stale: expected {expected}, found {actual}.")]
    StaleVaultDekEpoch { expected: String, actual: String },

    #[error("App key {app_id} belongs to more than one local keyring.")]
    DuplicateAppKeyOwnership { app_id: String },

    #[error("Keyring directory selection does not match its contents.")]
    #[strum_discriminants(serde(rename = "invalidIdentitySelection"))]
    InvalidKeyringSelection,

    #[error("Keyring {keyring_id} changed while staged vault ownership was pending.")]
    #[strum_discriminants(serde(rename = "stagedIdentityConflict"))]
    StagedKeyringConflict { keyring_id: String },

    #[error("Provider credential is not age-encrypted.")]
    UnsealedProviderCredential(#[source] ValidationError),

    #[error("Invalid join request JSON")]
    JoinRequestJson(#[source] JsonInputError),

    #[error("Failed to serialize member entry")]
    MemberEntrySerialize(#[source] serde_json::Error),

    #[error("Invalid member entry JSON")]
    MemberEntryJson(#[source] JsonInputError),

    #[error("Member record key mismatch: expected {expected_key}, got {actual_key}")]
    MemberRecordKeyMismatch {
        expected_key: String,
        actual_key: String,
    },

    #[error("Invalid member id.")]
    InvalidMemberId,

    #[error("Device name must be 80 characters or fewer.")]
    DeviceNameTooLong,

    #[error("Add another device before removing this one.")]
    CannotRemoveLastAccess,

    #[error("Device not found.")]
    DeviceNotFound,

    #[error("Failed to serialize auth envelopes")]
    AuthEnvelopesSerialize(#[source] PayloadWriteError),

    #[error("Failed to serialize join request")]
    JoinRequestSerialize(#[source] serde_json::Error),

    #[error("No auth envelope found for device {device_id} (pk_id {pk_id})")]
    AuthEnvelopeNotFound { device_id: String, pk_id: String },

    #[error("No sentinel share found for device {device_id}.")]
    SentinelShareNotFound { device_id: String },

    #[error("Invalid sentinel threshold policy.")]
    InvalidSentinelThreshold(#[from] SentinelThresholdError),

    #[error("Invalid sentinel genesis session binding.")]
    InvalidSentinelGenesisSession,

    #[error("Invalid sentinel genesis participant response signature.")]
    InvalidSentinelGenesisSignature(#[source] SentinelSignatureError),

    #[error("Sentinel genesis participant already exists: {device_id}.")]
    DuplicateSentinelGenesisParticipant { device_id: crate::AppId },

    #[error("Sentinel genesis roster is full.")]
    SentinelGenesisRosterFull,

    #[error("Sentinel participant count exceeds the supported range.")]
    SentinelParticipantCountOverflow(#[source] TryFromIntError),

    #[error("Sentinel genesis needs {required} participants, but has {available}.")]
    SentinelGenesisIncomplete {
        required: SentinelParticipantCount,
        available: SentinelParticipantCount,
    },

    #[error("Sentinel genesis share delivery is not addressed to this device.")]
    SentinelGenesisDeliveryRecipientMismatch,

    #[error("Invalid sentinel genesis payload.")]
    InvalidSentinelGenesisPayload(#[source] SentinelPayloadError),

    #[error("Invalid compressed sealed payload.")]
    InvalidCompressedPayload(#[from] CompressedPayloadError),

    #[error(
        "Standalone Sentinel public-key announcements are rejected; participants must respond to an owner-issued invitation."
    )]
    StandaloneSentinelGenesisAnnouncementRejected,

    #[error("Invalid sentinel unlock session binding.")]
    InvalidSentinelUnlockSession,

    #[error("Invalid sentinel unlock signature.")]
    InvalidSentinelUnlockSignature(#[source] SentinelSignatureError),

    #[error("Invalid sentinel unlock payload.")]
    InvalidSentinelUnlockPayload(#[source] SentinelPayloadError),

    #[error("Sentinel unlock response already exists for device {device_id} or share index.")]
    DuplicateSentinelUnlockParticipant { device_id: String },

    #[error("Sentinel unlock session is not addressed to this requester identity.")]
    SentinelUnlockRecipientMismatch,

    #[error("Not enough sentinel shares: need {threshold}, got {available}.")]
    NotEnoughSentinelShares {
        threshold: SentinelThreshold,
        available: SentinelShareCount,
    },

    #[error("Invalid sentinel share record JSON")]
    SentinelShareJson(#[source] JsonInputError),

    #[error("Failed to serialize sentinel share record")]
    SentinelShareSerialize(#[source] serde_json::Error),

    #[error("Invalid sentinel share payload")]
    SentinelSharePayload(#[source] SentinelPayloadError),

    #[error("Invalid sentinel share encoding.")]
    InvalidSentinelShareEncoding(#[from] SentinelShareError),

    #[error(
        "Sentinel vault unlock requires an opened-share ceremony; per-device auth envelopes cannot unlock this vault."
    )]
    SentinelCeremonyRequired,

    #[error(
        "Sentinel participant revocation requires an atomic replacement and share-rotation ceremony."
    )]
    SentinelRevocationUnsupported,

    #[error("Failed to build member roster record.")]
    MemberRosterBuildFailed,

    #[error("Secret is missing required type metadata.")]
    MissingSecretType,

    #[error("{0}")]
    Validation(#[from] ValidationError),

    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),

    #[error("{0}")]
    Age(#[from] AgeCryptoError),
}

#[cfg(test)]
mod tests {
    use super::{MultiDeviceError, MultiDeviceErrorKind};
    use getrandom::Error as RandomError;
    use std::error::Error;

    #[test]
    fn key_and_id_generation_retain_the_random_source() {
        let source = RandomError::UNSUPPORTED;
        for (error, material) in [
            (MultiDeviceError::GenerateKey(source), "key"),
            (MultiDeviceError::GenerateId(source), "id"),
        ] {
            assert_eq!(
                error.to_string(),
                format!("Failed to generate {material}: {source}")
            );
            assert_eq!(
                error
                    .source()
                    .and_then(|cause| cause.downcast_ref::<RandomError>()),
                Some(&source)
            );
        }
    }

    #[test]
    fn keyring_rejections_keep_their_wire_labels() -> serde_json::Result<()> {
        for (kind, wire) in [
            (
                MultiDeviceErrorKind::DuplicateKeyring,
                r#""duplicateIdentity""#,
            ),
            (
                MultiDeviceErrorKind::KeyringNotFound,
                r#""identityNotFound""#,
            ),
            (
                MultiDeviceErrorKind::AppKeyNotKeyringMember,
                r#""appKeyNotIdentityMember""#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&kind)?, wire);
            assert_eq!(serde_json::from_str::<MultiDeviceErrorKind>(wire)?, kind);
        }
        Ok(())
    }
}
