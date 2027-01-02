//! `IndexedDB` persistence for the immutable vault event log.

use crate::StoredStringRecord;
use crate::storage::error::StoreOperation;

use crate::{NookDatabase, NookError};
mod cleanup;
mod indexed_events;
pub(crate) use cleanup::LocalEventRows;
mod outbox;
mod security_epoch;
mod witness;

use rexie::TransactionMode;

pub(super) use security_epoch::AppendOperation;
pub(crate) use security_epoch::{
    EpochPairAppend, EventAppend, InventoryCoverage, LocalInventory, RemoteEventUnion,
    VaultEventPersistence,
};

use indexed_events::{IndexName, IndexedEvents};

use nook_core::{EventId, EventStorageBytes, EventStorageText, LocalEventStore};

const EVENT_LOG_MODE_KEY: &str = "event_log:mode";
#[derive(strum::EnumString, strum::AsRefStr)]
#[strum(serialize_all = "snake_case")]
enum StorageMode {
    EventLog,
}
const STORE_VAULT: &str = "vault";
const STORE_EVENTS: &str = "events";
pub(super) const STORE_PROJECTIONS: &str = "projections";
const STORE_OUTBOX: &str = "outbox";

/// An event row in one local vault.
#[derive(Clone, Copy)]
pub(crate) struct EventDbEventKey<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) event_id: &'a str,
}

/// An outbox row for one provider and event.
#[derive(Clone, Copy)]
pub(crate) struct EventDbOutboxKey<'a> {
    pub(crate) provider_id: &'a str,
    pub(crate) event_id: &'a EventId,
}

/// Named values required by `NookDatabase::store_get`.
pub(crate) struct EventDbStoreGet<'a> {
    pub(crate) store_name: &'a str,
    pub(crate) key: &'a str,
}

/// Named values required by `NookDatabase::vault_put`.
pub(crate) struct EventDbVaultPut<'a> {
    pub(crate) key: &'a str,
    pub(crate) value: &'a str,
}

/// Named values required by `NookDatabase::store_put`.
struct EventDbStorePut<'a> {
    store_name: &'a str,
    key: &'a str,
    value: EventDbValue<'a>,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum EventDbValue<'a> {
    Text(&'a str),
    KeyEpoch(&'a EventId),
}

/// Named values required by `NookDatabase::store_delete`.
pub(crate) struct EventDbStoreDelete<'a> {
    pub(crate) store_name: &'a str,
    pub(crate) key: &'a str,
}

/// Named values required by `NookDatabase::remove_event_fixture`.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) struct EventDbRemoveEventFixture<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) event_id: &'a str,
}

/// Named values required by `NookDatabase::save_heads`.
pub(crate) struct EventDbSaveHeads<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) heads: &'a [EventId],
}

/// Named values required by `NookDatabase::save_key_epoch`.
pub(crate) struct EventDbSaveKeyEpoch<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) epoch: &'a EventId,
}

/// Named values required by `NookDatabase::load_local_event_store_from_store`.
pub(crate) struct EventDbLoadLocalEventStoreFromStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) store_id: &'a str,
}

/// Named values required by `NookDatabase::save_event_bytes`.
pub(crate) struct EventDbSaveEventBytes<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) event_id: &'a EventId,
    pub(crate) bytes: &'a EventStorageBytes,
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) struct CorruptEventFixture<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) event_id: &'a EventId,
    pub(crate) bytes: &'a [u8],
}

/// Named values required by `NookDatabase::save_event_bytes_to_store`.
pub(crate) struct EventDbSaveEventBytesToStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) store_id: &'a str,
    pub(crate) event_id: &'a EventId,
    pub(crate) bytes: &'a EventStorageBytes,
}

/// Named values required by `NookDatabase::queue_outbox_entry`.
pub(crate) struct EventDbQueueOutboxEntry<'a> {
    pub(crate) provider_id: &'a str,
    pub(crate) event_id: &'a EventId,
    pub(crate) bytes: &'a EventStorageBytes,
}

