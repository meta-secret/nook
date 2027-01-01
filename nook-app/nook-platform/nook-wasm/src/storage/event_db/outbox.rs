//! Provider outbox rows and their ordered index share one `IndexedDB` snapshot.
//! Overlapping read/write transactions serialize across browser connections.
use super::{
    EventDbOutboxKey, EventDbQueueOutboxEntry, EventDbRemoveOutboxEntry, NookDatabase, NookError,
    STORE_OUTBOX, StoredStringRecord,
};
use futures_util::future::try_join;
use nook_core::{EventId, EventStorageBytes, EventStorageText};
use rexie::{Rexie, Store, Transaction, TransactionMode};

enum OutboxMutation<'a> {
    Queue(EventStorageText<'a>),
    Remove,
}

struct OutboxTransaction {
    transaction: Transaction,
    store: Store,
}

impl OutboxTransaction {
    fn begin(db: &Rexie, mode: TransactionMode) -> Result<Self, NookError> {
        let transaction = db
            .transaction(&[STORE_OUTBOX], mode)
            .map_err(|error| Self::error(&error))?;
        let store = transaction
            .store(STORE_OUTBOX)
            .map_err(|error| Self::error(&error))?;
        Ok(Self { transaction, store })
    }

    fn error(error: &rexie::Error) -> NookError {
        NookError::IndexedDb(format!("Outbox transaction error: {error:?}"))
    }

    async fn finish<T>(self, result: Result<T, NookError>) -> Result<T, NookError> {
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                // A Rust error does not automatically abort a queued IDB write.
                drop(self.transaction.abort().await);
                return Err(error);
            }
        };
        if !self
            .transaction
            .done()
            .await
            .map_err(|error| Self::error(&error))?
            .is_committed()
        {
            return Err(NookError::IndexedDb(
                "Outbox transaction aborted".to_owned(),
            ));
        }
        Ok(value)
    }

    async fn read(&self, key: &str) -> Result<StoredStringRecord, NookError> {
        match self
            .store
            .get(
                serde_wasm_bindgen::to_value(key).map_err(|error| {
                    NookError::IndexedDb(format!("Outbox key error: {error:?}"))
                })?,
            )
            .await
            .map_err(|error| Self::error(&error))?
        {
            None => Ok(StoredStringRecord::MissingKey),
            Some(value) => serde_wasm_bindgen::from_value::<String>(value)
                .map(StoredStringRecord::Stored)
                .map_err(|_| NookError::IndexedDb("Invalid outbox text record".to_owned())),
        }
    }

    async fn index(&self, key: &str) -> Result<Vec<EventId>, NookError> {
        match self.read(key).await? {
            StoredStringRecord::MissingKey => Ok(Vec::new()),
            StoredStringRecord::Stored(json) => {
                let ids = serde_json::from_str::<Vec<String>>(&json)
                    .map_err(|error| NookError::Serialization(error.to_string()))?;
                super::IndexedEvents::validate_physical_ids(&ids)?;
                ids.into_iter()
                    .map(EventId::try_from)
                    .collect::<Result<_, _>>()
                    .map_err(NookError::from)
            }
        }
    }

    async fn rows(
        &self,
        provider_id: &str,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        let ids = self.index(&format!("outbox_index:{provider_id}")).await?;
        let mut rows = Vec::with_capacity(ids.len());
        for event_id in ids {
            let key = OutboxRow::from(EventDbOutboxKey {
                provider_id,
                event_id: &event_id,
            });
            if let StoredStringRecord::Stored(text) = key.read(self).await? {
                rows.push((event_id, text.into_bytes().into()));
            }
        }
        Ok(rows)
    }

    async fn apply(
        &self,
        key: EventDbOutboxKey<'_>,
        change: OutboxMutation<'_>,
    ) -> Result<(), NookError> {
        OutboxRow::from(key)
            .apply(OutboxEdit {
                transaction: self,
                change,
            })
            .await
    }

    async fn publish(
        self,
        key: EventDbOutboxKey<'_>,
        change: OutboxMutation<'_>,
    ) -> Result<(), NookError> {
        let result = self.apply(key, change).await;
        self.finish(result).await
    }

    async fn update(
        key: EventDbOutboxKey<'_>,
        change: OutboxMutation<'_>,
    ) -> Result<(), NookError> {
        let db = NookDatabase::open_nook_database().await?;
        Self::begin(&db, TransactionMode::ReadWrite)?
            .publish(key, change)
            .await
    }
}

