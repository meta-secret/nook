//! Provider outbox rows and their ordered index share one `IndexedDB` snapshot.
//! Overlapping read/write transactions serialize across browser connections.
use super::{
    EventDbOutboxKey, EventDbQueueOutboxEntry, EventDbRemoveOutboxEntry, NookDatabase, NookError,
    STORE_OUTBOX, StoredStringRecord,
};
use futures_util::future::try_join;
use rexie::{Rexie, Store, Transaction, TransactionMode};
use std::str;

enum OutboxMutation<'a> {
    Queue(&'a str),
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

    async fn index(&self, key: &str) -> Result<Vec<String>, NookError> {
        match self.read(key).await? {
            StoredStringRecord::MissingKey => Ok(Vec::new()),
            StoredStringRecord::Stored(json) => serde_json::from_str(&json)
                .map_err(|error| NookError::Serialization(error.to_string())),
        }
    }

    async fn rows(&self, provider_id: &str) -> Result<Vec<(String, Vec<u8>)>, NookError> {
        let ids = self.index(&format!("outbox_index:{provider_id}")).await?;
        let mut rows = Vec::with_capacity(ids.len());
        for event_id in ids {
            let key = NookDatabase::outbox_key(EventDbOutboxKey {
                provider_id,
                event_id: &event_id,
            });
            if let StoredStringRecord::Stored(text) = self.read(&key).await? {
                rows.push((event_id, text.into_bytes()));
            }
        }
        Ok(rows)
    }

    async fn apply(
        &self,
        key: EventDbOutboxKey<'_>,
        change: OutboxMutation<'_>,
    ) -> Result<(), NookError> {
        let index_key = format!("outbox_index:{}", key.provider_id);
        let row_key = NookDatabase::outbox_key(key);
        let mut ids = self.index(&index_key).await?;
        let indexed = ids.iter().any(|id| id == key.event_id);
        match change {
            OutboxMutation::Remove => ids.retain(|id| id != key.event_id),
            OutboxMutation::Queue(_) => {
                if !indexed {
                    ids.push(key.event_id.to_owned());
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
        let save_index = self.store.put(&index, Some(&index_key));
        match change {
            OutboxMutation::Queue(text) => {
                let value = encode(text)?;
                try_join(self.store.put(&value, Some(&row_key)), save_index)
                    .await
                    .map_err(|error| Self::error(&error))?;
            }
            OutboxMutation::Remove => {
                try_join(self.store.delete(row_key), save_index)
                    .await
                    .map_err(|error| Self::error(&error))?;
            }
        }
        Ok(())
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

impl NookDatabase {
    fn outbox_key(request: EventDbOutboxKey<'_>) -> String {
        format!("outbox:{}:{}", request.provider_id, request.event_id)
    }

    pub(crate) async fn queue_outbox_entry(
        request: EventDbQueueOutboxEntry<'_>,
    ) -> Result<(), NookError> {
        Self::checked_vault_event(request.bytes)?;
        Self::persist_outbox_entry(request).await
    }

    #[cfg(test)]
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
        let value = str::from_utf8(bytes)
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
    ) -> Result<Vec<(String, Vec<u8>)>, NookError> {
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
    use super::super::{
        EVENT_LOG_MODE_KEY, EventDbSaveHeads, EventDbSaveKeyEpoch, EventDbStoreDelete,
        SIGNING_SEED_KEY, STORE_VAULT, StoredKeyEpoch,
    };
    use super::*;
    use crate::IdbPutStringRequest;
    use crate::storage::checked_event_write::tests::EventFixture;
    use nook_core::{StoreId, StoredSigningSeed};
    use wasm_bindgen_test::*;
    use zeroize::Zeroizing;
    impl NookDatabase {
        /// Install an invalid historic row for corruption-handling tests only.
        pub(crate) async fn install_corrupt_event_fixture(
            request: crate::EventDbSaveEventBytes<'_>,
        ) -> Result<(), NookError> {
            use super::super::{EventDbStorePut, STORE_EVENTS};
            let crate::EventDbSaveEventBytes {
                store_id,
                event_id,
                bytes,
            } = request;
            let value =
                str::from_utf8(bytes).map_err(|_| NookError::invariant("Invalid fixture text"))?;
            Self::store_put(EventDbStorePut {
                store_name: STORE_EVENTS,
                key: &format!("event:{store_id}:{event_id}"),
                value,
            })
            .await?;
            let ids = serde_json::to_string(&[event_id])
                .map_err(|_| NookError::invariant("Invalid fixture index"))?;
            Self::store_put(EventDbStorePut {
                store_name: STORE_EVENTS,
                key: &format!("event_index:{store_id}"),
                value: &ids,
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

        // Synthetic pre-keyring row for the legacy reader.
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: SIGNING_SEED_KEY,
            value: "seed-material",
        })
        .await?;
        assert_eq!(
            NookDatabase::load_signing_seed().await?,
            StoredSigningSeed::Stored(Zeroizing::new("seed-material".to_owned()))
        );

        let store_id = "projection-round-trip";
        let heads = vec!["head-b".to_owned(), "head-a".to_owned()];
        NookDatabase::save_heads(EventDbSaveHeads {
            store_id,
            heads: &heads,
        })
        .await?;
        assert_eq!(NookDatabase::load_heads(store_id).await?, heads);
        NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id,
            epoch: "epoch-2",
        })
        .await?;
        assert_eq!(
            NookDatabase::load_key_epoch(store_id).await?,
            StoredKeyEpoch::Recorded("epoch-2".to_owned())
        );

        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: "drive",
            event_id: "event-2",
            bytes: &second.bytes,
        })
        .await?;
        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: "drive",
            event_id: "event-1",
            bytes: &first.bytes,
        })
        .await?;
        assert_eq!(
            NookDatabase::load_outbox("drive").await?,
            vec![
                ("event-2".to_owned(), second.bytes.clone()),
                ("event-1".to_owned(), first.bytes.clone()),
            ]
        );
        NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
            provider_id: "drive",
            event_id: "event-2",
        })
        .await?;
        assert_eq!(
            NookDatabase::load_outbox("drive").await?,
            vec![("event-1".to_owned(), first.bytes.clone())]
        );

        NookDatabase::clear_local_event_store(store_id).await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_OUTBOX,
            key: &NookDatabase::outbox_key(EventDbOutboxKey {
                provider_id: "drive",
                event_id: "event-1",
            }),
        })
        .await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_OUTBOX,
            key: "outbox_index:drive",
        })
        .await?;
        NookDatabase::store_delete(EventDbStoreDelete {
            store_name: STORE_VAULT,
            key: SIGNING_SEED_KEY,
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
        let event_id = "event";
        let fixture = EventFixture::new()?;
        for _ in 0..2 {
            NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
                provider_id,
                event_id,
                bytes: &fixture.bytes,
            })
            .await?;
        }
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [(event_id.to_owned(), fixture.bytes)]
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
        let key = NookDatabase::outbox_key(EventDbOutboxKey {
            provider_id,
            event_id,
        });
        assert_eq!(snapshot.read(&key).await?, StoredStringRecord::MissingKey);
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
        let key = EventDbOutboxKey {
            provider_id,
            event_id: "first",
        };
        let db = NookDatabase::open_nook_database().await?;
        let pending = OutboxTransaction::begin(&db, TransactionMode::ReadWrite)?;
        pending.apply(key, OutboxMutation::Queue("payload")).await?;
        let interrupted = || Err::<(), _>(NookError::Database("interrupted".to_owned()));
        assert!(pending.finish(interrupted()).await.is_err());
        let check = OutboxTransaction::begin(&db, TransactionMode::ReadOnly)?;
        assert_eq!(
            check.read(&NookDatabase::outbox_key(key)).await?,
            StoredStringRecord::MissingKey
        );
        assert!(
            check
                .index(&format!("outbox_index:{provider_id}"))
                .await?
                .is_empty()
        );
        check.finish(Ok(())).await?;

        OutboxTransaction::update(key, OutboxMutation::Queue("payload")).await?;
        let ack = OutboxTransaction::begin(&db, TransactionMode::ReadWrite)?;
        ack.apply(key, OutboxMutation::Remove).await?;
        assert!(ack.finish(interrupted()).await.is_err());
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [("first".to_owned(), b"payload".to_vec())]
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
        let a = EventDbOutboxKey {
            provider_id,
            event_id: "a",
        };
        let b = EventDbOutboxKey {
            provider_id,
            event_id: "b",
        };
        let c = EventDbOutboxKey {
            provider_id,
            event_id: "c",
        };
        let write = |db: &Rexie| OutboxTransaction::begin(db, TransactionMode::ReadWrite);
        try_join(
            write(&first)?.publish(a, OutboxMutation::Queue("one")),
            write(&other)?.publish(b, OutboxMutation::Queue("two")),
        )
        .await?;
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [
                ("a".to_owned(), b"one".to_vec()),
                ("b".to_owned(), b"two".to_vec())
            ]
        );
        try_join(
            write(&other)?.publish(a, OutboxMutation::Remove),
            write(&first)?.publish(c, OutboxMutation::Queue("three")),
        )
        .await?;
        other.close();
        assert_eq!(
            NookDatabase::load_outbox(provider_id).await?,
            [
                ("b".to_owned(), b"two".to_vec()),
                ("c".to_owned(), b"three".to_vec())
            ]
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