/// Named values required by `NookDatabase::remove_outbox_entry`.
pub(crate) struct EventDbRemoveOutboxEntry<'a> {
    pub(crate) provider_id: &'a str,
    pub(crate) event_id: &'a EventId,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) enum StoredKeyEpoch {
    #[default]
    NotRecorded,
    Recorded(EventId),
}

struct VaultEventRow<'a> {
    key: String,
    event_id: &'a str,
}

impl<'a> From<EventDbEventKey<'a>> for VaultEventRow<'a> {
    fn from(request: EventDbEventKey<'a>) -> Self {
        let EventDbEventKey { store_id, event_id } = request;
        Self {
            key: format!("event:{store_id}:{event_id}"),
            event_id,
        }
    }
}

impl VaultEventRow<'_> {
    async fn read(&self) -> Result<StoredStringRecord, NookError> {
        NookDatabase::store_get(EventDbStoreGet {
            store_name: STORE_EVENTS,
            key: &self.key,
        })
        .await
    }

    #[cfg(test)]
    async fn install_fixture(&self, value: EventDbValue<'_>) -> Result<(), NookError> {
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &self.key,
            value,
        })
        .await
    }

    #[cfg(test)]
    async fn remove_fixture(&self) -> Result<(), NookError> {
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_EVENTS,
            key: &self.key,
        })
        .await
    }
}

impl NookDatabase {
    pub(super) fn heads_key(store_id: &str) -> String {
        format!("event_heads:{store_id}")
    }
}

impl NookDatabase {
    pub(super) fn epoch_key(store_id: &str) -> String {
        format!("event_epoch:{store_id}")
    }
}

impl NookDatabase {
    async fn vault_get(key: &str) -> Result<StoredStringRecord, NookError> {
        NookDatabase::store_get(EventDbStoreGet {
            store_name: STORE_VAULT,
            key,
        })
        .await
    }
}

impl NookDatabase {
    pub(super) async fn store_get(
        request: EventDbStoreGet<'_>,
    ) -> Result<StoredStringRecord, NookError> {
        let EventDbStoreGet { store_name, key } = request;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[store_name], TransactionMode::ReadOnly)
            .map_err(|source| StoreOperation::Transaction.failed(source))?;
        let store = transaction
            .store(store_name)
            .map_err(|source| StoreOperation::Store.failed(source))?;
        let js_key = serde_wasm_bindgen::to_value(key)
            .map_err(|source| StoreOperation::Serialization.failed(source))?;
        let value = store
            .get(js_key)
            .await
            .map_err(|source| StoreOperation::Get.failed(source))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TransactionDone.failed(source))?;
        match value {
            None => Ok(StoredStringRecord::MissingKey),
            Some(val) if val.is_undefined() || val.is_null() => Ok(StoredStringRecord::MissingKey),
            Some(val) => serde_wasm_bindgen::from_value(val)
                .map_err(|source| StoreOperation::StoredStringDecode.failed(source))
                .map(StoredStringRecord::Stored),
        }
    }
}

impl NookDatabase {
    async fn vault_put(request: EventDbVaultPut<'_>) -> Result<(), NookError> {
        let EventDbVaultPut { key, value } = request;
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_VAULT,
            key,
            value: EventDbValue::Text(value),
        })
        .await
    }
}

impl NookDatabase {
    async fn store_put(request: EventDbStorePut<'_>) -> Result<(), NookError> {
        let EventDbStorePut {
            store_name,
            key,
            value,
        } = request;
        if store_name == STORE_VAULT {
            Self::check_vault_key(key)?;
        }
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[store_name], TransactionMode::ReadWrite)
            .map_err(|source| StoreOperation::Transaction.failed(source))?;
        let store = transaction
            .store(store_name)
            .map_err(|source| StoreOperation::Store.failed(source))?;
        let js_key = serde_wasm_bindgen::to_value(key)
            .map_err(|source| StoreOperation::Serialization.failed(source))?;
        let js_value = serde_wasm_bindgen::to_value(&value)
            .map_err(|source| StoreOperation::StoredStringEncode.failed(source))?;
        store
            .put(&js_value, Some(&js_key))
            .await
            .map_err(|source| StoreOperation::Put.failed(source))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TransactionDone.failed(source))?;
        Ok(())
    }
}

