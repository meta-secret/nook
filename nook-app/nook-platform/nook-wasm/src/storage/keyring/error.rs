//! Typed failures for the keyring's local persistence boundary.
use crate::NookError;
use crate::storage::BrowserStoreFailure;
use nook_auth2::DirectoryEncodingError;
use nook_core::{
    EngineFailure, EnginePrecondition, EventError, FormatFailure, JsonInputError,
    LocalStoreFailure, MultiDeviceError, NookFailure, ValidationError,
    VaultGenerationMigrationError,
};
use std::str::Utf8Error;

/// Preserve the domain error behind each established keyring diagnostic.
/// The page receives only the original public failure category.
#[derive(Debug, thiserror::Error)]
pub enum KeyringOperationError {
    #[error("Database error: {0}")]
    Validation(#[source] ValidationError),
    #[error("Database error: {0}")]
    Membership(#[source] MultiDeviceError),
    #[error("Database error: {0}")]
    Signing(#[source] EventError),
    #[error("Database error: The selected applicant changed while checking this request.")]
    Applicant(#[source] MultiDeviceError),
    #[error("Database error: Local key store entry is absent from the directory.")]
    MissingDirectoryEntry,
    #[error("Database error: Local keyring app id is not a member of the keyring.")]
    AppOutsideKeyring,
    #[error("Serialization error: Keyring event bytes are not UTF-8: {0}")]
    LogText(#[source] Utf8Error),
    #[error("Serialization error: {0}")]
    GenesisText(#[source] Utf8Error),
    #[error("Serialization error: {0}")]
    IndexDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Keyring index references missing event.")]
    MissingIndexedEvent,
    #[error("IndexedDB error: {0}")]
    Store(#[source] KeyringStoreError),
    #[error("IndexedDB error: Keyring directory decode error: invalid record.")]
    DirectoryDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Keyring directory encode error: {0}")]
    DirectoryEncode(#[source] DirectoryEncodingError),
    #[error("IndexedDB error: Local key store decode error")]
    KeysDecode(#[source] VaultGenerationMigrationError),
    #[error("IndexedDB error: Local key store encode error: {0}")]
    KeysEncode(#[source] serde_json::Error),
    #[error("IndexedDB error: Retired app IDs decode error: {0}")]
    RetiredDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Retired app IDs encode error: {0}")]
    RetiredEncode(#[source] serde_json::Error),
    #[error("IndexedDB error: Pending Simple genesis decode error.")]
    GenesisDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Pending Simple genesis encode error.")]
    GenesisEncode(#[source] serde_json::Error),
    #[error("IndexedDB error: Keyring reconciliation marker decode error: invalid record.")]
    ReconciliationDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Keyring reconciliation marker encode error.")]
    ReconciliationEncode(#[source] serde_json::Error),
    #[error("IndexedDB error: Recovery cleanup decode error.")]
    CleanupDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Recovery cleanup encode error.")]
    CleanupEncode(#[source] serde_json::Error),
}

impl From<&KeyringOperationError> for NookFailure {
    fn from(error: &KeyringOperationError) -> Self {
        match error {
            KeyringOperationError::Validation(_)
            | KeyringOperationError::Membership(_)
            | KeyringOperationError::Signing(_)
            | KeyringOperationError::MissingDirectoryEntry
            | KeyringOperationError::AppOutsideKeyring
            | KeyringOperationError::Applicant(_) => Self::Engine(EngineFailure::Precondition(
                EnginePrecondition::StateInvariant,
            )),
            KeyringOperationError::LogText(_)
            | KeyringOperationError::GenesisText(_)
            | KeyringOperationError::IndexDecode(_) => Self::Format(FormatFailure::Serialization),
            KeyringOperationError::Store(_)
            | KeyringOperationError::MissingIndexedEvent
            | KeyringOperationError::DirectoryDecode(_)
            | KeyringOperationError::DirectoryEncode(_)
            | KeyringOperationError::KeysDecode(_)
            | KeyringOperationError::KeysEncode(_)
            | KeyringOperationError::RetiredDecode(_)
            | KeyringOperationError::RetiredEncode(_)
            | KeyringOperationError::GenesisDecode(_)
            | KeyringOperationError::GenesisEncode(_)
            | KeyringOperationError::ReconciliationDecode(_)
            | KeyringOperationError::ReconciliationEncode(_)
            | KeyringOperationError::CleanupDecode(_)
            | KeyringOperationError::CleanupEncode(_) => {
                Self::LocalStore(LocalStoreFailure::Transaction)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, strum::Display)]
pub enum ProtectionChange {
    #[strum(to_string = "Keyring setup")]
    Setup,
    #[strum(to_string = "Keyring creation")]
    Creation,
}

#[derive(Clone, Copy, Debug, strum::Display)]
pub enum RecoveryMarker {
    #[strum(to_string = "Pending Simple genesis")]
    Simple,
    #[strum(to_string = "Pending Sentinel genesis")]
    Sentinel,
}

/// Browser rejections can carry arbitrary objects. Only their classified
/// cause crosses this boundary, together with the exact failing operation.
#[derive(Debug, thiserror::Error)]
pub enum KeyringStoreError {
    #[error("Keyring update error: {0}")]
    DirectoryStart(#[source] BrowserStoreFailure),
    #[error("Keyring update key error: {0}")]
    DirectoryKey(#[source] BrowserStoreFailure),
    #[error("Keyring update read error: {0}")]
    DirectoryRead(#[source] BrowserStoreFailure),
    #[error("Keyring update value error: {0}")]
    DirectoryValue(#[source] BrowserStoreFailure),
    #[error("Keyring directory write error: {0}")]
    DirectoryWrite(#[source] BrowserStoreFailure),
    #[error("Keyring update store error: {0}")]
    DirectoryStore(#[source] BrowserStoreFailure),
    #[error("Keyring update completion error: {0}")]
    DirectoryCompletion(#[source] BrowserStoreFailure),

    #[error("{context} error: {source}")]
    ProtectionStart {
        context: ProtectionChange,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("{context} store error: {source}")]
    ProtectionStore {
        context: ProtectionChange,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("{context} completion error: {source}")]
    ProtectionCompletion {
        context: ProtectionChange,
        #[source]
        source: BrowserStoreFailure,
    },

    #[error("Retired app IDs key error: {0}")]
    RetiredKey(#[source] BrowserStoreFailure),
    #[error("Retired app IDs read error: {0}")]
    RetiredRead(#[source] BrowserStoreFailure),
    #[error("Retired app IDs value error: {0}")]
    RetiredValue(#[source] BrowserStoreFailure),
    #[error("Retired app IDs write error: {0}")]
    RetiredWrite(#[source] BrowserStoreFailure),

    #[error("Local key store value error: {0}")]
    KeysValue(#[source] BrowserStoreFailure),
    #[error("Local key store key error: {0}")]
    KeysKey(#[source] BrowserStoreFailure),
    #[error("Local key store write error: {0}")]
    KeysWrite(#[source] BrowserStoreFailure),
    #[error("Local key store verify error: {0}")]
    KeysVerify(#[source] BrowserStoreFailure),
    #[error("Local key store verify value error: {0}")]
    KeysVerifyValue(#[source] BrowserStoreFailure),
    #[error("Local key store load error: {0}")]
    KeysLoad(#[source] BrowserStoreFailure),
    #[error("Local key store load store error: {0}")]
    KeysStore(#[source] BrowserStoreFailure),
    #[error("Local key store load completion error: {0}")]
    KeysCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring switch error: {0}")]
    SwitchStart(#[source] BrowserStoreFailure),
    #[error("Keyring switch store error: {0}")]
    SwitchStore(#[source] BrowserStoreFailure),
    #[error("Keyring switch completion error: {0}")]
    SwitchCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring rebind error: {0}")]
    RebindStart(#[source] BrowserStoreFailure),
    #[error("Keyring rebind store error: {0}")]
    RebindStore(#[source] BrowserStoreFailure),
    #[error("Keyring rebind events store error: {0}")]
    RebindEvents(#[source] BrowserStoreFailure),
    #[error("Keyring rebind completion error: {0}")]
    RebindCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring add error: {0}")]
    AddStart(#[source] BrowserStoreFailure),
    #[error("Keyring add store error: {0}")]
    AddStore(#[source] BrowserStoreFailure),
    #[error("Keyring add events store error: {0}")]
    AddEvents(#[source] BrowserStoreFailure),
    #[error("Keyring add completion error: {0}")]
    AddCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring signing key load error: {0}")]
    SigningLoad(#[source] BrowserStoreFailure),
    #[error("Keyring signing key store error: {0}")]
    SigningStore(#[source] BrowserStoreFailure),
    #[error("Keyring signing key completion error: {0}")]
    SigningCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring projection transaction error: {0}")]
    ProjectionStart(#[source] BrowserStoreFailure),
    #[error("Keyring projection store error: {0}")]
    ProjectionStore(#[source] BrowserStoreFailure),
    #[error("Keyring projection completion error: {0}")]
    ProjectionCompletion(#[source] BrowserStoreFailure),

    #[error("Genesis cleanup error: {0}")]
    GenesisStart(#[source] BrowserStoreFailure),
    #[error("Genesis cleanup store error: {0}")]
    GenesisStore(#[source] BrowserStoreFailure),
    #[error("Genesis key error: {0}")]
    GenesisKey(#[source] BrowserStoreFailure),
    #[error("Genesis cleanup read error: {0}")]
    GenesisRead(#[source] BrowserStoreFailure),
    #[error("Genesis cleanup decode error: {0}")]
    GenesisDecode(#[source] BrowserStoreFailure),
    #[error("Genesis cleanup delete error: {0}")]
    GenesisDelete(#[source] BrowserStoreFailure),
    #[error("Genesis cleanup completion error: {0}")]
    GenesisCompletion(#[source] BrowserStoreFailure),

    #[error("Reconciliation cleanup error: {0}")]
    ReconciliationStart(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup store error: {0}")]
    ReconciliationStore(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup key error: {0}")]
    ReconciliationKey(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup read error: {0}")]
    ReconciliationRead(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup decode error: {0}")]
    ReconciliationDecode(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup delete error: {0}")]
    ReconciliationDelete(#[source] BrowserStoreFailure),
    #[error("Reconciliation cleanup completion error: {0}")]
    ReconciliationCompletion(#[source] BrowserStoreFailure),

    #[error("Keyring reset key enumeration error: {0}")]
    ResetEnumeration(#[source] BrowserStoreFailure),
    #[error("{context} key error: {source}")]
    MarkerKey {
        context: RecoveryMarker,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("Keyring reset error: {0}")]
    ResetStart(#[source] BrowserStoreFailure),
    #[error("Keyring reset store error: {0}")]
    ResetStore(#[source] BrowserStoreFailure),
    #[error("Keyring reset resume error: {0}")]
    ResetResume(#[source] BrowserStoreFailure),
    #[error("Keyring reset delete key error: {0}")]
    ResetDeleteKey(#[source] BrowserStoreFailure),
    #[error("Keyring reset delete error: {0}")]
    ResetDelete(#[source] BrowserStoreFailure),
    #[error("Keyring reset completion error: {0}")]
    ResetCompletion(#[source] BrowserStoreFailure),
    #[error("Keyring reset key error: {0}")]
    ResetKey(#[source] BrowserStoreFailure),
    #[error("Keyring reset read error: {0}")]
    ResetRead(#[source] BrowserStoreFailure),

    #[error("Recovery cleanup key error: {0}")]
    CleanupKey(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup value error: {0}")]
    CleanupValue(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup write error: {0}")]
    CleanupWrite(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup completion error: {0}")]
    CleanupCompletion(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup completion store error: {0}")]
    CleanupStore(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup delete key error: {0}")]
    CleanupDeleteKey(#[source] BrowserStoreFailure),
    #[error("Recovery cleanup delete error: {0}")]
    CleanupDelete(#[source] BrowserStoreFailure),

    #[error("Keyring event read error: {0}")]
    EventRead(#[source] BrowserStoreFailure),
    #[error("Keyring event decode error: {0}")]
    EventDecode(#[source] BrowserStoreFailure),
    #[error("Keyring event value error: {0}")]
    EventValue(#[source] BrowserStoreFailure),
    #[error("Keyring event write error: {0}")]
    EventWrite(#[source] BrowserStoreFailure),
    #[error("Keyring index read error: {0}")]
    IndexRead(#[source] BrowserStoreFailure),
    #[error("Keyring index decode error: {0}")]
    IndexDecode(#[source] BrowserStoreFailure),
    #[error("Transaction error: {0}")]
    LogStart(#[source] BrowserStoreFailure),
    #[error("Store error: {0}")]
    LogStore(#[source] BrowserStoreFailure),
    #[error("Transaction done error: {0}")]
    LogCompletion(#[source] BrowserStoreFailure),
    #[error("Keyring directory store error: {0}")]
    LogDirectoryStore(#[source] BrowserStoreFailure),
    #[error("Keyring index value error: {0}")]
    IndexValue(#[source] BrowserStoreFailure),
    #[error("Keyring index write error: {0}")]
    IndexWrite(#[source] BrowserStoreFailure),

    #[cfg(test)]
    #[error("Prepared test transaction error: {0}")]
    PreparedTestStart(#[source] BrowserStoreFailure),
    #[cfg(test)]
    #[error("Prepared test store error: {0}")]
    PreparedTestStore(#[source] BrowserStoreFailure),
    #[cfg(test)]
    #[error("Prepared test completion error: {0}")]
    PreparedTestCompletion(#[source] BrowserStoreFailure),

    #[cfg(test)]
    #[error("Marker test transaction error: {0}")]
    MarkerTestStart(#[source] BrowserStoreFailure),
    #[cfg(test)]
    #[error("Marker test store error: {0}")]
    MarkerTestStore(#[source] BrowserStoreFailure),
    #[cfg(test)]
    #[error("Marker test write error: {0}")]
    MarkerTestWrite(#[source] BrowserStoreFailure),
    #[cfg(test)]
    #[error("Marker test completion error: {0}")]
    MarkerTestCompletion(#[source] BrowserStoreFailure),

    #[cfg(all(test, target_arch = "wasm32"))]
    #[error("Fixture transaction error: {0}")]
    FixtureStart(#[source] BrowserStoreFailure),
    #[cfg(all(test, target_arch = "wasm32"))]
    #[error("Fixture store error: {0}")]
    FixtureStore(#[source] BrowserStoreFailure),
    #[error("Keyring log key error: {0}")]
    LogKey(#[source] BrowserStoreFailure),
    #[error("{context} invalid key")]
    MarkerRange {
        context: RecoveryMarker,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("{context} read error")]
    MarkerRead {
        context: RecoveryMarker,
        #[source]
        source: BrowserStoreFailure,
    },
    #[cfg(test)]
    #[error("{0}")]
    Fixture(#[source] BrowserStoreFailure),
}

impl From<KeyringStoreError> for NookError {
    fn from(error: KeyringStoreError) -> Self {
        Self::KeyringOperation(KeyringOperationError::Store(error))
    }
}
