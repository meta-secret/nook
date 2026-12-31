//! A provider outbox can contain several vaults. Only acknowledge entries
//! whose durable local bytes participated in this confirmed publication.
use super::{
    BTreeSet, EventId, EventStorageBytes, LocalEventBytes, ManifestWrite, NookDatabase, NookError,
    NookVaultManager,
};
use crate::EventDbRemoveOutboxEntry;
use crate::manager::ProviderCacheRef;
use nook_core::{EventLogLocation, LocalEventStore, StorageMode};
use std::slice;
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
        let provider_id = ProviderCacheRef::from(&manager.storage.provider);
        let location = EventLogLocation::try_from(&manager.vault)?;
        let mut events = self.events.as_slice();
        // A first sequential publication can crash between a security trigger
        // and checkpoint. Establish a complete genesis floor before that risk.
        let genesis;
        let baseline = if approved.is_empty()
            && let Some((first, rest)) = events.split_first()
            && !rest.is_empty()
            && matches!(
                StorageMode::from(&manager.storage),
                StorageMode::GoogleDrive | StorageMode::ICloud
            ) {
            manager
                .publish_events_at(
                    &location,
                    ManifestWrite {
                        approved,
                        events: slice::from_ref(first),
                    },
                )
                .await?;
            genesis = BTreeSet::from([first.0.clone()]);
            events = rest;
            &genesis
        } else {
            approved
        };
        manager
            .publish_events_at(
                &location,
                ManifestWrite {
                    approved: baseline,
                    events,
                },
            )
            .await?;
        for id in self.pending {
            NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
                provider_id: (&provider_id).into(),
                event_id: id.as_str(),
            })
            .await?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::EventDbQueueOutboxEntry;
    use crate::manager::PreparedProvider;
    use nook_core::StoreId;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn rejected_publication_does_not_acknowledge_the_outbox() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.storage.provider = PreparedProvider::github_fixture("token", "fixture/pending")?;
        manager.vault.store_id = StoreId::generate()?.to_string();
        let provider_id = ProviderCacheRef::from(&manager.storage.provider);
        let id = EventId::from_sha256_hex(&"c2".repeat(32))?;
        let bytes = b"not a signed event".to_vec();
        NookDatabase::install_corrupt_outbox_fixture(EventDbQueueOutboxEntry {
            provider_id: (&provider_id).into(),
            event_id: id.as_str(),
            bytes: &bytes,
        })
        .await?;
        let pending = PendingManifest {
            pending: BTreeSet::from([id.clone()]),
            events: vec![(id.clone(), bytes.clone().into())],
        };
        assert!(matches!(
            pending.publish(&mut manager, &BTreeSet::new()).await,
            Err(NookError::Serialization(_))
        ));
        assert_eq!(
            NookDatabase::load_outbox((&provider_id).into()).await?,
            vec![(id.to_string(), bytes)]
        );
        NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
            provider_id: (&provider_id).into(),
            event_id: id.as_str(),
        })
        .await?;
        Ok(())
    }
}