struct OutboxRow<'a> {
    address: String,
    key: EventDbOutboxKey<'a>,
}

impl<'a> From<EventDbOutboxKey<'a>> for OutboxRow<'a> {
    fn from(key: EventDbOutboxKey<'a>) -> Self {
        Self {
            address: format!("outbox:{}:{}", key.provider_id, key.event_id),
            key,
        }
    }
}

struct OutboxEdit<'a> {
    transaction: &'a OutboxTransaction,
    change: OutboxMutation<'a>,
}

impl OutboxRow<'_> {
    async fn read(self, transaction: &OutboxTransaction) -> Result<StoredStringRecord, NookError> {
        transaction.read(&self.address).await
    }

    #[cfg(test)]
    async fn remove_fixture(self) -> Result<(), NookError> {
        NookDatabase::store_delete(super::EventDbStoreDelete {
            store_name: STORE_OUTBOX,
            key: &self.address,
        })
        .await
    }

    async fn apply(self, edit: OutboxEdit<'_>) -> Result<(), NookError> {
        let OutboxEdit {
            transaction,
            change,
        } = edit;
        let key = self.key;
        let index_key = format!("outbox_index:{}", key.provider_id);
        let row_key = self.address;
        let mut ids = transaction.index(&index_key).await?;
        let indexed = ids.contains(key.event_id);
        match change {
            OutboxMutation::Remove => ids.retain(|id| id != key.event_id),
            OutboxMutation::Queue(_) => {
                if !indexed {
                    ids.push(key.event_id.clone());
                }
            }
        }
        let encode = |text: &str| {
            serde_wasm_bindgen::to_value(text)
                .map_err(|error| NookError::IndexedDb(format!("Outbox text error: {error:?}")))
        };
        let index = encode(
            &serde_json::to_string(&ids)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )?;
        let index_key = encode(&index_key)?;
        let row_key = encode(&row_key)?;
        // Issue both requests before yielding. Dropping the future cannot leave
        // just the first request queued for the browser to auto-commit.
        let save_index = transaction.store.put(&index, Some(&index_key));
        match change {
            OutboxMutation::Queue(text) => {
                let value = serde_wasm_bindgen::to_value(&text).map_err(|error| {
                    NookError::IndexedDb(format!("Outbox text error: {error:?}"))
                })?;
                try_join(transaction.store.put(&value, Some(&row_key)), save_index)
                    .await
                    .map_err(|error| OutboxTransaction::error(&error))?;
            }
            OutboxMutation::Remove => {
                try_join(transaction.store.delete(row_key), save_index)
                    .await
                    .map_err(|error| OutboxTransaction::error(&error))?;
            }
        }
        Ok(())
    }
}

impl NookDatabase {
    pub(crate) async fn queue_outbox_entry(
        request: EventDbQueueOutboxEntry<'_>,
    ) -> Result<(), NookError> {
        if Self::checked_vault_event(request.bytes)?.id()? != *request.event_id {
            return Err(NookError::Serialization(
                "Stored event ID does not match its body".to_owned(),
            ));
        }
        Self::persist_outbox_entry(request).await
    }

    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    pub(crate) async fn install_corrupt_outbox_fixture(
        request: EventDbQueueOutboxEntry<'_>,
    ) -> Result<(), NookError> {
        Self::persist_outbox_entry(request).await
    }

    async fn persist_outbox_entry(request: EventDbQueueOutboxEntry<'_>) -> Result<(), NookError> {
        let EventDbQueueOutboxEntry {
            provider_id,
            event_id,
            bytes,
        } = request;
        let value = EventStorageText::try_from(bytes)
            .map_err(|error| NookError::Serialization(format!("Event bytes not UTF-8: {error}")))?;
        OutboxTransaction::update(
            EventDbOutboxKey {
                provider_id,
                event_id,
            },
            OutboxMutation::Queue(value),
        )
        .await
    }

    pub(crate) async fn load_outbox(
        provider_id: &str,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        let db = NookDatabase::open_nook_database().await?;
        let transaction = OutboxTransaction::begin(&db, TransactionMode::ReadOnly)?;
        let rows = transaction.rows(provider_id).await;
        transaction.finish(rows).await
    }

