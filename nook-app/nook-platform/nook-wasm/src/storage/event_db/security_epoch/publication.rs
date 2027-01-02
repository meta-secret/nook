//! A single append or a complete trigger/checkpoint pair shares its index and frontier write.
use super::super::indexed_events::IndexName;
use super::{
    AdmittedEventRow, AdmittedEventRows, EventString, PersistedEventIds, PreparedEventAppend,
    PreparedRemoteUnion, TransactionEvents,
};
use crate::NookError;
use crate::storage::StorageError;
use crate::storage::indexed_db::RecordContext;
use nook_core::{EventGraph, EventId, EventStorageText, LocalEventBytes, LocalEventStore};
use std::slice;

impl EventString<'_> {
    /// Derive both wire projections from the exact graph admitted in this transaction.
    async fn write_heads(&self, graph: &EventGraph) -> Result<Vec<EventId>, NookError> {
        let heads = graph.heads();
        self.put(&serde_json::to_string(&heads).map_err(NookError::JsonEncoding)?)
            .await?;
        Ok(heads)
    }
}

impl PreparedEventAppend<'_> {
    pub(super) async fn commit(self) -> Result<Vec<EventId>, NookError> {
        let Self {
            vault,
            transaction,
            mut ids,
            graph,
            entries,
        } = self;
        let events = &transaction.events;
        let projections = &transaction.projections;

        let publication = async {
            let rows = match &entries {
                AdmittedEventRows::Single(row) => slice::from_ref(row),
                AdmittedEventRows::EpochPair(pair) => pair.as_slice(),
            };
            ids.sort();
            let mut index = ids
                .iter()
                .map(|id| IndexName::Persisted(id))
                .collect::<Vec<_>>();
            for AdmittedEventRow { event_id, document } in rows {
                let name = IndexName::Appended(event_id);
                let key = name.record_key(vault.store_id);
                EventString {
                    store: events,
                    key: &key,
                    context: RecordContext::EpochEvent,
                }
                .put(document)
                .await?;
                if let Err(at) =
                    index.binary_search_by(|existing| existing.record_key(vault.store_id).cmp(&key))
                {
                    index.insert(at, name);
                }
            }
            EventString {
                store: events,
                key: &vault.index_key(),
                context: RecordContext::EpochIndex,
            }
            .put(&serde_json::to_string(&index).map_err(NookError::JsonEncoding)?)
            .await?;
            EventString {
                store: projections,
                key: &vault.heads_key(),
                context: RecordContext::EpochHeads,
            }
            .write_heads(&graph)
            .await
        }
        .await;
        transaction.finish(publication).await
    }
}
impl PreparedRemoteUnion<'_> {
    pub(super) async fn commit(self) -> Result<(Vec<EventId>, LocalEventStore), NookError> {
        let Self {
            vault,
            transaction,
            persisted_ids,
            imported,
            local,
            graph,
        } = self;
        let events = &transaction.events;
        let projections = &transaction.projections;
        let publication = async {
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
                let value = EventStorageText::try_from(&bytes).map_err(StorageError::EventText)?;
                EventString {
                    store: events,
                    key: &IndexName::Appended(&event_id).record_key(vault.store_id),
                    context: RecordContext::RemoteEvent,
                }
                .put(&value)
                .await?;
            }
            let ids = local.event_ids();
            for event_id in (PersistedEventIds {
                ids: &persisted_ids,
            })
            .removed(&ids)
            {
                TransactionEvents {
                    store: events,
                    vault,
                }
                .delete(&event_id)
                .await?;
            }
            EventString {
                store: events,
                key: &vault.index_key(),
                context: RecordContext::RemoteEventIndex,
            }
            .put(&serde_json::to_string(&ids).map_err(NookError::JsonEncoding)?)
            .await?;
            EventString {
                store: projections,
                key: &vault.heads_key(),
                context: RecordContext::RemoteEventHeads,
            }
            .write_heads(&graph)
            .await
        }
        .await;
        let heads = transaction.finish(publication).await?;
        Ok((heads, local))
    }
}
