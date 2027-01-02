//! Strict event loading checks the index, physical rows and content addresses in one transaction.

use super::{EventDbEventKey, EventDbLoadLocalEventStoreFromStore, STORE_EVENTS, VaultEventRow};
use crate::storage::{StorageError, error::StoreOperation};
use crate::{NookDatabase, NookError};
use nook_core::{EventId, LocalEventStore, LocalEventWrite, VaultEvent};
use rexie::{TransactionMode, TransactionResult};
use serde::Serialize;
use std::collections::HashSet;

/// Existing wire names may include corrupt rows. Preserve them verbatim during
/// an append until an admitted remote union explicitly retires those rows.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum IndexName<'a> {
    Persisted(&'a str),
    Appended(&'a EventId),
}

impl IndexName<'_> {
    pub(super) fn record_key(&self, store_id: &str) -> String {
        match self {
            Self::Persisted(raw) => format!("event:{store_id}:{raw}"),
            Self::Appended(id) => format!("event:{store_id}:{id}"),
        }
    }
}

impl NookDatabase {
    pub(crate) async fn load_local_event_store_strict(
        store_id: &str,
    ) -> Result<LocalEventStore, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadOnly)
            .map_err(|source| StoreOperation::Transaction.failed(source))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|source| StoreOperation::Store.failed(source))?;
        let result =
            NookDatabase::load_local_event_store_from_store(EventDbLoadLocalEventStoreFromStore {
                store: &store,
                store_id,
            })
            .await;
        Self::finish_strict_read(result, transaction.done().await)
    }

    fn finish_strict_read(
        result: Result<LocalEventStore, NookError>,
        completion: rexie::Result<TransactionResult>,
    ) -> Result<LocalEventStore, NookError> {
        match (result, completion.and_then(Self::require_commit)) {
            (result, Ok(())) => result,
            (Ok(_), Err(source)) => Err(StoreOperation::TransactionDone.failed(source)),
            (Err(primary), Err(source)) => Err(StorageError::Completion {
                primary: Box::new(primary),
                completion: Box::new(StoreOperation::TransactionDone.failed(source)),
            }
            .into()),
        }
    }

    #[cfg(test)]
    pub(crate) fn aborted_strict_read() -> Result<LocalEventStore, NookError> {
        Self::finish_strict_read(Ok(LocalEventStore::new()), Ok(TransactionResult::Aborted))
    }
}

pub(super) struct IndexedEvents {
    pub(super) ids: Vec<String>,
    pub(super) local: LocalEventStore,
}

impl IndexedEvents {
    fn missing_event(raw: &str) -> NookError {
        match EventId::parse(raw) {
            Ok(id) => StorageError::MissingIndexedEvent(id).into(),
            Err(source) => StorageError::InvalidMissingEvent(source).into(),
        }
    }

