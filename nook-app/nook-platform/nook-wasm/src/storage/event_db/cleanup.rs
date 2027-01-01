//! Delete only the selected vault's event rows and derived projections.
use super::{EventDbStoreDelete, NookDatabase, NookError, STORE_EVENTS, STORE_PROJECTIONS};
use nook_core::StoreId;
use rexie::TransactionMode;

/// Exact `IndexedDB` selectors. Approved imports never hand a raw store identifier to cleanup.
pub(crate) struct LocalEventRows {
    index_key: String,
    event_prefix: String,
    heads_key: String,
    epoch_key: String,
}

impl From<&StoreId> for LocalEventRows {
    fn from(store_id: &StoreId) -> Self {
        Self {
            index_key: format!("event_index:{store_id}"),
            event_prefix: format!("event:{store_id}:"),
            heads_key: format!("event_heads:{store_id}"),
            epoch_key: format!("event_epoch:{store_id}"),
        }
    }
}

impl NookDatabase {
    pub(in crate::storage) async fn clear_event_rows(
        store: &rexie::Store,
        store_id: &str,
    ) -> Result<(), NookError> {
        LocalEventRows::from(store_id).delete_events(store).await
    }

    pub(crate) async fn clear_local_event_store(store_id: &str) -> Result<(), NookError> {
        LocalEventRows::from(store_id).clear().await
    }
}

// Registry cleanup must also remove historical rows with non-current names.
impl From<&str> for LocalEventRows {
    fn from(store_id: &str) -> Self {
        Self {
            index_key: format!("event_index:{store_id}"),
            event_prefix: format!("event:{store_id}:"),
            heads_key: NookDatabase::heads_key(store_id),
            epoch_key: NookDatabase::epoch_key(store_id),
        }
    }
}

impl LocalEventRows {
    async fn delete_events(&self, store: &rexie::Store) -> Result<(), NookError> {
        for key in store
            .get_all_keys(None, None)
            .await
            .map_err(|error| NookError::IndexedDb(format!("Event cleanup scan error: {error:?}")))?
        {
            let raw: String = serde_wasm_bindgen::from_value(key.clone()).map_err(|error| {
                NookError::IndexedDb(format!("Event cleanup key decode error: {error:?}"))
            })?;
            if raw == self.index_key || raw.starts_with(&self.event_prefix) {
                store.delete(key).await.map_err(|error| {
                    NookError::IndexedDb(format!("Event cleanup delete error: {error:?}"))
                })?;
            }
        }
        Ok(())
    }

    pub(crate) async fn clear(self) -> Result<(), NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Event cleanup error: {error:?}")))?;
        let store = transaction.store(STORE_EVENTS).map_err(|error| {
            NookError::IndexedDb(format!("Event cleanup store error: {error:?}"))
        })?;
        self.delete_events(&store).await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Event cleanup completion error: {error:?}"))
            })?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_PROJECTIONS,
            key: &self.heads_key,
        })
        .await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_PROJECTIONS,
            key: &self.epoch_key,
        })
        .await?;
        Ok(())
    }
}
