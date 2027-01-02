//! Fixed storage operation labels. Context is supplied by the adapter,
//! never derived from database names, keys or browser exceptions.
use super::{BrowserStoreFailure, StorageError};
use crate::NookError;
use crate::storage::{event_db::AppendOperation, indexed_db::RecordContext};
use nook_core::VaultGenerationStore;

#[derive(Debug, strum::Display)]
pub enum StoreOperation {
    #[cfg(test)]
    #[strum(to_string = "Failed to reset the fixture database")]
    ResetFixture,
    #[strum(to_string = "Outbox transaction error")]
    OutboxTransaction,
    #[strum(to_string = "Membership transaction error")]
    MembershipTransaction,
    #[strum(to_string = "Unable to read the vault event inventory.")]
    ReadInventory,
    #[strum(to_string = "Failed to seed encrypted catalog buckets.")]
    CatalogSeed,
    #[strum(to_string = "Vault generation storage operation failed")]
    GenerationStorage,
    #[strum(to_string = "Could not retire the vault generation")]
    GenerationRetire,
    #[strum(to_string = "Vault generation could not be verified")]
    GenerationVerify,
    #[strum(to_string = "Cannot open the vault database version")]
    CannotOpenTheVaultDatabaseVersion,
    #[strum(to_string = "Transaction error")]
    Transaction,
    #[strum(to_string = "Store error")]
    Store,
    #[strum(to_string = "Serialization error")]
    Serialization,
    #[strum(to_string = "Get error")]
    Get,
    #[strum(to_string = "Transaction done error")]
    TransactionDone,
    #[strum(to_string = "Stored string decode error")]
    StoredStringDecode,
    #[strum(to_string = "Stored string encode error")]
    StoredStringEncode,
    #[strum(to_string = "Put error")]
    Put,
    #[strum(to_string = "Delete error")]
    Delete,
    #[strum(to_string = "Event transaction error")]
    EventTransaction,
    #[strum(to_string = "Event transaction store error")]
    EventTransactionStore,
    #[strum(to_string = "Event transaction completion error")]
    EventTransactionCompletion,
    #[strum(to_string = "Event index key error")]
    EventIndexKey,
    #[strum(to_string = "Event index read error")]
    EventIndexRead,
    #[strum(to_string = "Event index decode error")]
    EventIndexDecode,
    #[strum(to_string = "Event key error")]
    EventKey,
    #[strum(to_string = "Event value error")]
    EventValue,
    #[strum(to_string = "Event transaction write error")]
    EventTransactionWrite,
    #[strum(to_string = "Event index value error")]
    EventIndexValue,
    #[strum(to_string = "Event index write error")]
    EventIndexWrite,
    #[cfg(test)]
    #[strum(to_string = "Test transaction error")]
    TestTransaction,
    #[cfg(test)]
    #[strum(to_string = "Test transaction store error")]
    TestTransactionStore,
    #[cfg(test)]
    #[strum(to_string = "Test transaction completion error")]
    TestTransactionCompletion,
    #[strum(to_string = "Event cleanup scan error")]
    EventCleanupScan,
    #[strum(to_string = "Event cleanup key decode error")]
    EventCleanupKeyDecode,
    #[strum(to_string = "Event cleanup delete error")]
    EventCleanupDelete,
    #[strum(to_string = "Event cleanup error")]
    EventCleanup,
    #[strum(to_string = "Event cleanup store error")]
    EventCleanupStore,
    #[strum(to_string = "Event cleanup completion error")]
    EventCleanupCompletion,
    #[strum(to_string = "Event key scan error")]
    EventKeyScan,
    #[strum(to_string = "Event key decode error")]
    EventKeyDecode,
    #[strum(to_string = "Event read error")]
    EventRead,
    #[strum(to_string = "Event decode error")]
    EventDecode,
    #[strum(to_string = "Outbox key error")]
    OutboxKey,
    #[strum(to_string = "Invalid outbox text record")]
    InvalidOutboxTextRecord,
    #[strum(to_string = "Outbox text error")]
    OutboxText,
    #[strum(to_string = "Unable to encode inventory key.")]
    EncodeInventoryKey,
    #[strum(to_string = "Invalid event inventory range.")]
    InvalidEventInventoryRange,
    #[strum(to_string = "{0}")]
    Append(AppendOperation),
    #[strum(to_string = "{0} key error")]
    RecordKey(RecordContext),
    #[strum(to_string = "{0} read error")]
    RecordRead(RecordContext),
    #[strum(to_string = "{0} decode error")]
    RecordDecode(RecordContext),
    #[strum(to_string = "{0} encode error")]
    RecordEncode(RecordContext),
    #[strum(to_string = "{0} write error")]
    RecordWrite(RecordContext),
    #[strum(to_string = "Remote event key error")]
    RemoteEventKey,
    #[strum(to_string = "Remote event delete error")]
    RemoteEventDelete,
    #[strum(to_string = "nook_extension build error")]
    ExtensionBuild,
    #[strum(to_string = "nook_extension transaction error")]
    ExtensionTransaction,
    #[strum(to_string = "nook_extension store error")]
    ExtensionStore,
    #[strum(to_string = "nook_extension get keys error")]
    ExtensionGetKeys,
    #[strum(to_string = "nook_extension get values error")]
    ExtensionGetValues,
    #[strum(to_string = "nook_extension transaction done error")]
    ExtensionTransactionDone,
    #[strum(to_string = "nook_extension key parse error")]
    ExtensionKeyParse,
    #[strum(to_string = "nook_extension value parse error")]
    ExtensionValueParse,
    #[strum(to_string = "nook_extension key error")]
    ExtensionKey,
    #[strum(to_string = "nook_extension delete error")]
    ExtensionDelete,
    #[strum(to_string = "nook_extension serialize error")]
    ExtensionSerialize,
    #[strum(to_string = "nook_extension put error")]
    ExtensionPut,
    #[strum(to_string = "nook_db {0} clear transaction error")]
    VaultClearTransaction(VaultGenerationStore),
    #[strum(to_string = "nook_db {0} store error")]
    VaultStore(VaultGenerationStore),
    #[strum(to_string = "nook_db {0} clear error")]
    VaultClear(VaultGenerationStore),
    #[strum(to_string = "nook_db {0} clear completion error")]
    VaultClearCompletion(VaultGenerationStore),
    #[strum(to_string = "{0} invalid key")]
    RecordInvalidKey(RecordContext),
    #[strum(to_string = "Atomic string update transaction error")]
    AtomicStringUpdateTransaction,
    #[strum(to_string = "Atomic string update store error")]
    AtomicStringUpdateStore,
    #[strum(to_string = "Atomic string guard completion error")]
    AtomicStringGuardCompletion,
    #[strum(to_string = "Atomic string update key error")]
    AtomicStringUpdateKey,
    #[strum(to_string = "Atomic string update encode error")]
    AtomicStringUpdateEncode,
    #[strum(to_string = "Atomic string update write error")]
    AtomicStringUpdateWrite,
    #[strum(to_string = "Atomic string update completion error")]
    AtomicStringUpdateCompletion,
    #[strum(to_string = "Failed to encode catalog bucket key.")]
    EncodeCatalogBucketKey,
    #[strum(to_string = "Invalid catalog key range.")]
    InvalidCatalogKeyRange,
    #[strum(to_string = "Failed to encode encrypted catalog bucket.")]
    EncodeEncryptedCatalogBucket,
    #[strum(to_string = "Failed to open catalog transaction.")]
    OpenCatalogTransaction,
    #[strum(to_string = "Failed to open catalog store.")]
    OpenCatalogStore,
    #[strum(to_string = "Failed to check catalog presence.")]
    CheckCatalogPresence,
    #[strum(to_string = "Failed to commit catalog seed.")]
    CommitCatalogSeed,
    #[strum(to_string = "Deserialization error")]
    Deserialization,
}

impl StoreOperation {
    pub(in crate::storage) fn failed(self, source: impl Into<BrowserStoreFailure>) -> NookError {
        StorageError::Browser {
            operation: self,
            source: source.into(),
        }
        .into()
    }
}
