//! Multi-device vault membership and auth envelope errors.

use super::age_crypto::AgeCryptoError;
use super::validation::ValidationError;
use super::vault_crypto::VaultCryptoError;
use crate::{SentinelParticipantCount, SentinelShareCount, SentinelThreshold};
use nook_app_common::MigrationError;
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
    #[error("Unsupported vault record migration")]
    RecordMigration(#[source] Box<MigrationError>),

    #[error("Failed to generate key: {0}")]
    GenerateKey(String),

    #[error("Failed to generate id: {0}")]
    GenerateId(String),

    #[error("Invalid recipient public key: {0}")]
    InvalidRecipientPublicKey(String),

    #[error("Invalid auth envelope JSON")]
    AuthEnvelopeJson(#[source] serde_json::Error),

    #[error("Auth envelope missing age-armored secrets_key or members_key.")]
    AuthEnvelopeMissingKeys,

    #[error("Invalid device identity: {0}")]
    InvalidDeviceIdentity(String),

    #[error("Identity label is required.")]
    IdentityLabelEmpty,

    #[error("Identity directory contains duplicate identity id {identity_id}.")]
    DuplicateIdentity { identity_id: String },

    #[error("Identity {identity_id} was not found.")]
    IdentityNotFound { identity_id: String },

    #[error("App key must be explicitly enrolled before it can join this identity.")]
    IdentityEnrollmentRequired,

    #[error("This app key was retired by local device recovery.")]
    RetiredAppKey,

    #[error("Vault {store_id} is already associated with another identity.")]
    DuplicateVaultOwnership { store_id: String },

    #[error("This app key was revoked from identity {identity_id}.")]
    AppKeyRevokedFromIdentity { identity_id: String },

    #[error("This app key is not a member of identity {identity_id}.")]
    AppKeyNotIdentityMember { identity_id: String },

    #[error("Identity {identity_id} is already in use; it keeps its name.")]
    IdentityAlreadyInUse { identity_id: String },

    #[error("Identity {identity_id} lists a signer for this key that its passkey does not derive.")]
    PasskeySignerNotListed { identity_id: String },

    #[error("Identity {identity_id} already exists on this installation.")]
    ReplicatedIdentityAlreadyLocal { identity_id: String },

    #[error(
        "This key already belongs to identity {identity_id}; join another identity with its own key."
    )]
    AppKeyBelongsToAnotherIdentity { identity_id: String },

    #[error("Vault DEK epoch is stale: expected {expected}, found {actual}.")]
    StaleVaultDekEpoch { expected: String, actual: String },

    #[error("App key {app_id} belongs to more than one local identity.")]
    DuplicateAppKeyOwnership { app_id: String },

    #[error("Identity directory selection does not match its contents.")]
    InvalidIdentitySelection,

    #[error("Identity {identity_id} changed while staged vault ownership was pending.")]
    StagedIdentityConflict { identity_id: String },

    #[error("Provider credential is not age-encrypted.")]
    UnsealedProviderCredential,

    #[error("Invalid join request JSON")]
    JoinRequestJson(#[source] serde_json::Error),

    #[error("Failed to serialize member entry")]
    MemberEntrySerialize(#[source] serde_json::Error),

    #[error("Invalid member entry JSON")]
    MemberEntryJson(#[source] serde_json::Error),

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
    AuthEnvelopesSerialize(#[source] serde_json::Error),

    #[error("Failed to serialize join request")]
    JoinRequestSerialize(#[source] serde_json::Error),

    #[error("No auth envelope found for device {device_id} (pk_id {pk_id})")]
    AuthEnvelopeNotFound { device_id: String, pk_id: String },

    #[error("No sentinel share found for device {device_id}.")]
    SentinelShareNotFound { device_id: String },

    #[error("Invalid sentinel threshold policy.")]
    InvalidSentinelThreshold,

    #[error("Invalid sentinel genesis session binding.")]
    InvalidSentinelGenesisSession,

    #[error("Invalid sentinel genesis participant response signature.")]
    InvalidSentinelGenesisSignature,

    #[error("Sentinel genesis participant already exists: {device_id}.")]
    DuplicateSentinelGenesisParticipant { device_id: String },

    #[error("Sentinel genesis roster is full.")]
    SentinelGenesisRosterFull,

    #[error("Sentinel participant count exceeds the supported range.")]
    SentinelParticipantCountOverflow,

    #[error("Sentinel genesis needs {required} participants, but has {available}.")]
    SentinelGenesisIncomplete {
        required: SentinelParticipantCount,
        available: SentinelParticipantCount,
    },

    #[error("Sentinel genesis share delivery is not addressed to this device.")]
    SentinelGenesisDeliveryRecipientMismatch,

    #[error("Invalid sentinel genesis payload.")]
    InvalidSentinelGenesisPayload,

    #[error("Invalid compressed sealed payload.")]
    InvalidCompressedPayload,

    #[error(
        "Standalone Sentinel public-key announcements are rejected; participants must respond to an owner-issued invitation."
    )]
    StandaloneSentinelGenesisAnnouncementRejected,

    #[error("Invalid sentinel unlock session binding.")]
    InvalidSentinelUnlockSession,

    #[error("Invalid sentinel unlock signature.")]
    InvalidSentinelUnlockSignature,

    #[error("Invalid sentinel unlock payload.")]
    InvalidSentinelUnlockPayload,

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
    SentinelShareJson(#[source] serde_json::Error),

    #[error("Failed to serialize sentinel share record")]
    SentinelShareSerialize(#[source] serde_json::Error),

    #[error("Invalid sentinel share payload")]
    SentinelSharePayload(#[source] serde_json::Error),

    #[error("Invalid sentinel share encoding.")]
    InvalidSentinelShareEncoding,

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

    #[error("Secret {key} is missing required type metadata.")]
    MissingSecretType { key: String },

    #[error(transparent)]
    Validation(#[from] ValidationError),

    #[error(transparent)]
    VaultCrypto(#[from] VaultCryptoError),

    #[error(transparent)]
    Age(#[from] AgeCryptoError),
}

impl From<MigrationError> for MultiDeviceError {
    fn from(error: MigrationError) -> Self {
        Self::RecordMigration(Box::new(error))
    }
}
