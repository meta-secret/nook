//! A provider outbox can contain several vaults. Only acknowledge entries
//! whose durable local bytes participated in this confirmed publication.
use super::{
    BTreeSet, EventId, EventStorageBytes, LocalEventBytes, ManifestWrite, NookDatabase, NookError,
    NookVaultManager,
};
use crate::EventDbRemoveOutboxEntry;
use nook_core::LocalEventStore;
pub(super) struct PublicationOrder<'a> {
    pub(super) local: &'a LocalEventStore,
    pub(super) order: Vec<EventId>,
}

pub(super) struct PendingManifest {
    pub(super) pending: BTreeSet<EventId>,
    pub(super) events: Vec<(EventId, EventStorageBytes)>,
}

impl PendingManifest {
    pub(super) fn prepare(
        plan: PublicationOrder<'_>,
        remote: &BTreeSet<EventId>,
        pending: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let mut events = Vec::new();
        let mut current = BTreeSet::new();
        for id in plan.order {
            if pending.contains(&id) {
                // Also confirm a listed pending event. A previous response may
                // have been lost after publishing but before acknowledgement.
                current.insert(id.clone());
            } else if remote.contains(&id) {
                continue;
            }
            let LocalEventBytes::Stored(bytes) = plan.local.get_bytes(&id) else {
                return Err(NookError::Database(format!("Local event {id} is missing")));
            };
            events.push((id, bytes));
        }

        Ok(Self {
            pending: current,
            events,
        })
    }
}

impl PendingManifest {
    pub(super) async fn publish(
        self,
        manager: &mut NookVaultManager,
        approved: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        let provider_id = manager.local_cache_ref();
        let location = manager.current_vault_location()?;
        manager
            .publish_events_at(
                &location,
                ManifestWrite {
                    approved,
                    events: &self.events,
                },
            )
            .await?;
        for id in self.pending {
            NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
                provider_id: &provider_id,
                event_id: id.as_str(),
            })
            .await?;
        }
        Ok(())
    }
}
