//! The operation stays distinct from `IndexedDB` and structured-clone failures.
//! The exception can include a credential row or a filesystem handle.
use super::ProviderOperationError;
use crate::NookError;
use crate::storage::BrowserStoreFailure;
use nook_core::S3RequestFailure;

#[derive(Debug, thiserror::Error)]
pub enum ProviderStoreError {
    #[error("{operation}")]
    Transaction {
        operation: StoreOperation,
        #[source]
        source: BrowserStoreFailure,
    },
    #[error("Invalid S3 manifest segment in local storage")]
    Segment(#[source] S3RequestFailure),
    #[error("Invalid S3 manifest segment in local storage")]
    SegmentType,
}

impl From<ProviderStoreError> for NookError {
    fn from(error: ProviderStoreError) -> Self {
        Self::ProviderOperation(ProviderOperationError::Store(error))
    }
}

#[derive(Debug, strum::Display)]
pub enum StoreOperation {
    #[strum(serialize = "nook_auth {0}")]
    Auth(AuthOperation),
    #[strum(serialize = "Local folder {0}")]
    Folder(HandleOperation),
    #[strum(serialize = "Cloud history transaction failed")]
    History,
    #[strum(serialize = "S3 receipt transaction failed")]
    S3,
}

impl StoreOperation {
    pub(in crate::storage) fn failed(self, cause: impl Into<BrowserStoreFailure>) -> NookError {
        ProviderStoreError::Transaction {
            operation: self,
            source: cause.into(),
        }
        .into()
    }
}

#[derive(Debug, strum::Display)]
pub enum AuthOperation {
    #[strum(serialize = "build error")]
    Open,
    #[strum(serialize = "key error")]
    EncodeKey,
    #[strum(serialize = "get error")]
    Read,
    #[strum(serialize = "parse error")]
    Decode,
    #[strum(serialize = "transaction error")]
    Transaction,
    #[strum(serialize = "store error")]
    Store,
    #[strum(serialize = "transaction done error")]
    Finish,
    #[strum(serialize = "scoped delete transaction error")]
    RemoveTransaction,
    #[strum(serialize = "scoped delete store error")]
    RemoveStore,
    #[strum(serialize = "scoped delete key error")]
    RemoveKey,
    #[strum(serialize = "scoped delete error")]
    Remove,
    #[strum(serialize = "scoped delete completion error")]
    RemoveFinish,
    #[strum(serialize = "delete error")]
    DeleteDatabase,
    #[strum(serialize = "clear transaction error")]
    ClearTransaction,
    #[strum(serialize = "clear store error")]
    ClearStore,
    #[strum(serialize = "clear error")]
    Clear,
    #[strum(serialize = "clear completion error")]
    ClearFinish,
    #[strum(serialize = "save transaction error")]
    SaveTransaction,
    #[strum(serialize = "save store error")]
    SaveStore,
    #[strum(serialize = "presealed transaction error")]
    ImportTransaction,
    #[strum(serialize = "presealed store error")]
    ImportStore,
    #[strum(serialize = "save completion error")]
    SaveFinish,
    #[strum(serialize = "presealed completion error")]
    ImportFinish,
    #[strum(serialize = "serialize error")]
    Encode,
    #[strum(serialize = "put error")]
    Write,
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[strum(serialize = "fixture write failed")]
    FixtureWrite,
}

impl AuthOperation {
    pub(in crate::storage) fn failed(self, cause: impl Into<BrowserStoreFailure>) -> NookError {
        StoreOperation::Auth(self).failed(cause)
    }
}

#[derive(Debug, strum::Display)]
pub enum HandleOperation {
    #[strum(serialize = "IndexedDB build error")]
    Open,
    #[strum(serialize = "clear transaction error")]
    ClearTransaction,
    #[strum(serialize = "clear store error")]
    ClearStore,
    #[strum(serialize = "clear error")]
    Clear,
    #[strum(serialize = "clear completion error")]
    ClearFinish,
    #[strum(serialize = "transaction error")]
    Transaction,
    #[strum(serialize = "store error")]
    Store,
    #[strum(serialize = "handle put error")]
    Write,
    #[strum(serialize = "transaction done error")]
    Finish,
    #[strum(serialize = "handle get error")]
    Read,
    #[strum(serialize = "handle delete error")]
    Delete,
}

impl HandleOperation {
    pub(in crate::storage) fn failed(self, cause: rexie::Error) -> NookError {
        StoreOperation::Folder(self).failed(cause)
    }
}
