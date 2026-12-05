//! A durable S3 acknowledgement covers both immutable events and the publisher
//! pointer. The local graph, not an outbox row or a remote name, supplies bytes.
use super::{
    BTreeSet, EventDbRemoveOutboxEntry, EventId, EventStorageBytes, LocalEventBytes, NookDatabase,
    NookError, NookVaultManager, PreparedProvider, RemoteEventWrites,
};
use crate::storage::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest};
use crate::storage::event_store::RemoteEventStore;
use crate::storage::s3::S3Publication;
use nook_core::{
    EventGraph, EventGraphDeviceAccess, EventGraphDeviceAccessRequest, EventLogLocation, KeyEpoch,
    LocalEventStore, MultiDeviceError, ProjectionEpoch, S3RequestFailure, VaultMetaGraphProjection,
    VaultMetaState, VaultPlacement, VaultProjection, VaultType,
};

pub(in crate::manager) struct ManifestWrite<'a> {
    pub(in crate::manager) approved: &'a BTreeSet<EventId>,
    pub(in crate::manager) events: &'a [(EventId, EventStorageBytes)],
}

struct PendingManifest {
    pending: BTreeSet<EventId>,
    events: Vec<(EventId, EventStorageBytes)>,
}

impl PendingManifest {
    fn prepare(
        local: &LocalEventStore,
        remote: &BTreeSet<EventId>,
        pending: &BTreeSet<EventId>,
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
        let result = match self.publish_vault_manifest(&location).await {
            Err(NookError::S3Request(S3RequestFailure::ManifestConflict)) => {
                // A competing publisher advanced beyond the admitted set.
                // Re-read every security boundary once, then leave durable retry to sync.
                self.publish_vault_manifest(&location).await
            }
            result => result,
        };
        self.event_log.inventories.s3.finish_operation(&location);
        result
    }

    async fn publish_vault_manifest(
        &mut self,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        let remote = self.discover_provider_event_ids_at(location).await?;
        let inventory = super::VaultEventPersistence::new(&self.vault.store_id)
            .inventory()
            .await?;
        if !remote.is_subset(&inventory.available()) {
            // Merge and project newly advertised security changes before a
            // local writer can publish into this namespace.
            self.merge_provider_inventory(location, &remote).await?;
        }
        let local = NookDatabase::load_local_event_store_strict(&self.vault.store_id).await?;
        let ids = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        let graph = local.load_graph(&self.vault.store_id)?;
        if !remote.is_empty() {
            graph.validate_manifest(&remote)?;
            self.admit_s3_manifest(location).await?;
        }
        graph.validate_manifest(&ids)?;
        let provider_id = self.local_cache_ref();
        let pending = NookDatabase::load_outbox(&provider_id)
            .await?
            .into_iter()
            .map(|(id, _)| EventId::parse(&id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let batch = PendingManifest::prepare(&local, &remote, &pending)?;
        if batch.events.is_empty() {
            return Ok(());
        }
        self.authorize_manifest_writer(&graph).await?;
        self.publish_s3_events_at(
            location,
            ManifestWrite {
                approved: &remote,
                events: &batch.events,
            },
        )
        .await?;
        for id in batch.pending {
            NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
                provider_id: &provider_id,
                event_id: id.as_str(),
            })
            .await?;
        }
        Ok(())
    }

