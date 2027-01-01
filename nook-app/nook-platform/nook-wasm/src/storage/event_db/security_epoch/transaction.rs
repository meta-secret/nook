#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Contextual event rows and vault indexes within one live `IndexedDB` transaction.
use super::VaultEventPersistence;
use crate::NookDatabase;
use crate::NookError;
use crate::storage::event_db::{EventDbLoadLocalEventStoreFromStore, IndexedEvents};
use crate::storage::indexed_db::StoredStringRecord;
use nook_core::{EventId, LocalEventStore};
use rexie::{Store, Transaction, TransactionMode};
use std::collections::BTreeSet;

const STORE_EVENTS: &str = "events";
const STORE_PROJECTIONS: &str = "projections";

#[derive(Clone, Copy)]
pub(super) enum AppendKind {
    Single,
    EpochPair,
    Remote,
}
impl AppendKind {
    fn event_context(self) -> &'static str {
        match self {
            Self::Single => "Event store error",
            Self::EpochPair => "Epoch events store error",
            Self::Remote => "Remote events store error",
        }
    }
    fn projection_context(self) -> &'static str {
        match self {
            Self::Single => "Projection store error",
            Self::EpochPair => "Epoch projections store error",
            Self::Remote => "Remote projections store error",
        }
    }
    fn completion_context(self) -> &'static str {
        match self {
            Self::Single => "Event transaction completion error",
            Self::EpochPair => "Epoch transaction completion error",
            Self::Remote => "Remote event transaction completion error",
        }
    }
}

/// The connection stays alive through completion; stores cannot be substituted after admission.
pub(super) struct EventTransaction {
    _connection: NookDatabase,
    transaction: Transaction,
    pub(super) events: Store,
    pub(super) projections: Store,
    kind: AppendKind,
}
impl EventTransaction {
    pub(super) async fn begin(kind: AppendKind) -> Result<Self, NookError> {
        let connection = NookDatabase::open_nook_database().await?;
        let transaction = connection
            .transaction(
                &[STORE_EVENTS, STORE_PROJECTIONS],
                TransactionMode::ReadWrite,
            )
            .map_err(|error| NookError::IndexedDb(format!("Event transaction error: {error:?}")))?;
        let events = transaction.store(STORE_EVENTS).map_err(|error| {
            NookError::IndexedDb(format!("{}: {error:?}", kind.event_context()))
        })?;
        let projections = transaction.store(STORE_PROJECTIONS).map_err(|error| {
            NookError::IndexedDb(format!("{}: {error:?}", kind.projection_context()))
        })?;
        Ok(Self {
            _connection: connection,
            transaction,
            events,
            projections,
            kind,
        })
    }
    pub(super) async fn finish(
        self,
        publication: Result<Vec<EventId>, NookError>,
    ) -> Result<Vec<EventId>, NookError> {
        match publication {
            Ok(heads) => {
                self.complete().await?;
                Ok(heads)
            }
            Err(error) => {
                // A Rust error does not cancel requests already queued in IndexedDB.
                drop(self.transaction.abort().await);
                Err(error)
            }
        }
    }

