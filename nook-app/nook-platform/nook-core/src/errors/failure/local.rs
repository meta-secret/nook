//! Failures inside this device: its local database, key material, value
//! encodings, vault rules, and the vault engine itself.
//!
//! Each domain failure keeps the exact variant of the error that raised it,
//! as that error's data-free kind.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::report::{FailureMessage, MessageKey};
use nook_auth2::PublicKeyringLabelErrorKind;
use nook_companion_core::{CompanionPairingErrorKind, LoginObservationErrorKind};

use crate::{
    AgeCryptoErrorKind, AuthenticatorEnrollmentErrorKind, DatabaseErrorKind,
    DeviceKeyProtectionErrorKind, EnrollmentErrorKind, EventErrorKind,
    KeyringAppInventoryErrorKind, MultiDeviceErrorKind, PasskeyDetailReadErrorKind,
    PasswordErrorKind, RecoveryPassphraseErrorKind, SecretHistoryErrorKind, SecretPayloadErrorKind,
    SessionErrorKind, VaultCryptoErrorKind, VaultEpochErrorKind, VaultFormatErrorKind,
    VaultHostPolicyErrorKind, VaultSyncErrorKind,
};

/// The step of a browser database (`IndexedDB`) operation that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum LocalStoreFailure {
    Open,
    Transaction,
    ObjectStore,
    Read,
    Write,
    Delete,
    Commit,
    Encode,
    Decode,
}

/// Encrypting, decrypting, or protecting key material failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum CryptoFailure {
    VaultCrypto(VaultCryptoErrorKind),
    Age(AgeCryptoErrorKind),
    DeviceKeyProtection(DeviceKeyProtectionErrorKind),
    RecoveryPassphrase(RecoveryPassphraseErrorKind),
    /// This app's protected key could not be used.
    AppProtection(AppProtectionFailure),
}

/// Why this app's protected key could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum AppProtectionFailure {
    /// The browser offers no protection for the app key.
    Unavailable,
    /// The protection belongs to another app.
    BindingMismatch,
    /// The passkey metadata no longer matches the protected app.
    PasskeyMetadataChanged,
}

/// A value could not be encoded or decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum FormatFailure {
    Encode,
    Decode,
    NotUtf8,
    /// A serde encoding or decoding failed; the raising site does not type
    /// its direction yet.
    Serialization,
}

/// A vault, keyring, or event-log rule stopped the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum VaultFailure {
    Event(EventErrorKind),
    MultiDevice(MultiDeviceErrorKind),
    Enrollment(EnrollmentErrorKind),
    SecretPayload(SecretPayloadErrorKind),
    Password(PasswordErrorKind),
    Database(DatabaseErrorKind),
    Session(SessionErrorKind),
    VaultSync(VaultSyncErrorKind),
    VaultEpoch(VaultEpochErrorKind),
    VaultFormat(VaultFormatErrorKind),
    /// A publisher advanced beyond the event graph this operation admitted.
    CloudInventoryConflict,
    /// Reviewed authenticator enrollment input was refused.
    AuthenticatorEnrollment(AuthenticatorEnrollmentErrorKind),
    /// The bundled authenticator issuer catalog did not load.
    AuthenticatorIssuerCatalog,
    /// A website value names no valid host.
    WebsiteHostInvalid,
    /// A keyring name was refused.
    KeyringLabel(PublicKeyringLabelErrorKind),
    /// A secret's history does not match the event log.
    SecretHistory(SecretHistoryErrorKind),
    /// A passkey's details could not be read.
    PasskeyDetail(PasskeyDetailReadErrorKind),
    /// A vault's app inventory could not be derived.
    #[serde(rename = "identityAppInventory")]
    KeyringAppInventory(KeyringAppInventoryErrorKind),
    /// A companion pairing was refused.
    CompanionPairing(CompanionPairingErrorKind),
    /// A vault URL was refused.
    VaultHost(VaultHostPolicyErrorKind),
    /// A login observation was refused.
    LoginObservation(LoginObservationErrorKind),
    /// Imported extension event-log evidence is inconsistent.
    ImportedExtensionEventLogInconsistent,
    /// An extension event log does not match the requested vault.
    ExtensionEventLogMismatch,
}

/// The vault engine itself could not run the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum EngineFailure {
    /// Another call held the engine.
    Busy,
    /// The engine trapped and cannot run anything until the page reloads.
    Trapped,
    /// An argument did not decode into the type the export takes.
    Input,
    /// A result did not encode for the host.
    Output,
    /// A thrown engine failure did not decode.
    FailureUndecodable,
    /// The engine was asked to run before what the operation needs existed.
    Precondition(EnginePrecondition),
}