    /// Parsing an ID trims input, while `IndexedDB` addresses a row byte-for-byte.
    /// Never admit the body of a padded row as proof that its canonical row exists.
    pub(super) fn validate_physical_ids(ids: &[String]) -> Result<(), NookError> {
        if ids.iter().any(|id| id.trim() != id) {
            return Err(NookError::IndexedDb(
                "Event index contains a noncanonical event ID.".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Load one vault graph from an already-open `events` store.
///
/// Callers use this inside a multi-store transaction when authorization
/// evidence and the resulting security-state write must be one linearizable
/// operation.
impl NookDatabase {
    pub(crate) async fn load_local_event_store_from_store(
        request: EventDbLoadLocalEventStoreFromStore<'_>,
    ) -> Result<LocalEventStore, NookError> {
        Ok(Self::load_indexed_events(request).await?.local)
    }

    pub(super) async fn load_indexed_events(
        request: EventDbLoadLocalEventStoreFromStore<'_>,
    ) -> Result<IndexedEvents, NookError> {
        let EventDbLoadLocalEventStoreFromStore { store, store_id } = request;
        let mut local = LocalEventStore::new();
        let index_key = serde_wasm_bindgen::to_value(&format!("event_index:{store_id}"))
            .map_err(|source| StoreOperation::EventIndexKey.failed(source))?;
        let index_value = store
            .get(index_key)
            .await
            .map_err(|source| StoreOperation::EventIndexRead.failed(source))?
            .filter(|value| !value.is_undefined() && !value.is_null());
        let ids: Vec<String> = match index_value {
            Some(index_value) => {
                let index_json: String = serde_wasm_bindgen::from_value(index_value)
                    .map_err(|source| StoreOperation::EventIndexDecode.failed(source))?;
                serde_json::from_str(&index_json)?
            }
            None => Vec::new(),
        };
        IndexedEvents::validate_physical_ids(&ids)?;
        let indexed_ids = ids.iter().cloned().collect::<HashSet<_>>();
        if indexed_ids.len() != ids.len() {
            return Err(NookError::IndexedDb(
                "Event index contains duplicate event IDs.".to_owned(),
            ));
        }
        let event_prefix = format!("event:{store_id}:");
        let mut stored_ids = HashSet::new();
        for key in store
            .get_all_keys(None, None)
            .await
            .map_err(|source| StoreOperation::EventKeyScan.failed(source))?
        {
            let key: String = serde_wasm_bindgen::from_value(key)
                .map_err(|source| StoreOperation::EventKeyDecode.failed(source))?;
            if let Some(event_id) = key.strip_prefix(&event_prefix) {
                stored_ids.insert(event_id.to_owned());
            }
        }
        if let Some(raw) = indexed_ids.difference(&stored_ids).next() {
            return Err(IndexedEvents::missing_event(raw));
        }
        if let Some(raw) = stored_ids.difference(&indexed_ids).next() {
            let id = EventId::parse(raw).map_err(StorageError::InvalidUnindexedRow)?;
            return Err(NookError::IndexedDb(format!(
                "Event row {id} is missing from the index."
            )));
        }
        for raw_id in &ids {
            let row = VaultEventRow::from(EventDbEventKey {
                store_id,
                event_id: raw_id,
            });
            local = local.put_event(row.load_indexed(store).await?);
        }
        Ok(IndexedEvents { ids, local })
    }
}

impl VaultEventRow<'_> {
    async fn load_indexed(self, store: &rexie::Store) -> Result<LocalEventWrite, NookError> {
        let raw_id = self.event_id;
        let key = serde_wasm_bindgen::to_value(&self.key)
            .map_err(|source| StoreOperation::EventKey.failed(source))?;
        let value = store
            .get(key)
            .await
            .map_err(|source| StoreOperation::EventRead.failed(source))?
            .filter(|value| !value.is_undefined() && !value.is_null())
            .ok_or_else(|| IndexedEvents::missing_event(raw_id))?;
        let bytes: String = serde_wasm_bindgen::from_value(value)
            .map_err(|source| StoreOperation::EventDecode.failed(source))?;
        let event_id = EventId::parse(raw_id).map_err(StorageError::IndexedEventId)?;
        let bytes: nook_core::EventStorageBytes = bytes.into_bytes().into();
        let stored_event = VaultEvent::parse_event_storage_bytes(&bytes)?;
        let stored_event_id = stored_event.id()?;
        if stored_event_id != event_id {
            return Err(NookError::IndexedDb(format!(
                "Event row {event_id} contains event {stored_event_id}."
            )));
        }

        Ok(LocalEventWrite { event_id, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_valid_missing_event_is_a_repair_candidate() -> anyhow::Result<()> {
        use nook_core::{LocalStoreFailure, NookFailure};
        let raw = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        let id = EventId::parse(raw)?;
        let missing = IndexedEvents::missing_event(raw);
        assert!(
            matches!(&missing, NookError::Storage(StorageError::MissingIndexedEvent(body)) if body == &id)
        );
        assert_eq!(
            NookFailure::from(&missing),
            NookFailure::LocalStore(LocalStoreFailure::Transaction)
        );
        assert_eq!(
            missing.to_string(),
            format!("IndexedDB error: Event index references missing event {id}.")
        );
        let invalid = IndexedEvents::missing_event("private-canary");
        assert!(matches!(
            &invalid,
            NookError::Storage(StorageError::InvalidMissingEvent(_))
        ));
        assert!(!format!("{invalid:?} {invalid}").contains("private-canary"));
        Ok(())
    }

    #[test]
    fn strict_read_requires_commit_and_keeps_both_failures() {
        assert!(
            NookDatabase::finish_strict_read(
                Ok(LocalEventStore::new()),
                Ok(TransactionResult::Committed),
            )
            .is_ok()
        );
        assert!(matches!(
            NookDatabase::aborted_strict_read(),
            Err(NookError::Storage(StorageError::Browser {
                operation: StoreOperation::TransactionDone,
                ..
            }))
        ));
        assert!(matches!(
            NookDatabase::finish_strict_read(
                Err(NookError::CloudInventoryConflict),
                Ok(TransactionResult::Aborted),
            ),
            Err(NookError::Storage(StorageError::Completion { primary, completion }))
                if matches!(*primary, NookError::CloudInventoryConflict)
                    && matches!(*completion, NookError::Storage(StorageError::Browser {
                        operation: StoreOperation::TransactionDone, ..
                    }))
        ));
    }
}
