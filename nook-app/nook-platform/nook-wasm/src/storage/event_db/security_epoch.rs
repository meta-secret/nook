#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Transaction-bound persistence for admitted event graphs.
use crate::NookError;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::storage::indexed_db::StoredStringRecord;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use nook_core::GenesisImportRequest;
use nook_core::LocalEventBytes;
use nook_core::{EventGraph, EventId, LocalEventStore};
use std::collections::BTreeSet;
mod append_graph;
mod inventory;
use append_graph::VaultAppendGraph;
pub(crate) use inventory::{InventoryCoverage, LocalInventory};
mod requests;
mod transaction;
pub(crate) use requests::{EpochPairAppend, EventAppend, RemoteEventUnion};
use transaction::{
    AppendKind, EventString, EventTransaction, PersistedEventIds, TransactionEvents,
};
/// Vault scope only. Admission and commit remain private to each operation.
#[derive(Clone, Copy)]
pub(crate) struct VaultEventPersistence<'a> {
    store_id: &'a str,
}
struct EventBytes<'a> {
    event_id: EventId,
    bytes: &'a [u8],
}
/// Graph admission binds these entries to this exact live transaction.
/// Serialized bytes remain the caller's supplied bytes, as before this migration.
///
/// The prepared capability is not part of the public WASM or Rust surface.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::event_db::security_epoch::PreparedEventAppend;
/// ```
struct PreparedEventAppend<'a, 'b> {
    vault: VaultEventPersistence<'a>,
    transaction: EventTransaction,
    ids: Vec<String>,
    graph: EventGraph,
    entries: Vec<EventBytes<'b>>,
}
/// Remote admission likewise cannot be constructed by an external caller.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::event_db::security_epoch::PreparedRemoteUnion;
/// ```
struct PreparedRemoteUnion<'a> {
    vault: VaultEventPersistence<'a>,
    transaction: EventTransaction,
    persisted_ids: Vec<String>,
    imported: Vec<EventId>,
    local: LocalEventStore,
    graph: EventGraph,
    heads: Vec<String>,
}
impl<'a> VaultEventPersistence<'a> {
    #[must_use]
    pub(crate) fn new(store_id: &'a str) -> Self {
        Self { store_id }
    }
    fn event_key(&self, event_id: &str) -> String {
        format!("event:{}:{event_id}", self.store_id)
    }
    fn index_key(&self) -> String {
        format!("event_index:{}", self.store_id)
    }
    fn heads_key(&self) -> String {
        format!("event_heads:{}", self.store_id)
    }
    pub(crate) async fn append(&self, request: EventAppend<'_>) -> Result<Vec<String>, NookError> {
        self.prepare_append(request).await?.commit().await
    }
    /// The signal represents loss of the protected extension session. Keep the
    /// check in the transaction that writes the event, its index, and its heads.
    pub(crate) async fn append_while_unlocked(
        &self,
        request: EventAppend<'_>,
        signal: &web_sys::AbortSignal,
    ) -> Result<Vec<String>, NookError> {
        self.prepare_append(request)
            .await?
            .commit_with_signal(Some(signal))
            .await
    }
    pub(crate) async fn append_epoch_pair(
        &self,
        request: EpochPairAppend<'_>,
    ) -> Result<Vec<String>, NookError> {
        self.prepare_pair(request).await?.commit().await
    }
    pub(crate) async fn union_remote(
        &self,
        request: RemoteEventUnion<'_>,
    ) -> Result<(Vec<String>, LocalEventStore), NookError> {
        self.prepare_union(request).await?.commit().await
    }
    /// Verify the advertised graph inside the same transaction as the union.
    pub(crate) async fn union_manifest(
        &self,
        request: RemoteEventUnion<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<(Vec<String>, LocalEventStore), NookError> {
        let prepared = self.prepare_union(request).await?;
        prepared.graph.validate_manifest(ids)?;
        prepared.commit().await
    }
    /// Admit a listed vault against the same local/remote graph that this
    /// transaction will commit. A rejected grant writes no encrypted events.
    pub(crate) async fn union_for_vault_open<T>(
        &self,
        request: RemoteEventUnion<'_>,
        authorize: impl FnOnce(&EventGraph) -> Result<T, NookError>,
    ) -> Result<(Vec<String>, T), NookError> {
        let prepared = self.prepare_union(request).await?;
        let access = authorize(&prepared.graph)?;
        let (heads, _) = prepared.commit().await?;
        Ok((heads, access))
    }
    async fn prepare_append<'b>(
        &self,
        request: EventAppend<'b>,
    ) -> Result<PreparedEventAppend<'a, 'b>, NookError> {
        let transaction = EventTransaction::begin(AppendKind::Single).await?;
        let (ids, local) = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .load()
        .await?;
        let graph = VaultAppendGraph::load(&local, self.store_id)?;
        let (graph, event_id) = graph.insert(request.event)?;
        Ok(PreparedEventAppend {
            vault: *self,
            transaction,
            ids,
            graph,
            entries: vec![EventBytes {
                event_id,
                bytes: request.bytes,
            }],
        })
    }
    async fn prepare_pair<'b>(
        &self,
        request: EpochPairAppend<'b>,
    ) -> Result<PreparedEventAppend<'a, 'b>, NookError> {
        let transaction = EventTransaction::begin(AppendKind::EpochPair).await?;
        let (ids, local) = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .load()
        .await?;
        let graph = VaultAppendGraph::load(&local, self.store_id)?;
        let (graph, trigger_id, checkpoint_id) = graph.insert_pair(request)?;
        Ok(PreparedEventAppend {
            vault: *self,
            transaction,
            ids,
            graph,
            entries: vec![
                EventBytes {
                    event_id: trigger_id,
                    bytes: request.trigger.bytes,
                },
                EventBytes {
                    event_id: checkpoint_id,
                    bytes: request.checkpoint.bytes,
                },
            ],
        })
    }
    async fn prepare_union<'b>(
        &self,
        request: RemoteEventUnion<'b>,
    ) -> Result<PreparedRemoteUnion<'a>, NookError> {
        let store_id = self.store_id;
        let remote_events = request.events;
        let transaction = EventTransaction::begin(AppendKind::Remote).await?;
        let (persisted_ids, mut local) = TransactionEvents {
            store: &transaction.events,
            vault: *self,
        }
        .load()
        .await?;
        let typed_events = remote_events
            .iter()
            .map(|(event_id, bytes)| (event_id.clone(), bytes.clone().into()))
            .collect::<Vec<_>>();
        let (heads, imported) = match local.union_remote(nook_core::LocalRemoteUnion {
            remote_events: &typed_events,
            store_id,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok((outcome.heads, outcome.imported))
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;
        let graph = local.load_graph(store_id)?;
        if !nook_core::VaultProjection::from_graph(&graph, store_id)?
            .security_conflicts
            .is_empty()
        {
            return Err(NookError::Database(
                "Remote events conflict with a concurrent security transition.".to_owned(),
            ));
        }
        Ok(PreparedRemoteUnion {
            vault: *self,
            transaction,
            persisted_ids,
            imported,
            local,
            graph,
            heads,
        })
    }
}
impl PreparedEventAppend<'_, '_> {
    async fn commit(self) -> Result<Vec<String>, NookError> {
        self.commit_with_signal(None).await
    }

