//! Keyring transition admission before protected publication.
use super::{NookDatabase, NookError, PENDING_SIMPLE_GENESIS_KEY, Store, indexed_db, recovery};
use crate::storage::indexed_db::{ReadStringRecordRequest, RecordContext, StoredStringRecord};
pub(in super::super) struct KeyringTransitionAdmission<'a> {
    pub(in super::super) store: &'a Store,
}
impl KeyringTransitionAdmission<'_> {
    pub(in super::super) async fn check(self) -> Result<(), NookError> {
        let simple_pending = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: self.store,
            key: PENDING_SIMPLE_GENESIS_KEY,
            context: RecordContext::PendingSimpleGenesis,
        })
        .await?;
        let sentinel_pending = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: self.store,
            key: indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
            context: RecordContext::PendingSentinelGenesis,
        })
        .await?;
        let recovery_cleanup_pending = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: self.store,
            key: recovery::PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            context: RecordContext::PendingKeyringRecoveryCleanup,
        })
        .await?;
        if matches!(simple_pending, StoredStringRecord::Stored(_))
            || matches!(sentinel_pending, StoredStringRecord::Stored(_))
            || matches!(recovery_cleanup_pending, StoredStringRecord::Stored(_))
        {
            return Err(NookError::Database(
                "Pending vault creation or recovery cleanup must finish before changing keyrings"
                    .to_owned(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IdbPutStringRequest;
    use crate::storage::StorageError;
    use crate::storage::keyring::KeyringStoreError;
    use crate::storage::keyring::simple_genesis;
    use rexie::TransactionMode;
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use wasm_bindgen_test::wasm_bindgen_test;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn later_marker_read_failure_precedes_pending_rejection() -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
            value: "pending",
        })
        .await?;
        let db = NookDatabase::open_nook_database().await?;
        let transaction = db
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| KeyringStoreError::MarkerTestStart(error.into()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| KeyringStoreError::MarkerTestStore(error.into()))?;
        let key =
            serde_wasm_bindgen::to_value(indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY)
                .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let malformed = serde_wasm_bindgen::to_value(&Vec::<String>::new())
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let absent = None::<String>;
        let null = absent
            .serialize(&Serializer::json_compatible())
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let undefined = serde_wasm_bindgen::to_value(&absent)
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        assert!(null.is_null());
        assert!(undefined.is_undefined());
        for value in [malformed, null, undefined] {
            store
                .put(&value, Some(&key))
                .await
                .map_err(|error| KeyringStoreError::MarkerTestWrite(error.into()))?;
            let result = KeyringTransitionAdmission { store: &store }.check().await;
            assert!(matches!(
                result,
                Err(error @ NookError::Storage(StorageError::InvalidRecordType(
                    RecordContext::PendingSentinelGenesis,
                ))) if error.to_string() == "IndexedDB error: Pending Sentinel genesis decode error"
            ));
        }
        assert_eq!(
            NookDatabase::read_string_record(ReadStringRecordRequest {
                store: &store,
                key: simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
                context: RecordContext::TestPending,
            })
            .await?,
            StoredStringRecord::Stored(("pending").to_owned())
        );
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| KeyringStoreError::MarkerTestCompletion(error.into()))?;
        NookDatabase::idb_delete_key(simple_genesis::PENDING_SIMPLE_GENESIS_KEY).await?;
        NookDatabase::idb_delete_key(indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY).await
    }
}
