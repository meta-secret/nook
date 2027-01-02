//! Retain native database errors only when they carry no browser data.
//! JS exception objects can expose record contents even through Debug.

use thiserror::Error;

#[derive(Debug, Error)]
#[error("{0}")]
pub struct BrowserStoreFailure(#[source] BrowserFailure);

#[derive(Debug, Error)]
enum BrowserFailure {
    #[error("{0}")]
    Transaction(#[source] rexie::Error),
    #[error("{0}")]
    Database(#[source] idb::Error),
    #[error("browser value conversion failed")]
    ValueConversion,
    #[error("browser database operation failed")]
    UnknownDriver,
    #[error("failed to add a value")]
    AddFailed,
    #[error("failed to clear object store")]
    ClearFailed,
    #[error("failed to get count of records")]
    CountFailed,
    #[error("failed to advance cursor")]
    CursorAdvanceFailed,
    #[error("failed to continue cursor")]
    CursorContinueFailed,
    #[error("failed to get cursor key")]
    CursorKeyNotFound,
    #[error("failed to get cursor primary key")]
    CursorPrimaryKeyNotFound,
    #[error("failed to get cursor value")]
    CursorValueNotFound,
    #[error("failed to delete a value")]
    DeleteFailed,
    #[error("DOM exception")]
    DomException,
    #[error("failed to get all values")]
    GetAllFailed,
    #[error("failed to get all keys")]
    GetAllKeysFailed,
    #[error("failed to get a value")]
    GetFailed,
    #[error("failed to get a key")]
    GetKeyFailed,
    #[error("failed to create new index")]
    IndexCreateFailed,
    #[error("failed to delete index")]
    IndexDeleteFailed,
    #[error("failed to delete indexed db")]
    IndexedDbDeleteFailed,
    #[error("indexed db not found")]
    IndexedDbNotFound,
    #[error("failed to open indexed db")]
    IndexedDbOpenFailed,
    #[error("failed to get index")]
    IndexNotFound,
    #[error("failed to get key path of an object store")]
    KeyPathNotFound,
    #[error("failed to get key range bound")]
    KeyRangeBoundNotFound,
    #[error("failed to create key range")]
    KeyRangeCreateFailed,
    #[error("failed to check if a value is included in key range")]
    KeyRangeIncludesFailed,
    #[error("failed to create new object store")]
    ObjectStoreCreateFailed,
    #[error("failed to delete object store")]
    ObjectStoreDeleteFailed,
    #[error("failed to get object store")]
    ObjectStoreNotFound,
    #[error("failed to open cursor")]
    OpenCursorFailed,
    #[error("failed to open key cursor")]
    OpenKeyCursorFailed,
    #[error("failed to get request error")]
    RequestErrorNotFound,
    #[error("failed to get request source")]
    RequestResultNotFound,
    #[error("failed to abort transaction")]
    TransactionAbortError,
    #[error("failed to commit transaction")]
    TransactionCommitError,
    #[error("failed to get transaction mode")]
    TransactionModeNotFound,
    #[error("failed to open new transaction")]
    TransactionOpenFailed,
    #[error("unexpected JS type")]
    UnexpectedJsType,
    #[error("failed to update a value")]
    UpdateFailed,
}

impl BrowserFailure {
    fn classify(source: &idb::Error) -> Option<Self> {
        use idb::Error as Idb;
        // Deliberately exhaustive so each new driver payload must be reviewed.
        Some(match source {
            Idb::AddFailed(..) => BrowserFailure::AddFailed,
            Idb::ClearFailed(..) => BrowserFailure::ClearFailed,
            Idb::CountFailed(..) => BrowserFailure::CountFailed,
            Idb::CursorAdvanceFailed(..) => BrowserFailure::CursorAdvanceFailed,
            Idb::CursorContinueFailed(..) => BrowserFailure::CursorContinueFailed,
            Idb::CursorKeyNotFound(..) => BrowserFailure::CursorKeyNotFound,
            Idb::CursorPrimaryKeyNotFound(..) => BrowserFailure::CursorPrimaryKeyNotFound,
            Idb::CursorValueNotFound(..) => BrowserFailure::CursorValueNotFound,
            Idb::DeleteFailed(..) => BrowserFailure::DeleteFailed,
            Idb::DomException(..) => BrowserFailure::DomException,
            Idb::GetAllFailed(..) => BrowserFailure::GetAllFailed,
            Idb::GetAllKeysFailed(..) => BrowserFailure::GetAllKeysFailed,
            Idb::GetFailed(..) => BrowserFailure::GetFailed,
            Idb::GetKeyFailed(..) => BrowserFailure::GetKeyFailed,
            Idb::IndexCreateFailed(..) => BrowserFailure::IndexCreateFailed,
            Idb::IndexDeleteFailed(..) => BrowserFailure::IndexDeleteFailed,
            Idb::IndexedDbDeleteFailed(..) => BrowserFailure::IndexedDbDeleteFailed,
            Idb::IndexedDbNotFound(..) => BrowserFailure::IndexedDbNotFound,
            Idb::IndexedDbOpenFailed(..) => BrowserFailure::IndexedDbOpenFailed,
            Idb::IndexNotFound(..) => BrowserFailure::IndexNotFound,
            Idb::KeyPathNotFound(..) => BrowserFailure::KeyPathNotFound,
            Idb::KeyRangeBoundNotFound(..) => BrowserFailure::KeyRangeBoundNotFound,
            Idb::KeyRangeCreateFailed(..) => BrowserFailure::KeyRangeCreateFailed,
            Idb::KeyRangeIncludesFailed(..) => BrowserFailure::KeyRangeIncludesFailed,
            Idb::ObjectStoreCreateFailed(..) => BrowserFailure::ObjectStoreCreateFailed,
            Idb::ObjectStoreDeleteFailed(..) => BrowserFailure::ObjectStoreDeleteFailed,
            Idb::ObjectStoreNotFound(..) => BrowserFailure::ObjectStoreNotFound,
            Idb::OpenCursorFailed(..) => BrowserFailure::OpenCursorFailed,
            Idb::OpenKeyCursorFailed(..) => BrowserFailure::OpenKeyCursorFailed,
            Idb::RequestErrorNotFound(..) => BrowserFailure::RequestErrorNotFound,
            Idb::RequestResultNotFound(..) => BrowserFailure::RequestResultNotFound,
            Idb::TransactionAbortError(..) => BrowserFailure::TransactionAbortError,
            Idb::TransactionCommitError(..) => BrowserFailure::TransactionCommitError,
            Idb::TransactionModeNotFound(..) => BrowserFailure::TransactionModeNotFound,
            Idb::TransactionOpenFailed(..) => BrowserFailure::TransactionOpenFailed,
            Idb::UnexpectedJsType(..) => BrowserFailure::UnexpectedJsType,
            Idb::UpdateFailed(..) => BrowserFailure::UpdateFailed,
            Idb::CursorFinished
            | Idb::DomExceptionNotFound
            | Idb::EventTargetNotFound
            | Idb::InvalidCursorDirection
            | Idb::InvalidKeyPath
            | Idb::InvalidReqeustReadyState
            | Idb::InvalidStorageType
            | Idb::InvalidTransactionMode
            | Idb::NumberConversionError
            | Idb::RequestSourceNotFound
            | Idb::OneshotChannelReceiveError
            | Idb::TransactionNotFound => return None,
        })
    }
}

impl From<idb::Error> for BrowserStoreFailure {
    fn from(source: idb::Error) -> Self {
        Self(match BrowserFailure::classify(&source) {
            Some(fact) => fact,
            None => BrowserFailure::Database(source),
        })
    }
}

impl From<rexie::Error> for BrowserStoreFailure {
    fn from(source: rexie::Error) -> Self {
        let fact = match &source {
            rexie::Error::IdbError(error) => BrowserFailure::classify(error),
            rexie::Error::TransactionAbortFailed | rexie::Error::TransactioncommitFailed => None,
            _ => Some(BrowserFailure::UnknownDriver),
        };
        Self(match fact {
            Some(fact) => fact,
            None => BrowserFailure::Transaction(source),
        })
    }
}

impl From<serde_wasm_bindgen::Error> for BrowserStoreFailure {
    fn from(_: serde_wasm_bindgen::Error) -> Self {
        // This error consists solely of a JS exception.
        Self(BrowserFailure::ValueConversion)
    }
}