    async fn commit_with_signal(
        self,
        signal: Option<&web_sys::AbortSignal>,
    ) -> Result<Vec<String>, NookError> {
        let Self {
            vault,
            transaction,
            mut ids,
            graph,
            entries,
        } = self;
        let store_id = vault.store_id;
        if signal.is_some_and(web_sys::AbortSignal::aborted) {
            return Err(transaction.abort_locked_import().await);
        }
        let events = &transaction.events;
        let projections = &transaction.projections;

        for EventBytes { event_id, bytes } in entries {
            let value = String::from_utf8(Vec::<u8>::from(bytes))
                .map_err(|error| NookError::Serialization(error.to_string()))?;
            EventString {
                store: events,
                key: &VaultEventPersistence::new(store_id).event_key(event_id.as_str()),
                context: "Epoch event",
            }
            .put(&value)
            .await?;
            if !ids.iter().any(|id| id == event_id.as_str()) {
                ids.push(event_id.as_str().to_owned());
            }
        }
        ids.sort();
        EventString {
            store: events,
            key: &VaultEventPersistence::new(store_id).index_key(),
            context: "Epoch index",
        }
        .put(
            &serde_json::to_string(&ids)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        let heads = graph
            .heads()
            .into_iter()
            .map(EventId::into_inner)
            .collect::<Vec<_>>();
        EventString {
            store: projections,
            key: &VaultEventPersistence::new(store_id).heads_key(),
            context: "Epoch heads",
        }
        .put(
            &serde_json::to_string(&heads)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        // This is the last JS turn before IndexedDB can commit these writes. An abort
        // rolls back every store together, including any already queued puts.
        if signal.is_some_and(web_sys::AbortSignal::aborted) {
            return Err(transaction.abort_locked_import().await);
        }
        transaction.complete().await?;
        Ok(heads)
    }
}
impl PreparedRemoteUnion<'_> {
    async fn commit(self) -> Result<(Vec<String>, LocalEventStore), NookError> {
        let Self {
            vault,
            transaction,
            persisted_ids,
            imported,
            local,
            graph: _,
            heads,
        } = self;
        let store_id = vault.store_id;
        let events = &transaction.events;
        let projections = &transaction.projections;
        // The domain excludes quarantined, pending security and already stored rows.
        // A missing indexed body is an addition and must be written again.
        for event_id in imported {
            let bytes = match local.get_bytes(&event_id) {
                LocalEventBytes::Stored(bytes) => bytes,
                LocalEventBytes::UnknownEvent => {
                    return Err(NookError::Database(
                        "Admitted remote event bytes are missing.".to_owned(),
                    ));
                }
            };
            let value = String::from_utf8(Vec::<u8>::from(bytes))
                .map_err(|error| NookError::Serialization(error.to_string()))?;
            EventString {
                store: events,
                key: &VaultEventPersistence::new(store_id).event_key(event_id.as_str()),
                context: "Remote event",
            }
            .put(&value)
            .await?;
        }
        let mut ids = local
            .event_ids()
            .into_iter()
            .map(|event_id| event_id.as_str().to_owned())
            .collect::<Vec<_>>();
        ids.sort();
        for event_id in (PersistedEventIds {
            ids: &persisted_ids,
        })
        .removed(&ids)
        {
            TransactionEvents {
                store: events,
                vault: VaultEventPersistence::new(store_id),
            }
            .delete(&event_id)
            .await?;
        }
        EventString {
            store: events,
            key: &VaultEventPersistence::new(store_id).index_key(),
            context: "Remote event index",
        }
        .put(
            &serde_json::to_string(&ids)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        EventString {
            store: projections,
            key: &VaultEventPersistence::new(store_id).heads_key(),
            context: "Remote event heads",
        }
        .put(
            &serde_json::to_string(&heads)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        transaction.complete().await?;
        Ok((heads, local))
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser;
