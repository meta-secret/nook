#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Contextual event rows and vault indexes within one live `IndexedDB` transaction.
use super::VaultEventPersistence;
use crate::NookDatabase;
use crate::NookError;
use crate::storage::error::StoreOperation;
use crate::storage::event_db::{EventDbLoadLocalEventStoreFromStore, IndexedEvents};
use crate::storage::indexed_db::{RecordContext, StoredStringRecord};
use nook_core::{EventId, LocalEventStore};
use rexie::{Store, Transaction, TransactionMode};
use std::{collections::BTreeSet, fmt};

const STORE_EVENTS: &str = "events";
const STORE_PROJECTIONS: &str = "projections";

#[derive(Clone, Copy, Debug)]
pub(super) enum AppendKind {
    Single,
    EpochPair,
    Remote,
}

#[derive(Debug)]
enum AppendPhase {
    Begin,
    Events,
    Projections,
    Completion,
}

#[derive(Debug)]
pub struct AppendOperation {
    kind: AppendKind,
    phase: AppendPhase,
}

impl AppendKind {
    fn at(self, phase: AppendPhase) -> StoreOperation {
        StoreOperation::Append(AppendOperation { kind: self, phase })
    }
}

impl fmt::Display for AppendOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use AppendKind::{EpochPair, Remote, Single};
        use AppendPhase::{Begin, Completion, Events, Projections};
        formatter.write_str(match (self.kind, &self.phase) {
            (_, Begin) => "Event transaction error",
            (Single, Events) => "Event store error",
            (Single, Projections) => "Projection store error",
            (Single, Completion) => "Event transaction completion error",
            (EpochPair, Events) => "Epoch events store error",
            (EpochPair, Projections) => "Epoch projections store error",
            (EpochPair, Completion) => "Epoch transaction completion error",
            (Remote, Events) => "Remote events store error",
            (Remote, Projections) => "Remote projections store error",
            (Remote, Completion) => "Remote event transaction completion error",
        })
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
            .map_err(|source| kind.at(AppendPhase::Begin).failed(source))?;
        let events = transaction
            .store(STORE_EVENTS)
            .map_err(|source| kind.at(AppendPhase::Events).failed(source))?;
        let projections = transaction
            .store(STORE_PROJECTIONS)
            .map_err(|source| kind.at(AppendPhase::Projections).failed(source))?;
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
                Err(error.abort_transaction(self.transaction).await)
            }
        }
    }

    pub(super) async fn complete(self) -> Result<(), NookError> {
        self.transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|source| self.kind.at(AppendPhase::Completion).failed(source))?;
        Ok(())
    }
}
pub(super) struct EventString<'a> {
    pub(super) store: &'a Store,
    pub(super) key: &'a str,
    pub(super) context: RecordContext,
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
            .map_err(|source| StoreOperation::RecordKey(context).failed(source))?;
        let value = store
            .get(key)
            .await
            .map_err(|source| StoreOperation::RecordRead(context).failed(source))?;
        match value {
            None => Ok(StoredStringRecord::MissingKey),
            Some(value) if value.is_undefined() || value.is_null() => {
                Ok(StoredStringRecord::MissingKey)
            }
            Some(value) => serde_wasm_bindgen::from_value(value)
                .map(StoredStringRecord::Stored)
                .map_err(|source| StoreOperation::RecordDecode(context).failed(source)),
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
            .map_err(|source| StoreOperation::RecordKey(context).failed(source))?;
        let value = serde_wasm_bindgen::to_value(value)
            .map_err(|source| StoreOperation::RecordEncode(context).failed(source))?;
        store
            .put(&value, Some(&key))
            .await
            .map_err(|source| StoreOperation::RecordWrite(context).failed(source))?;
        Ok(())
    }
}
impl TransactionEvents<'_> {
    pub(super) async fn delete(&self, event_id: &str) -> Result<(), NookError> {
        let events = self.store;
        let key = serde_wasm_bindgen::to_value(&self.vault.event_key(event_id))
            .map_err(|source| StoreOperation::RemoteEventKey.failed(source))?;
        events
            .delete(key)
            .await
            .map_err(|source| StoreOperation::RemoteEventDelete.failed(source))?;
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
        let mut ids: Vec<String> = match (EventString {
            store: events,
            key: &self.vault.index_key(),
            context: RecordContext::EpochIndex,
        })
        .read()
        .await?
        {
            StoredStringRecord::MissingKey => Vec::new(),
            StoredStringRecord::Stored(json) => serde_json::from_str(&json)?,
        };
        IndexedEvents::validate_physical_ids(&ids)?;
        ids.sort();
        let mut local = LocalEventStore::new();
        for raw_id in &ids {
            if let StoredStringRecord::Stored(bytes) = (EventString {
                store: events,
                key: &self.vault.event_key(raw_id),
                context: RecordContext::EpochEvent,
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
    use super::{AppendKind, AppendPhase, PersistedEventIds};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[test]
    fn append_diagnostics_keep_the_kind_and_failed_phase() {
        use nook_core::{LocalStoreFailure, NookFailure};
        use rexie::Error;

        for (kind, phase, expected) in [
            (
                AppendKind::Single,
                AppendPhase::Events,
                "IndexedDB error: Event store error",
            ),
            (
                AppendKind::EpochPair,
                AppendPhase::Projections,
                "IndexedDB error: Epoch projections store error",
            ),
            (
                AppendKind::Remote,
                AppendPhase::Completion,
                "IndexedDB error: Remote event transaction completion error",
            ),
        ] {
            let error = kind.at(phase).failed(Error::TransactioncommitFailed);
            assert_eq!(error.to_string(), expected);
            assert_eq!(
                NookFailure::from(&error),
                NookFailure::LocalStore(LocalStoreFailure::Transaction)
            );
        }
    }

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