impl From<EngineFailure> for FailureMessage {
    fn from(failure: EngineFailure) -> Self {
        match failure {
            EngineFailure::Trapped => {
                Self::Own(MessageKey::from(keys::ErrorsKey::EngineUnavailable))
            }
            EngineFailure::Precondition(EnginePrecondition::ManagerUninitialized) => {
                Self::Own(MessageKey::from(keys::ErrorsKey::ManagerUninitialized))
            }
            EngineFailure::Busy
            | EngineFailure::Input
            | EngineFailure::Output
            | EngineFailure::FailureUndecodable
            | EngineFailure::Precondition(
                EnginePrecondition::VaultStoreUninitialized
                | EnginePrecondition::VaultEventLogRequired
                | EnginePrecondition::VaultNotAtProvider
                | EnginePrecondition::JoinRequestNotFound
                | EnginePrecondition::ProtectedIdentityMissing
                | EnginePrecondition::NotKeyringMember
                | EnginePrecondition::KeyringLogMissing
                | EnginePrecondition::RecoveryApprovalRejected
                | EnginePrecondition::SentinelDeliveryNotPending
                | EnginePrecondition::SentinelGenesisInactive
                | EnginePrecondition::VaultLocked
                | EnginePrecondition::SecurityEpochUnauthorized
                | EnginePrecondition::CloudHistoryMissing
                | EnginePrecondition::StatusChannelClosed
                | EnginePrecondition::ExtensionGrantMismatch
                | EnginePrecondition::ExtensionGrantMissing
                | EnginePrecondition::ProviderCredentialUnencrypted
                | EnginePrecondition::AuthenticatorExpected
                | EnginePrecondition::LoginExpected
                | EnginePrecondition::LoginOriginMismatch
                | EnginePrecondition::PersonalGroupMismatch
                | EnginePrecondition::PersonalFieldMismatch
                | EnginePrecondition::StoredBirthDateInvalid
                | EnginePrecondition::KeyringEventNotApplied
                | EnginePrecondition::KeyringEventMissing
                | EnginePrecondition::KeyringEventMismatched
                | EnginePrecondition::VaultKeyNotGranted
                | EnginePrecondition::AppKeyMismatch
                | EnginePrecondition::KeyringEventInvalid
                | EnginePrecondition::RecoveryPassphraseMismatch
                | EnginePrecondition::RecoveryNotPending
                | EnginePrecondition::AlreadyEnrolled
                | EnginePrecondition::ProviderRequired
                | EnginePrecondition::PasskeyRequired
                | EnginePrecondition::VaultRecordMismatch
                | EnginePrecondition::EnrollmentPending
                | EnginePrecondition::EnrollmentRequired
                | EnginePrecondition::StateInvariant,
            ) => Self::Operation,
        }
    }
}

/// What an operation needed that did not exist yet.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum EnginePrecondition {
    #[serde(rename = "identityEventNotApplied")]
    KeyringEventNotApplied,
    #[serde(rename = "identityEventMissing")]
    KeyringEventMissing,
    #[serde(rename = "identityEventMismatched")]
    KeyringEventMismatched,
    VaultKeyNotGranted,
    AppKeyMismatch,
    #[serde(rename = "identityEventInvalid")]
    KeyringEventInvalid,
    RecoveryPassphraseMismatch,
    RecoveryNotPending,
    AlreadyEnrolled,
    ProviderRequired,
    PasskeyRequired,
    VaultRecordMismatch,
    EnrollmentPending,
    EnrollmentRequired,
    VaultLocked,
    SecurityEpochUnauthorized,
    CloudHistoryMissing,
    SentinelGenesisInactive,
    StatusChannelClosed,
    ExtensionGrantMismatch,
    ExtensionGrantMissing,
    ProviderCredentialUnencrypted,
    AuthenticatorExpected,
    LoginExpected,
    LoginOriginMismatch,
    PersonalGroupMismatch,
    PersonalFieldMismatch,
    StoredBirthDateInvalid,
    ManagerUninitialized,
    VaultStoreUninitialized,
    VaultEventLogRequired,
    VaultNotAtProvider,
    JoinRequestNotFound,
    ProtectedIdentityMissing,
    NotKeyringMember,
    #[serde(rename = "identityLogMissing")]
    KeyringLogMissing,
    RecoveryApprovalRejected,
    /// A Sentinel share delivery was completed while none awaits completion.
    SentinelDeliveryNotPending,
    /// The engine's state did not hold an invariant the operation checks;
    /// the raising site does not type which invariant yet.
    StateInvariant,
}