    pub(super) async fn complete(self) -> Result<(), NookError> {
        self.transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("{}: {error:?}", self.kind.completion_context()))
            })?;
        Ok(())
    }
}
pub(super) struct EventString<'a> {
    pub(super) store: &'a Store,
    pub(super) key: &'a str,
    pub(super) context: &'static str,
}
pub(super) struct TransactionEvents<'a> {
    pub(super) store: &'a Store,
    pub(super) vault: VaultEventPersistence<'a>,
}
pub(super) struct PersistedEventIds<'a> {
    pub(super) ids: &'a [String],
}
impl EventString<'_> {
    pub(super) async fn read(&self) -> Result<StoredStringRecord, NookError> {
        let Self {
            store,
            key,
            context,
        } = *self;
        let key = serde_wasm_bindgen::to_value(key)
            .map_err(|error| NookError::IndexedDb(format!("{context} key error: {error:?}")))?;
        let value = store
            .get(key)
            .await
            .map_err(|error| NookError::IndexedDb(format!("{context} read error: {error:?}")))?;
        match value {
            None => Ok(StoredStringRecord::MissingKey),
            Some(value) if value.is_undefined() || value.is_null() => {
                Ok(StoredStringRecord::MissingKey)
            }
            Some(value) => serde_wasm_bindgen::from_value(value)
                .map(StoredStringRecord::Stored)
                .map_err(|error| {
                    NookError::IndexedDb(format!("{context} decode error: {error:?}"))
                }),
        }
    }
}
impl EventString<'_> {
    pub(super) async fn put(
        &self,
        value: &(impl serde::Serialize + ?Sized),
    ) -> Result<(), NookError> {
        let Self {
            store,
            key,
            context,
        } = *self;
        let key = serde_wasm_bindgen::to_value(key)
            .map_err(|error| NookError::IndexedDb(format!("{context} key error: {error:?}")))?;
        let value = serde_wasm_bindgen::to_value(value)
            .map_err(|error| NookError::IndexedDb(format!("{context} encode error: {error:?}")))?;
        store
            .put(&value, Some(&key))
            .await
            .map_err(|error| NookError::IndexedDb(format!("{context} write error: {error:?}")))?;
        Ok(())
    }
}
impl TransactionEvents<'_> {
    pub(super) async fn delete(&self, event_id: &str) -> Result<(), NookError> {
        let events = self.store;
        let store_id = self.vault.store_id;
        let key =
            serde_wasm_bindgen::to_value(&VaultEventPersistence::new(store_id).event_key(event_id))
                .map_err(|error| {
                    NookError::IndexedDb(format!("Remote event key error: {error:?}"))
                })?;
        events.delete(key).await.map_err(|error| {
            NookError::IndexedDb(format!("Remote event delete error: {error:?}"))
        })?;
        Ok(())
    }
}
impl PersistedEventIds<'_> {
    pub(super) fn removed(&self, accepted_ids: &[EventId]) -> Vec<String> {
        let accepted = accepted_ids.iter().collect::<BTreeSet<_>>();
        self.ids
            .iter()
            .filter(|raw| {
                raw.trim() != raw.as_str()
                    || !EventId::parse(raw).is_ok_and(|id| accepted.contains(&id))
            })
            .cloned()
            .collect()
    }
}
impl TransactionEvents<'_> {
    pub(super) async fn for_append(
        &self,
        event: &nook_core::VaultEvent,
    ) -> Result<IndexedEvents, NookError> {
        // A merge checkpoint must not certify a partial index, even if another tab
        // changed storage between selecting parents and opening this transaction.
        if event.body.operations.is_empty() && event.body.parents.len() > 1 {
            return self.strict().await;
        }
        self.load().await
    }

    pub(super) async fn strict(&self) -> Result<IndexedEvents, NookError> {
        NookDatabase::load_indexed_events(EventDbLoadLocalEventStoreFromStore {
            store: self.store,
            store_id: self.vault.store_id,
        })
        .await
    }

    pub(super) async fn load(&self) -> Result<IndexedEvents, NookError> {
        let events = self.store;
        let store_id = self.vault.store_id;
        let mut ids: Vec<String> = match (EventString {
            store: events,
            key: &VaultEventPersistence::new(store_id).index_key(),
            context: "Epoch index",
        })
        .read()
        .await?
        {
            StoredStringRecord::MissingKey => Vec::new(),
            StoredStringRecord::Stored(json) => serde_json::from_str(&json)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        };
        IndexedEvents::validate_physical_ids(&ids)?;
        ids.sort();
        let mut local = LocalEventStore::new();
        for raw_id in &ids {
            if let StoredStringRecord::Stored(bytes) = (EventString {
                store: events,
                key: &VaultEventPersistence::new(store_id).event_key(raw_id),
                context: "Epoch event",
            })
            .read()
            .await?
                && let Ok(event_id) = EventId::parse(raw_id)
            {
                local = local.put_event(nook_core::LocalEventWrite {
                    event_id,
                    bytes: bytes.into_bytes().into(),
                });
            }
        }
        Ok(IndexedEvents { ids, local })
    }
}

#[cfg(test)]
mod tests {
    use super::PersistedEventIds;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn remote_contraction_identifies_orphan_rows_for_deletion() -> anyhow::Result<()> {
        const RETAINED: &str = "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo";
        const QUARANTINED: &str = "sha256u:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let persisted = vec![
            RETAINED.to_owned(),
            QUARANTINED.to_owned(),
            format!(" {RETAINED}"),
            "unreadable".to_owned(),
        ];
        let accepted = vec![super::EventId::parse(RETAINED)?];
        assert_eq!(
            PersistedEventIds { ids: &persisted }.removed(&accepted),
            vec![
                QUARANTINED.to_owned(),
                format!(" {RETAINED}"),
                "unreadable".to_owned()
            ]
        );
        Ok(())
    }
}