    async fn authorize_manifest_writer(&mut self, graph: &EventGraph) -> Result<(), NookError> {
        let publisher = self.unlocked_app_key()?;
        let signing_key = self.ensure_signing_identity().await?.public_key();
        let projection = VaultProjection::from_graph(graph, &self.vault.store_id)?;
        if !matches!(&projection.epoch, ProjectionEpoch::Current(KeyEpoch(epoch)) if epoch.as_str() == self.event_log.key_epoch)
            || graph
                .authorized_roster()?
                .revoked
                .contains(publisher.app_id())
        {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        let authorized = match self.vault.architecture.vault_type {
            VaultType::Simple => {
                EventGraphDeviceAccess::new(graph).has_access(&EventGraphDeviceAccessRequest {
                    expected_device_id: publisher.app_id(),
                    expected_public_key: &publisher.public_key(),
                    expected_signing_public_key: &signing_key,
                })?
            }
            VaultType::Sentinel => {
                let mut state = VaultMetaState::default();
                VaultMetaGraphProjection::new(graph).materialize(&mut state)?;
                state
                    .sentinel_participants
                    .get(publisher.app_id())
                    .is_some_and(|participant| {
                        participant.encryption_public_key == publisher.public_key()
                            && participant.signing_public_key == signing_key
                    })
            }
        };
        if !authorized {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        Ok(())
    }

    pub(in crate::manager) async fn admit_s3_manifest(
        &self,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        let PreparedProvider::Remote(remote) = &self.storage.provider else {
            return Err(NookError::Database(
                "Missing prepared S3 provider.".to_owned(),
            ));
        };
        let VaultPlacement::Filed(placed) = remote.placement(location).await? else {
            return Err(NookError::Database("Missing S3 namespace.".to_owned()));
        };
        let RemoteEventStore::S3(store) = remote.event_store(&placed).await? else {
            return Err(NookError::Database("Missing S3 manifest store.".to_owned()));
        };
        let snapshot = self
            .event_log
            .inventories
            .s3
            .snapshot(&remote.cache_ref(), location)?;
        snapshot.admit(&store).await
    }

    pub(in crate::manager) async fn publish_s3_events_at(
        &mut self,
        location: &EventLogLocation,
        write: ManifestWrite<'_>,
    ) -> Result<(), NookError> {
        let ManifestWrite { approved, events } = write;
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
                approved,
            })
            .await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::VaultPull;
    use super::*;
    use crate::test_fixtures::WasmFixture;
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
    async fn manifest_retries_confirmed_pending_and_repairs_only_this_vault() -> anyhow::Result<()>
    {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|_| anyhow::anyhow!("clean fixture"))?;
        manager
            .finish_pin_device_protection("manifest-pin-fixture".to_owned())
            .await
            .map_err(|_| anyhow::anyhow!("protect fixture"))?;
        manager.initialize_genesis_vault(&manager.device_identity()?)?;
        manager.vault.store_id = StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        let local = NookDatabase::load_local_event_store_strict(&manager.vault.store_id).await?;
        let graph = local.load_graph(&manager.vault.store_id)?;
        manager.authorize_manifest_writer(&graph).await?;
        let id = local
            .event_ids()
            .pop()
            .ok_or_else(|| anyhow::anyhow!("missing genesis"))?;
        let other = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
        let listed = BTreeSet::from([id.clone()]);
        let queued = BTreeSet::from([other, id.clone()]);
        let retry = PendingManifest::prepare(&local, &listed, &queued)?;
        assert_eq!(retry.pending, listed);
        let repair = PendingManifest::prepare(&local, &BTreeSet::new(), &BTreeSet::new())?;
        assert_eq!(retry.events, repair.events);
        assert_eq!(repair.events.len(), 1);
        assert!(repair.pending.is_empty());
        assert!(
            PendingManifest::prepare(&local, &listed, &BTreeSet::new())?
                .events
                .is_empty()
        );
        // This local-only edit was never queued. An unchanged remote genesis
        // still requires repair when a later session re-enters manual sync.
        manager
            .set_vault_name("Durable edit")
            .await
            .map_err(|_| anyhow::anyhow!("rename fixture"))?;
        manager.storage.provider = PreparedProvider::s3_fixture(WasmFixture::s3_connection()?);
        let location = manager.current_vault_location()?;
        assert!(
            NookDatabase::load_outbox(&manager.local_cache_ref())
                .await?
                .is_empty()
        );
        let outcome = manager.merge_provider_inventory(&location, &listed).await?;
        assert!(matches!(outcome, VaultPull::ManifestRepair));
        manager.event_log.key_epoch.clear();
        assert!(manager.authorize_manifest_writer(&graph).await.is_err());
        manager.clear_vault_keys();
        assert!(matches!(
            outcome.finish(&mut manager).await,
            Err(NookError::Encryption(_))
        ));
        manager
            .delete_local_browser_data()
            .await
            .map_err(|_| anyhow::anyhow!("clear fixture"))?;
        Ok(())
    }
}