    pub(crate) async fn remove_outbox_entry(
        request: EventDbRemoveOutboxEntry<'_>,
    ) -> Result<(), NookError> {
        let EventDbRemoveOutboxEntry {
            provider_id,
            event_id,
        } = request;
        OutboxTransaction::update(
            EventDbOutboxKey {
                provider_id,
                event_id,
            },
            OutboxMutation::Remove,
        )
        .await
    }
}
#[cfg(test)]
mod tests {
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use super::super::CorruptEventFixture;
    use super::super::{
        EVENT_LOG_MODE_KEY, EventDbSaveHeads, EventDbSaveKeyEpoch, EventDbStoreDelete, STORE_VAULT,
        StoredKeyEpoch,
    };
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use nook_core::StoreId;
    use wasm_bindgen_test::*;
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    impl NookDatabase {
        /// Install an invalid historic row for corruption-handling tests only.
        pub(crate) async fn install_corrupt_event_fixture(
            request: CorruptEventFixture<'_>,
        ) -> Result<(), NookError> {
            use super::super::{EventDbStorePut, EventDbValue, STORE_EVENTS};
            let CorruptEventFixture {
                store_id,
                event_id,
                bytes,
            } = request;
            let value =
                str::from_utf8(bytes).map_err(|_| NookError::invariant("Invalid fixture text"))?;
            Self::store_put(EventDbStorePut {
                store_name: STORE_EVENTS,
                key: &format!("event:{store_id}:{event_id}"),
                value: EventDbValue::Text(value),
            })
            .await?;
            let ids = serde_json::to_string(&[event_id])
                .map_err(|_| NookError::invariant("Invalid fixture index"))?;
            Self::store_put(EventDbStorePut {
                store_name: STORE_EVENTS,
                key: &format!("event_index:{store_id}"),
                value: EventDbValue::Text(&ids),
            })
            .await
        }
    }
    #[wasm_bindgen_test]
    async fn event_log_and_outbox_projections_round_trip() -> anyhow::Result<()> {
        let first = EventFixture::new()?;
        let second = EventFixture::new()?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_VAULT,
            key: EVENT_LOG_MODE_KEY,
        })
        .await?;
        assert!(!NookDatabase::is_event_log_mode().await?);
        NookDatabase::set_event_log_mode().await?;
        assert!(NookDatabase::is_event_log_mode().await?);

        let store_id = "projection-round-trip";
        let heads = vec![second.event_id.clone(), first.event_id.clone()];
        NookDatabase::save_heads(EventDbSaveHeads {
            store_id,
            heads: &heads,
        })
        .await?;
        assert_eq!(NookDatabase::load_heads(store_id).await?, heads);
        let epoch = nook_core::EventId::from_sha256_hex(&"ab".repeat(32))?;
        NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id,
            epoch: &epoch,
        })
        .await?;
        assert_eq!(
            NookDatabase::load_key_epoch(store_id).await?,
            StoredKeyEpoch::Recorded(epoch)
        );

        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: "drive",
            event_id: &second.event_id,
            bytes: &second.bytes.clone().into(),
        })
        .await?;
        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: "drive",
            event_id: &first.event_id,
            bytes: &first.bytes.clone().into(),
        })
        .await?;
        assert_eq!(
            NookDatabase::load_outbox("drive").await?,
            vec![
                (second.event_id.clone(), second.bytes.into()),
                (first.event_id.clone(), first.bytes.clone().into()),
            ]
        );
        NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
            provider_id: "drive",
            event_id: &second.event_id,
        })
        .await?;
        assert_eq!(
            NookDatabase::load_outbox("drive").await?,
            vec![(first.event_id.clone(), first.bytes.clone().into())]
        );

        NookDatabase::clear_local_event_store(store_id).await?;
        OutboxRow::from(EventDbOutboxKey {
            provider_id: "drive",
            event_id: &first.event_id,
        })
        .remove_fixture()
        .await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_OUTBOX,
            key: "outbox_index:drive",
        })
        .await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_VAULT,
            key: EVENT_LOG_MODE_KEY,
        })
        .await?;
        Ok(())
    }
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn duplicate_queue_is_indexed_once_and_acknowledgement_removes_both_records()
    -> anyhow::Result<()> {
        let provider_id = &StoreId::generate()?.to_string();
        let fixture = EventFixture::new()?;
        let event_id = &fixture.event_id;
        let bytes = EventStorageBytes::from(fixture.bytes);
        for _ in 0..2 {
            NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
                provider_id,
                event_id,
                bytes: &bytes,
            })
            .await?;
        }
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [(event_id.clone(), bytes)]
        );
        NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
            provider_id,
            event_id,
        })
        .await?;
        let db = NookDatabase::open_nook_database().await?;
        let snapshot = OutboxTransaction::begin(&db, TransactionMode::ReadOnly)?;
        let index = snapshot
            .index(&format!("outbox_index:{provider_id}"))
            .await?;
        assert!(index.is_empty());
        let key = OutboxRow::from(EventDbOutboxKey {
            provider_id,
            event_id,
        });
        assert_eq!(key.read(&snapshot).await?, StoredStringRecord::MissingKey);
        snapshot.finish(Ok(())).await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn interrupted_queue_and_acknowledgement_roll_back_both_records() -> anyhow::Result<()> {
        let provider_id = &StoreId::generate()?.to_string();
        let event_id = EventId::from_sha256_hex(&"11".repeat(32))?;
        let payload = EventStorageBytes::from(b"payload".to_vec());
        let key = EventDbOutboxKey {
            provider_id,
            event_id: &event_id,
        };
        let db = NookDatabase::open_nook_database().await?;
        let pending = OutboxTransaction::begin(&db, TransactionMode::ReadWrite)?;
        pending
            .apply(
                key,
                OutboxMutation::Queue(EventStorageText::try_from(&payload)?),
            )
            .await?;
        let interrupted = || Err::<(), _>(NookError::Database("interrupted".to_owned()));
        assert!(pending.finish(interrupted()).await.is_err());
        let check = OutboxTransaction::begin(&db, TransactionMode::ReadOnly)?;
        assert_eq!(
            OutboxRow::from(key).read(&check).await?,
            StoredStringRecord::MissingKey
        );
        assert!(
            check
                .index(&format!("outbox_index:{provider_id}"))
                .await?
                .is_empty()
        );
        check.finish(Ok(())).await?;

        OutboxTransaction::update(
            key,
            OutboxMutation::Queue(EventStorageText::try_from(&payload)?),
        )
        .await?;
        let ack = OutboxTransaction::begin(&db, TransactionMode::ReadWrite)?;
        ack.apply(key, OutboxMutation::Remove).await?;
        assert!(ack.finish(interrupted()).await.is_err());
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [(event_id.clone(), payload)]
        );
        OutboxTransaction::update(key, OutboxMutation::Remove).await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn separate_browser_connections_cannot_lose_each_others_pending_events()
    -> anyhow::Result<()> {
        let provider_id = &StoreId::generate()?.to_string();
        let first = NookDatabase::open_nook_database().await?;
        let other = Rexie::builder("nook_db").version(2).build().await?;
        let a_id = EventId::from_sha256_hex(&"11".repeat(32))?;
        let one = EventStorageBytes::from(b"one".to_vec());
        let a = EventDbOutboxKey {
            provider_id,
            event_id: &a_id,
        };
        let b_id = EventId::from_sha256_hex(&"22".repeat(32))?;
        let two = EventStorageBytes::from(b"two".to_vec());
        let b = EventDbOutboxKey {
            provider_id,
            event_id: &b_id,
        };
        let c_id = EventId::from_sha256_hex(&"33".repeat(32))?;
        let three = EventStorageBytes::from(b"three".to_vec());
        let c = EventDbOutboxKey {
            provider_id,
            event_id: &c_id,
        };
        let write = |db: &Rexie| OutboxTransaction::begin(db, TransactionMode::ReadWrite);
        try_join(
            write(&first)?.publish(a, OutboxMutation::Queue(EventStorageText::try_from(&one)?)),
            write(&other)?.publish(b, OutboxMutation::Queue(EventStorageText::try_from(&two)?)),
        )
        .await?;
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [(a_id.clone(), one.clone()), (b_id.clone(), two.clone())]
        );
        try_join(
            write(&other)?.publish(a, OutboxMutation::Remove),
            write(&first)?.publish(
                c,
                OutboxMutation::Queue(EventStorageText::try_from(&three)?),
            ),
        )
        .await?;
        other.close();
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [(b_id.clone(), two.clone()), (c_id.clone(), three.clone())]
        );
        try_join(
            write(&first)?.publish(b, OutboxMutation::Remove),
            write(&first)?.publish(c, OutboxMutation::Remove),
        )
        .await?;
        assert!(NookDatabase::load_outbox(provider_id).await?.is_empty());
        Ok(())
    }
}
