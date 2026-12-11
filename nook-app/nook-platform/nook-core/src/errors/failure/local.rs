//! Failures inside this device: its local database, key material, value
//! encodings, vault rules, and the vault engine itself.
//!
//! Each domain failure keeps the exact variant of the error that raised it,
//! as that error's data-free kind.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::report::{FailureMessage, MessageKey};
use crate::{
    AgeCryptoErrorKind, DatabaseErrorKind, DeviceKeyProtectionErrorKind, EnrollmentErrorKind,
    EventErrorKind, MultiDeviceErrorKind, PasswordErrorKind, RecoveryPassphraseErrorKind,
    SecretPayloadErrorKind, SessionErrorKind, VaultCryptoErrorKind, VaultEpochErrorKind,
    VaultFormatErrorKind, VaultSyncErrorKind,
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
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum CryptoFailure {
    VaultCrypto(VaultCryptoErrorKind),
    Age(AgeCryptoErrorKind),
    DeviceKeyProtection(DeviceKeyProtectionErrorKind),
    RecoveryPassphrase(RecoveryPassphraseErrorKind),
}

/// A value could not be encoded or decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum FormatFailure {
    Encode,
    Decode,
    NotUtf8,
}

/// A vault, keyring, or event-log rule stopped the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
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
}

/// The vault engine itself could not run the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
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

impl EngineFailure {
    pub(super) fn message(self) -> FailureMessage {
        match self {
            Self::Trapped => {
                FailureMessage::Own(MessageKey::of(keys::ErrorsKey::EngineUnavailable))
            }
            Self::Precondition(EnginePrecondition::ManagerUninitialized) => {
                FailureMessage::Own(MessageKey::of(keys::ErrorsKey::ManagerUninitialized))
            }
            Self::Busy
            | Self::Input
            | Self::Output
            | Self::FailureUndecodable
            | Self::Precondition(
                EnginePrecondition::VaultStoreUninitialized
                | EnginePrecondition::VaultEventLogRequired
                | EnginePrecondition::JoinRequestNotFound
                | EnginePrecondition::ProtectedIdentityMissing
                | EnginePrecondition::NotKeyringMember
                | EnginePrecondition::IdentityLogMissing
                | EnginePrecondition::RecoveryApprovalRejected,
            ) => FailureMessage::Operation,
        }
    }
}

/// What an operation needed that did not exist yet.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum EnginePrecondition {
    ManagerUninitialized,
    VaultStoreUninitialized,
    VaultEventLogRequired,
    JoinRequestNotFound,
    ProtectedIdentityMissing,
    NotKeyringMember,
    IdentityLogMissing,
    RecoveryApprovalRejected,
}