impl NookDatabase {
    async fn store_delete(request: EventDbStoreDelete<'_>) -> Result<(), NookError> {
        let EventDbStoreDelete { store_name, key } = request;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[store_name], TransactionMode::ReadWrite)
            .map_err(|source| StoreOperation::Transaction.failed(source))?;
        let store = transaction
            .store(store_name)
            .map_err(|source| StoreOperation::Store.failed(source))?;
        let js_key = serde_wasm_bindgen::to_value(key)
            .map_err(|source| StoreOperation::Serialization.failed(source))?;
        store
            .delete(js_key)
            .await
            .map_err(|source| StoreOperation::Delete.failed(source))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TransactionDone.failed(source))?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl NookDatabase {
    pub(crate) async fn remove_event_fixture(
        request: EventDbRemoveEventFixture<'_>,
    ) -> Result<(), NookError> {
        let EventDbRemoveEventFixture { store_id, event_id } = request;
        VaultEventRow::from(EventDbEventKey { store_id, event_id })
            .remove_fixture()
            .await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl NookDatabase {
    pub(crate) async fn clear_event_log_mode() -> Result<(), NookError> {
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_VAULT,
            key: EVENT_LOG_MODE_KEY,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn is_event_log_mode() -> Result<bool, NookError> {
        Ok(
            matches!(NookDatabase::vault_get(EVENT_LOG_MODE_KEY).await?, StoredStringRecord::Stored(value) if value.parse::<StorageMode>().is_ok()),
        )
    }
}

impl NookDatabase {
    pub(crate) async fn set_event_log_mode() -> Result<(), NookError> {
        NookDatabase::vault_put(EventDbVaultPut {
            key: EVENT_LOG_MODE_KEY,
            value: StorageMode::EventLog.as_ref(),
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn load_heads(store_id: &str) -> Result<Vec<EventId>, NookError> {
        let key = NookDatabase::heads_key(store_id);
        match NookDatabase::store_get(EventDbStoreGet {
            store_name: STORE_PROJECTIONS,
            key: &key,
        })
        .await?
        {
            StoredStringRecord::MissingKey => Ok(Vec::new()),
            StoredStringRecord::Stored(json) => {
                let heads: Vec<String> = serde_json::from_str(&json)?;
                heads
                    .into_iter()
                    .map(|id| EventId::try_from(id).map_err(NookError::from))
                    .collect()
            }
        }
    }
}

impl NookDatabase {
    pub(crate) async fn save_heads(request: EventDbSaveHeads<'_>) -> Result<(), NookError> {
        let EventDbSaveHeads { store_id, heads } = request;
        let json = serde_json::to_string(heads).map_err(NookError::JsonEncoding)?;
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_PROJECTIONS,
            key: &NookDatabase::heads_key(store_id),
            value: EventDbValue::Text(&json),
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn load_key_epoch(store_id: &str) -> Result<StoredKeyEpoch, NookError> {
        let key = NookDatabase::epoch_key(store_id);
        Ok(
            match NookDatabase::store_get(EventDbStoreGet {
                store_name: STORE_PROJECTIONS,
                key: &key,
            })
            .await?
            {
                StoredStringRecord::MissingKey => StoredKeyEpoch::NotRecorded,
                StoredStringRecord::Stored(epoch) => {
                    StoredKeyEpoch::Recorded(EventId::try_from(epoch)?)
                }
            },
        )
    }
}

impl NookDatabase {
    pub(crate) async fn save_key_epoch(request: EventDbSaveKeyEpoch<'_>) -> Result<(), NookError> {
        let EventDbSaveKeyEpoch { store_id, epoch } = request;
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_PROJECTIONS,
            key: &NookDatabase::epoch_key(store_id),
            value: EventDbValue::KeyEpoch(epoch),
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn load_local_event_store(
        store_id: &str,
    ) -> Result<LocalEventStore, NookError> {
        Ok(NookDatabase::load_local_event_writes(store_id)
            .await?
            .into_iter()
            .fold(LocalEventStore::new(), LocalEventStore::put_event))
    }

    /// Every event this browser stores for one vault, as written.
    pub(crate) async fn load_local_event_writes(
        store_id: &str,
    ) -> Result<Vec<nook_core::LocalEventWrite>, NookError> {
        let mut local = Vec::new();
        let index_key = format!("event_index:{store_id}");
        if let StoredStringRecord::Stored(list_json) = NookDatabase::store_get(EventDbStoreGet {
            store_name: STORE_EVENTS,
            key: &index_key,
        })
        .await?
        {
            let ids: Vec<String> = serde_json::from_str(&list_json)?;
            IndexedEvents::validate_physical_ids(&ids)?;
            for raw_id in ids {
                let key = VaultEventRow::from(EventDbEventKey {
                    store_id,
                    event_id: &raw_id,
                });
                if let StoredStringRecord::Stored(bytes) = key.read().await?
                    && let Ok(event_id) = EventId::parse(&raw_id)
                {
                    local.push(nook_core::LocalEventWrite {
                        event_id,
                        bytes: bytes.into_bytes().into(),
                    });
                }
            }
        }
        Ok(local)
    }
}

impl NookDatabase {
    pub(crate) async fn save_event_bytes(
        request: EventDbSaveEventBytes<'_>,
    ) -> Result<(), NookError> {
        let EventDbSaveEventBytes {
            store_id,
            event_id,
            bytes,
        } = request;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadWrite)
            .map_err(|source| StoreOperation::EventTransaction.failed(source))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|source| StoreOperation::EventTransactionStore.failed(source))?;
        NookDatabase::save_event_bytes_to_store(EventDbSaveEventBytesToStore {
            store: &store,
            store_id,
            event_id,
            bytes,
        })
        .await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::EventTransactionCompletion.failed(source))
    }
}

impl NookDatabase {
    async fn save_event_bytes_to_store(
        request: EventDbSaveEventBytesToStore<'_>,
    ) -> Result<(), NookError> {
        let EventDbSaveEventBytesToStore {
            store,
            store_id,
            event_id,
            bytes,
        } = request;
        let value = EventStorageText::try_from(bytes)?;
        if Self::checked_vault_event(bytes)?.id()? != *event_id {
            return Err(NookError::Serialization(
                "Stored event ID does not match its body".to_owned(),
            ));
        }
        let index_key = serde_wasm_bindgen::to_value(&format!("event_index:{store_id}"))
            .map_err(|source| StoreOperation::EventIndexKey.failed(source))?;
        let index_value = store
            .get(index_key.clone())
            .await
            .map_err(|source| StoreOperation::EventIndexRead.failed(source))?;
        let mut ids: Vec<String> =
            match index_value.filter(|value| !value.is_undefined() && !value.is_null()) {
                None => Vec::new(),
                Some(value) => {
                    let json: String = serde_wasm_bindgen::from_value(value)
                        .map_err(|source| StoreOperation::EventIndexDecode.failed(source))?;
                    serde_json::from_str(&json)?
                }
            };
        let name = IndexName::Appended(event_id);
        let key = name.record_key(store_id);
        let event_key = serde_wasm_bindgen::to_value(&key)
            .map_err(|source| StoreOperation::EventKey.failed(source))?;
        let event_value = serde_wasm_bindgen::to_value(&value)
            .map_err(|source| StoreOperation::EventValue.failed(source))?;
        store
            .put(&event_value, Some(&event_key))
            .await
            .map_err(|source| StoreOperation::EventTransactionWrite.failed(source))?;
        if !ids
            .iter()
            .any(|raw| IndexName::Persisted(raw).record_key(store_id) == key)
        {
            ids.sort();
            let mut names = ids
                .iter()
                .map(|raw| IndexName::Persisted(raw))
                .collect::<Vec<_>>();
            let at = names.partition_point(|existing| existing.record_key(store_id) < key);
            names.insert(at, name);
            let json = serde_json::to_string(&names).map_err(NookError::JsonEncoding)?;
            let index_value = serde_wasm_bindgen::to_value(&json)
                .map_err(|source| StoreOperation::EventIndexValue.failed(source))?;
            store
                .put(&index_value, Some(&index_key))
                .await
                .map_err(|source| StoreOperation::EventIndexWrite.failed(source))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::storage::checked_event_write::tests::EventFixture;
    use nook_core::{EventId, IsoTimestamp, SigningIdentity, VaultOperation};
    use rexie::TransactionMode;

    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn transactional_loader_rejects_missing_indexed_event() -> Result<(), NookError> {
        let store_id = "missing-indexed-event-test";
        let event_id = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        let index_key = format!("event_index:{store_id}");
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &index_key,
            value: EventDbValue::Text(
                &serde_json::to_string(&vec![event_id]).map_err(NookError::JsonEncoding)?,
            ),
        })
        .await?;

        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadOnly)
            .map_err(|source| StoreOperation::TestTransaction.failed(source))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|source| StoreOperation::TestTransactionStore.failed(source))?;
        let result =
            NookDatabase::load_local_event_store_from_store(EventDbLoadLocalEventStoreFromStore {
                store: &store,
                store_id,
            })
            .await;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TestTransactionCompletion.failed(source))?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_EVENTS,
            key: &index_key,
        })
        .await?;

        let Err(error) = result else {
            return Err(NookError::Database(
                "Missing indexed event did not fail closed.".to_owned(),
            ));
        };
        assert!(error.to_string().contains("references missing event"));
        let missing = EventId::parse(event_id)?;
        assert!(
            matches!(error, NookError::Storage(crate::storage::StorageError::MissingIndexedEvent(id)) if id == missing)
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn strict_loader_rejects_malformed_indexed_event_id() -> Result<(), NookError> {
        let store_id = "malformed-indexed-id-test";
        let index_key = format!("event_index:{store_id}");
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &index_key,
            value: EventDbValue::Text("[\"not-an-event-id\"]"),
        })
        .await?;
        VaultEventRow::from(EventDbEventKey {
            store_id,
            event_id: "not-an-event-id",
        })
        .install_fixture(EventDbValue::Text("event bytes"))
        .await?;

        let result = NookDatabase::load_local_event_store_strict(store_id).await;
        NookDatabase::clear_local_event_store(store_id).await?;

        let Err(error) = result else {
            return Err(NookError::Database(
                "Malformed indexed event ID did not fail closed.".to_owned(),
            ));
        };
        assert!(error.to_string().contains("Invalid indexed event id"));
        assert!(!format!("{error:?} {error}").contains("not-an-event-id"));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn transactional_loader_rejects_unindexed_event_row() -> Result<(), NookError> {
        let store_id = "unindexed-event-test";
        let event_id = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        let row_key = VaultEventRow::from(EventDbEventKey { store_id, event_id });
        row_key
            .install_fixture(EventDbValue::Text("event bytes"))
            .await?;

        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadOnly)
            .map_err(|source| StoreOperation::TestTransaction.failed(source))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|source| StoreOperation::TestTransactionStore.failed(source))?;
        let result =
            NookDatabase::load_local_event_store_from_store(EventDbLoadLocalEventStoreFromStore {
                store: &store,
                store_id,
            })
            .await;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TestTransactionCompletion.failed(source))?;
        row_key.remove_fixture().await?;

        let Err(error) = result else {
            return Err(NookError::Database(
                "Unindexed event row did not fail closed.".to_owned(),
            ));
        };
        assert!(error.to_string().contains("missing from the index"));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn cleanup_removes_orphan_rows_even_with_malformed_index() -> Result<(), NookError> {
        let store_id = "malformed-cleanup-test";
        let row_key = VaultEventRow::from(EventDbEventKey {
            store_id,
            event_id: "orphan",
        });
        let index_key = format!("event_index:{store_id}");
        row_key
            .install_fixture(EventDbValue::Text("event bytes"))
            .await?;
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &index_key,
            value: EventDbValue::Text("not-json"),
        })
        .await?;

        NookDatabase::clear_local_event_store(store_id).await?;

        assert!(matches!(
            row_key.read().await?,
            StoredStringRecord::MissingKey
        ));
        assert!(matches!(
            NookDatabase::store_get(EventDbStoreGet {
                store_name: STORE_EVENTS,
                key: &index_key
            })
            .await?,
            StoredStringRecord::MissingKey
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn malformed_index_is_rejected_before_event_row_write() -> anyhow::Result<()> {
        let event = EventFixture::new()?;
        let store_id = "malformed-save-test";
        let event_id = &event.event_id;
        let row_key = IndexName::Appended(event_id).record_key(store_id);
        let index_key = format!("event_index:{store_id}");
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &index_key,
            value: EventDbValue::Text("not-json"),
        })
        .await?;

        assert!(
            NookDatabase::save_event_bytes(EventDbSaveEventBytes {
                store_id,
                event_id,
                bytes: &event.bytes.into()
            })
            .await
            .is_err()
        );
        assert!(matches!(
            NookDatabase::store_get(EventDbStoreGet {
                store_name: STORE_EVENTS,
                key: &row_key
            })
            .await?,
            StoredStringRecord::MissingKey
        ));
        NookDatabase::clear_local_event_store(store_id).await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn transactional_loader_rejects_event_row_with_wrong_id() -> Result<(), NookError> {
        let store_id = nook_core::StoreId::generate()?;
        let indexed_id = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        let (signing, _) = SigningIdentity::generate()?;
        let key_epoch = EventId::parse(indexed_id)?;
        let signed = nook_core::AppendEventInput::build(nook_core::AppendEventInput {
            store_id: &store_id,
            signing_identity: &signing,
            parents: Vec::new().into(),
            key_epoch: &key_epoch,
            created_at: &IsoTimestamp::from_trusted("2026-08-15T00:00:00Z".to_owned()),
            operations: vec![VaultOperation::VaultImported {
                source_content_hash: nook_auth2::Sha256Hex::from_trusted("0".repeat(64)),
                secrets: Vec::new(),
            }],
        })?;
        let event_bytes = nook_core::EventStorageBytes::try_from(&signed)?;
        let index_key = format!("event_index:{store_id}");
        let row_key = VaultEventRow::from(EventDbEventKey {
            store_id: store_id.as_str(),
            event_id: indexed_id,
        });
        NookDatabase::store_put(EventDbStorePut {
            store_name: STORE_EVENTS,
            key: &index_key,
            value: EventDbValue::Text(
                &serde_json::to_string(&vec![indexed_id]).map_err(NookError::JsonEncoding)?,
            ),
        })
        .await?;
        row_key
            .install_fixture(EventDbValue::Text(
                &String::from_utf8(event_bytes.into())
                    .map_err(|error| crate::storage::StorageError::EventText(error.utf8_error()))?,
            ))
            .await?;

        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadOnly)
            .map_err(|source| StoreOperation::TestTransaction.failed(source))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|source| StoreOperation::TestTransactionStore.failed(source))?;
        let result =
            NookDatabase::load_local_event_store_from_store(EventDbLoadLocalEventStoreFromStore {
                store: &store,
                store_id: store_id.as_str(),
            })
            .await;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| StoreOperation::TestTransactionCompletion.failed(source))?;
        row_key.remove_fixture().await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_EVENTS,
            key: &index_key,
        })
        .await?;

        let Err(error) = result else {
            return Err(NookError::Database(
                "Mismatched event row did not fail closed.".to_owned(),
            ));
        };
        assert!(error.to_string().contains("contains event"));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn event_projection_rejects_non_utf8_before_persisting() -> Result<(), NookError> {
        let error = NookDatabase::save_event_bytes(EventDbSaveEventBytes {
            store_id: "non-utf8-projection",
            event_id: &EventId::from_sha256_hex(&"00".repeat(32))?,
            bytes: &vec![0xff].into(),
        })
        .await;
        assert!(matches!(
                    error,
        Err(error @ NookError::EventUtf8(_)) if error.to_string().starts_with("Serialization error: Event bytes not UTF-8:")
                ));
        Ok(())
    }
}
