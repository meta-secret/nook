//! Safe evidence retained until the inspection boundary.
use crate::storage::BrowserStoreFailure;

#[derive(Debug, thiserror::Error)]
pub(super) enum InventoryError {
    #[error("Could not enumerate browser databases")]
    Enumeration,
    #[error("Could not enumerate browser databases")]
    EnumerationRejected,
    #[error("Database enumeration timed out")]
    EnumerationTimeout,
    #[error("The browser returned an invalid database list")]
    InvalidListing,
    #[error("A listed database has no readable name")]
    DatabaseName,
    #[error("Could not open the database for inspection")]
    Open(#[source] BrowserStoreFailure),
    #[error("Opening the database timed out")]
    OpenTimeout,
    #[error("The inspection task stopped before returning a result")]
    Interrupted(#[source] flume::RecvError),
    #[error("Could not inspect the database schema")]
    ReadSchema(#[source] BrowserStoreFailure),
    #[error("Unsupported database schema")]
    UnsupportedSchema,
    #[error("Could not start the read transaction")]
    StartTransaction(#[source] BrowserStoreFailure),
    #[error("Database inspection timed out")]
    ReadTimeout,
    #[error("Invalid generation state")]
    InvalidState,
    #[error("Invalid generation state")]
    DecodeState(#[source] Box<crate::NookError>),
    #[error("{primary}")]
    Rollback {
        #[source]
        primary: Box<Self>,
        abort: BrowserStoreFailure,
    },
    #[error("Could not open the database for inspection")]
    Upgrade {
        #[source]
        failure: BrowserStoreFailure,
        completion: BrowserStoreFailure,
    },
    #[error("Invalid generation locator")]
    InvalidLocator(#[source] nook_core::ValidationError),
    #[error("Invalid generation marker")]
    InvalidMarker,
    #[error("Invalid generation marker")]
    MarkerType,
    #[error("Could not create the inspection key range")]
    KeyRange(#[source] BrowserStoreFailure),
    #[error("Could not count stored records")]
    Count(#[source] BrowserStoreFailure),
    #[error("Could not read a stored record")]
    ReadRecord(#[source] BrowserStoreFailure),
    #[error("Could not finish the read transaction")]
    FinishTransaction(#[source] BrowserStoreFailure),
    #[error("The read transaction was aborted")]
    Aborted,
}
