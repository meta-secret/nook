//! A durable S3 acknowledgement covers both immutable events and the publisher
//! pointer. The local graph, not an outbox row or a remote name, supplies bytes.
use super::{
    BTreeSet, EventDbRemoveOutboxEntry, EventId, EventStorageBytes, LocalEventBytes, NookDatabase,
    NookError, NookVaultManager, PreparedProvider, RemoteEventWrites,
};
use crate::storage::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest};
use crate::storage::event_store::RemoteEventStore;
use crate::storage::s3::S3Publication;
use nook_core::{EventLogLocation, LocalEventStore};

struct PendingManifest {
    pending: BTreeSet<EventId>,
    events: Vec<(EventId, EventStorageBytes)>,
}

impl PendingManifest {
    fn prepare(
        local: &LocalEventStore,
        remote: &BTreeSet<EventId>,
        pending: BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let mut events = Vec::new();
        let mut current = BTreeSet::new();
        for id in local.event_ids() {
            if pending.contains(&id) {
                // Also confirm a listed pending event. A previous response may
                // have been lost after publishing but before acknowledgement.
                current.insert(id.clone());
            } else if remote.contains(&id) {
                continue;
            }
            let LocalEventBytes::Stored(bytes) = local.get_bytes(&id) else {
                return Err(NookError::Database(format!("Local event {id} is missing")));
            };
            events.push((id, bytes));
        }
        RemoteEventWrites::new(&mut events).order()?;
        Ok(Self {
            pending: current,
            events,
        })
    }
}

impl NookVaultManager {
    pub(super) async fn flush_s3_manifest(&mut self) -> Result<(), NookError> {
        let location = self.current_vault_location()?;
        let remote = self.discover_provider_event_ids_at(&location).await?;
        let mut local = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
        let mut ids = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        if !remote.is_subset(&ids) {
            // Merge and project newly advertised security changes before a
            // local writer can publish into this namespace.
            self.merge_provider_inventory(&location, &remote).await?;
            local = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
            ids = local.event_ids().into_iter().collect();
        }
        let graph = local.load_graph(&self.vault.store_id)?;
        if !remote.is_empty() {
            graph.validate_manifest(&remote)?;
        }
        graph.validate_manifest(&ids)?;
        let provider_id = self.local_cache_ref();
        let pending = NookDatabase::load_outbox(&provider_id)
            .await?
            .into_iter()
            .map(|(id, _)| EventId::parse(&id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let batch = PendingManifest::prepare(&local, &remote, pending)?;
        self.publish_s3_events_at(&location, &batch.events).await?;
        for id in batch.pending {
            NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
                provider_id: &provider_id,
                event_id: id.as_str(),
            })
            .await?;
        }
        Ok(())
    }

    pub(in crate::manager) async fn publish_s3_events_at(
        &mut self,
        location: &EventLogLocation,
        events: &[(EventId, EventStorageBytes)],
    ) -> Result<(), NookError> {
        if events.is_empty() {
            return Ok(());
        }
        let publisher = self.unlocked_app_key()?;
        let PreparedProvider::Remote(remote) = &self.storage.provider else {
            return Err(NookError::Database(
                "S3 publication requires a prepared provider.".to_owned(),
            ));
        };
        let checked = events
            .iter()
            .map(|(event_id, bytes)| {
                CheckedEventWrite::parse(CheckedEventWriteRequest {
                    bytes: bytes.as_ref(),
                    event_id,
                    location,
                    provider: remote.label(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let placed = self.placed_for_write(remote, location).await?;
        let RemoteEventStore::S3(store) = remote.event_store(&placed).await? else {
            return Err(NookError::Database(
                "S3 publication requires the selected S3 namespace.".to_owned(),
            ));
        };
        let discovery = self
            .event_log
            .inventories
            .s3
            .inventory(remote.cache_ref(), location);
        store
            .publish_events(S3Publication {
                publisher: publisher.device_id(),
                events: &checked,
                discovery,
            })
            .await
    }
}
