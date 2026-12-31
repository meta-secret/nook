//! A single append or a complete trigger/checkpoint pair shares its index and frontier write.
use super::{
    AdmittedEventRow, AdmittedEventRows, EventString, PersistedEventIds, PreparedEventAppend,
    PreparedRemoteUnion, TransactionEvents,
};
use crate::NookError;
use nook_core::{EventGraph, EventId, LocalEventBytes, LocalEventStore};
use std::slice;

impl EventString<'_> {
    /// Derive both wire projections from the exact graph admitted in this transaction.
    async fn write_heads(&self, graph: &EventGraph) -> Result<Vec<String>, NookError> {
        let heads = graph
            .heads()
            .into_iter()
            .map(EventId::into_inner)
            .collect::<Vec<_>>();
        self.put(
            &serde_json::to_string(&heads)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        )
        .await?;
        Ok(heads)
    }
}

impl PreparedEventAppend<'_, '_> {
    pub(super) async fn commit(self) -> Result<Vec<String>, NookError> {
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
            for AdmittedEventRow { event_id, document } in rows {
                EventString {
                    store: events,
                    key: &vault.event_key(event_id.as_str()),
                    context: "Epoch event",
                }
                .put(document)
                .await?;
                if !ids.iter().any(|id| id == event_id.as_str()) {
                    ids.push(event_id.as_str().to_owned());
                }
            }
            ids.sort();
            EventString {
                store: events,
                key: &vault.index_key(),
                context: "Epoch index",
            }
            .put(
                &serde_json::to_string(&ids)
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
    pub(super) async fn commit(self) -> Result<(Vec<String>, LocalEventStore), NookError> {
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
                let value = String::from_utf8(Vec::<u8>::from(bytes))
                    .map_err(|error| NookError::Serialization(error.to_string()))?;
                EventString {
                    store: events,
                    key: &vault.event_key(event_id.as_str()),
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
