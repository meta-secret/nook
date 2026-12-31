//! A single append or a complete trigger/checkpoint pair shares its index and frontier write.
use super::{
    AdmittedEventRow, AdmittedEventRows, EventString, PersistedEventIds, PreparedEventAppend,
    PreparedRemoteUnion, TransactionEvents,
};
use crate::NookError;
use nook_core::{EventGraph, EventId, EventStorageText, LocalEventBytes, LocalEventStore};
use serde::Serialize;
use std::slice;

/// Existing wire names may include corrupt rows. Preserve them verbatim during
/// an append until an admitted remote union explicitly retires those rows.
#[derive(Serialize)]
#[serde(untagged)]
enum IndexName<'a> {
    Persisted(&'a str),
    Appended(&'a EventId),
}

impl IndexName<'_> {
    fn record_key(&self, vault: super::VaultEventPersistence<'_>) -> String {
        match self {
            Self::Persisted(raw) => vault.event_key(raw),
            Self::Appended(id) => format!("event:{}:{id}", vault.store_id),
        }
    }
}

impl EventString<'_> {
    /// Derive both wire projections from the exact graph admitted in this transaction.
    async fn write_heads(&self, graph: &EventGraph) -> Result<Vec<EventId>, NookError> {
        let heads = graph.heads();
        self.put(
            &serde_json::to_string(&heads)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        Ok(heads)
    }
}

impl PreparedEventAppend<'_, '_> {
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
                let key = name.record_key(vault);
                EventString {
                    store: events,
                    key: &key,
                    context: "Epoch event",
                }
                .put(document)
                .await?;
                if let Err(at) =
                    index.binary_search_by(|existing| existing.record_key(vault).cmp(&key))
                {
                    index.insert(at, name);
                }
            }
            EventString {
                store: events,
                key: &vault.index_key(),
                context: "Epoch index",
            }
            .put(
                &serde_json::to_string(&index)
                    .map_err(|error| NookError::Serialization(error.to_string()))?,
            )
            .await?;
            EventString {
                store: projections,
                key: &vault.heads_key(),
                context: "Epoch heads",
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
                let value = EventStorageText::try_from(&bytes)
                    .map_err(|error| NookError::Serialization(error.to_string()))?;
                EventString {
                    store: events,
                    key: &IndexName::Appended(&event_id).record_key(vault),
                    context: "Remote event",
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
                context: "Remote event index",
            }
            .put(
                &serde_json::to_string(&ids)
                    .map_err(|error| NookError::Serialization(error.to_string()))?,
            )
            .await?;
            EventString {
                store: projections,
                key: &vault.heads_key(),
                context: "Remote event heads",
            }
            .write_heads(&graph)
            .await
        }
        .await;
        let heads = transaction.finish(publication).await?;
        Ok((heads, local))
    }
}
