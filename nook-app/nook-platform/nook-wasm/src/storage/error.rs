//! Local storage errors retain safe causes until the public failure projection.
use super::{
    BrowserStoreFailure, checked_event_write::EventWriteProvider, indexed_db::RecordContext,
};
use crate::NookError;
use nook_core::{
    DeviceAccessProfileTransitionError, DeviceAccessProviderLabelError, EngineFailure,
    EnginePrecondition, EventError, EventId, FormatFailure, JsonInputError, LocalStoreFailure,
    NookFailure, ValidationError, VaultFormatError, VaultGenerationMigrationError,
};
use std::{fmt, str::Utf8Error};
use thiserror::Error;

mod operation;
pub(super) use operation::StoreOperation;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("IndexedDB error: {operation}")]
    Browser {
        operation: StoreOperation,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("IndexedDB error: {0} decode error")]
    InvalidRecordType(RecordContext),
    #[error("{primary}")]
    Rollback {
        #[source]
        primary: Box<NookError>,
        abort: BrowserStoreFailure,
    },
    #[error("IndexedDB error: nook_db clear errors: {first}{}", AdditionalFailures(.additional))]
    Clear {
        #[source]
        first: Box<NookError>,
        additional: Vec<NookError>,
    },
    #[error("IndexedDB error: Could not erase every vault generation")]
    Erase {
        #[source]
        first: BrowserStoreFailure,
        additional: Vec<BrowserStoreFailure>,
    },
    #[error("IndexedDB error: Event index references missing event {0}.")]
    MissingIndexedEvent(EventId),
    #[error("IndexedDB error: Event index references missing event.")]
    InvalidMissingEvent(#[source] EventError),
    #[error("IndexedDB error: Event row is missing from the index.")]
    InvalidUnindexedRow(#[source] EventError),
    #[error("IndexedDB error: Unrecognized vault row")]
    VaultKey(#[source] VaultGenerationMigrationError),
    #[error("IndexedDB error: Vault generation could not be verified")]
    Migration(#[source] VaultGenerationMigrationError),
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationStore(#[source] strum::ParseError),
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationMarker(#[source] strum::ParseError),
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationSeal(#[source] ValidationError),
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationLocator,
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationListItem,
    #[error("IndexedDB error: Vault generation could not be verified")]
    GenerationKey,
    #[error("IndexedDB error: Vault generation could not be verified")]
    RetirementResult(#[source] flume::RecvError),
    #[error("{completion}")]
    Completion {
        #[source]
        primary: Box<NookError>,
        completion: Box<NookError>,
    },
    #[error("IndexedDB error: This browser cannot lock the local vault for migration")]
    RequestLock,
    #[error("IndexedDB error: This browser cannot lock the local vault for migration")]
    AcquireLock,
    #[error("IndexedDB error: This browser cannot lock the local vault for migration")]
    LockResult(#[source] flume::TryRecvError),
    #[error("IndexedDB error: Device access profile serialize error: {0}")]
    ProfileEncoding(#[source] serde_json::Error),
    #[error("IndexedDB error: Vault registry parse error")]
    RegistryDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Vault registry serialize error: {0}")]
    RegistryEncoding(#[source] serde_json::Error),
    #[error("IndexedDB error: Sentinel share catalog parse error: {0}")]
    SentinelDecode(#[source] JsonInputError),
    #[error("IndexedDB error: Sentinel share catalog serialize error: {0}")]
    SentinelEncoding(#[source] serde_json::Error),

    #[error("Database error: Vault is not registered on this device.")]
    UnregisteredId(#[source] ValidationError),
    #[error("Database error: errors.device_access.profile_version_incompatible")]
    InvalidProfile(#[source] nook_core::DeviceAccessProfileDecodeError),
    #[error("Database error: errors.device_access.profile_version_incompatible")]
    FutureProfile,
    #[error("Database error: Refusing to append unauthorized vault event: {0}")]
    AppendRejected(#[source] nook_core::EventQuarantineReason),
    #[error("Database error: Refusing to append vault event with unresolved parents: {0:?}")]
    AppendPending(nook_core::EventPendingReason),
    #[error("Database error: Refusing conflicting security epoch event: {0}")]
    EpochRejected(#[source] nook_core::EventQuarantineReason),
    #[error("Database error: Refusing security epoch event with unresolved parents: {0:?}")]
    EpochPending(nook_core::EventPendingReason),
    #[error("Database error: Invalid Sentinel delivery catalog")]
    InvalidSentinel(#[source] JsonInputError),
    #[error("Database error: {0}")]
    VaultDocument(#[source] VaultFormatError),
    #[error("Database error: {0}")]
    PairingState(#[source] nook_companion_core::ExtensionPairingStateError),
    #[error("Database error: {0}")]
    DeviceId(#[source] ValidationError),
    #[error("Database error: {0}")]
    ProviderLabel(#[source] DeviceAccessProviderLabelError),
    #[error("Database error: {0}")]
    PasskeyTransition(#[source] DeviceAccessProfileTransitionError),

    #[error("Serialization error: {provider} event parse: {source}")]
    ProviderEvent {
        provider: EventWriteProvider,
        #[source]
        source: EventError,
    },
    #[error("Serialization error: Invalid stored vault event")]
    StoredEvent(#[source] EventError),
    #[error("Serialization error: Invalid indexed event id: {0}")]
    IndexedEventId(#[source] EventError),
    #[error("Serialization error: {0}")]
    EventText(#[source] Utf8Error),

    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[error("Database error: fetch is unavailable")]
    FetchUnavailable,
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[error("Database error: fetch could not be replaced")]
    FetchReplacement,
    #[cfg(test)]
    #[error("Database error: Recovered passkey profile is missing")]
    RecoveredProfile(#[source] nook_core::PasskeyMetadataUnrecorded),
    #[cfg(test)]
    #[error("Database error: Passkey profile is missing")]
    PasskeyProfile(#[source] nook_core::PasskeyMetadataUnrecorded),
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[error("Database error: First passkey profile is missing")]
    FirstProfile(#[source] nook_core::PasskeyMetadataUnrecorded),
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[error("Database error: Invalid fixture text")]
    FixtureText(#[source] Utf8Error),
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[error("Database error: Invalid fixture index")]
    FixtureIndex(#[source] serde_json::Error),
}

impl From<&StorageError> for NookFailure {
    fn from(error: &StorageError) -> Self {
        use StorageError as Storage;
        let invariant = Self::Engine(EngineFailure::Precondition(
            EnginePrecondition::StateInvariant,
        ));
        match error {
            Storage::Rollback { primary, .. } => Self::from(primary.as_ref()),
            Storage::ProviderEvent { .. }
            | Storage::StoredEvent(_)
            | Storage::IndexedEventId(_)
            | Storage::EventText(_) => Self::Format(FormatFailure::Serialization),
            Storage::InvalidProfile(_)
            | Storage::FutureProfile
            | Storage::UnregisteredId(_)
            | Storage::AppendRejected(_)
            | Storage::AppendPending(_)
            | Storage::EpochRejected(_)
            | Storage::EpochPending(_)
            | Storage::DeviceId(_)
            | Storage::ProviderLabel(_)
            | Storage::PasskeyTransition(_)
            | Storage::PairingState(_)
            | Storage::VaultDocument(_)
            | Storage::InvalidSentinel(_) => invariant,
            #[cfg(test)]
            Storage::RecoveredProfile(_) | Storage::PasskeyProfile(_) => invariant,
            #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
            Storage::FetchUnavailable
            | Storage::FetchReplacement
            | Storage::FirstProfile(_)
            | Storage::FixtureText(_)
            | Storage::FixtureIndex(_) => invariant,
            Storage::Browser { .. }
            | Storage::InvalidRecordType(_)
            | Storage::MissingIndexedEvent(_)
            | Storage::InvalidMissingEvent(_)
            | Storage::InvalidUnindexedRow(_)
            | Storage::Clear { .. }
            | Storage::Erase { .. }
            | Storage::VaultKey(_)
            | Storage::Migration(_)
            | Storage::GenerationStore(_)
            | Storage::GenerationMarker(_)
            | Storage::GenerationSeal(_)
            | Storage::GenerationLocator
            | Storage::GenerationListItem
            | Storage::GenerationKey
            | Storage::RetirementResult(_)
            | Storage::Completion { .. }
            | Storage::RequestLock
            | Storage::AcquireLock
            | Storage::LockResult(_)
            | Storage::ProfileEncoding(_)
            | Storage::RegistryDecode(_)
            | Storage::RegistryEncoding(_)
            | Storage::SentinelDecode(_)
            | Storage::SentinelEncoding(_) => Self::LocalStore(LocalStoreFailure::Transaction),
        }
    }
}

// The standard source chain follows the first failure. Keep the rest in
// attempt order so clearing one broken store never prevents the next clear.
struct AdditionalFailures<'a>(&'a [NookError]);

impl fmt::Display for AdditionalFailures<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for error in self.0 {
            write!(formatter, "; {error}")?;
        }
        Ok(())
    }
}

impl StorageError {
    pub(super) fn cleared(errors: Vec<NookError>) -> Result<(), NookError> {
        let mut errors = errors.into_iter();
        match errors.next() {
            None => Ok(()),
            Some(first) => Err(Self::Clear {
                first: Box::new(first),
                additional: errors.collect(),
            }
            .into()),
        }
    }

    pub(super) fn erased(errors: Vec<BrowserStoreFailure>) -> Result<(), NookError> {
        let mut errors = errors.into_iter();
        match errors.next() {
            None => Ok(()),
            Some(first) => Err(Self::Erase {
                first,
                additional: errors.collect(),
            }
            .into()),
        }
    }
}

impl NookError {
    pub(super) fn rollback_failed(self, abort: BrowserStoreFailure) -> Self {
        Self::Storage(StorageError::Rollback {
            primary: Box::new(self),
            abort,
        })
    }

    /// Preserve the original operation and public failure if rollback fails too.
    pub(crate) async fn abort_transaction(self, transaction: rexie::Transaction) -> Self {
        match transaction.abort().await {
            Ok(()) => self,
            Err(abort) => self.rollback_failed(abort.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn transaction_preserves_native_driver_source_and_failure_projection() {
        let error = StoreOperation::Get.failed(rexie::Error::IdbError(idb::Error::InvalidKeyPath));
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::LocalStore(LocalStoreFailure::Transaction)
        );
        let mut cause = error.source();
        while let Some(source) = cause {
            if source.is::<idb::Error>() {
                break;
            }
            cause = source.source();
        }
        assert!(matches!(
            cause.and_then(|source| source.downcast_ref::<idb::Error>()),
            Some(idb::Error::InvalidKeyPath)
        ));
    }

    #[test]
    fn registry_preserves_syntax_but_not_an_untrusted_field() -> anyhow::Result<()> {
        use crate::storage::indexed_db::VaultRegistry;
        let Err(syntax) = VaultRegistry::try_from("{") else {
            anyhow::bail!("truncated registry accepted");
        };
        let mut cause = syntax.source();
        while let Some(source) = cause {
            if source.is::<serde_json::Error>() {
                break;
            }
            cause = source.source();
        }
        assert!(cause.is_some());
        let Err(input) = VaultRegistry::try_from(r#"{"private-canary":true}"#) else {
            anyhow::bail!("unknown registry field accepted");
        };
        let mut cause: &(dyn Error + 'static) = &input;
        loop {
            assert!(!format!("{cause:?} {cause}").contains("private-canary"));
            let Some(next) = cause.source() else { break };
            cause = next;
        }
        Ok(())
    }

    #[test]
    fn failed_rollback_keeps_primary_category_and_cleanup_cause() {
        let primary = NookError::Storage(StorageError::DeviceId(ValidationError::DeviceIdInvalid));
        let failure = NookFailure::from(&primary);
        let text = primary.to_string();
        let error = primary.rollback_failed(rexie::Error::TransactionAbortFailed.into());
        assert_eq!(NookFailure::from(&error), failure);
        assert_eq!(error.to_string(), text);
        assert!(matches!(
            error,
            NookError::Storage(StorageError::Rollback { abort, .. })
            if abort.source().and_then(Error::source).is_some_and(|source| source.is::<rexie::Error>())
        ));
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn browser_exception_objects_cannot_escape_through_the_source_chain() {
        let thrown = js_sys::JsString::from("private-canary");
        let error = StoreOperation::Get
            .failed(rexie::Error::IdbError(idb::Error::GetFailed(thrown.into())));
        let mut cause: &(dyn Error + 'static) = &error;
        loop {
            assert!(!format!("{cause:?} {cause}").contains("private-canary"));
            assert!(!cause.is::<idb::Error>());
            assert!(!cause.is::<rexie::Error>());
            let Some(next) = cause.source() else { break };
            cause = next;
        }
        assert_eq!(cause.to_string(), "failed to get a value");
    }
}
