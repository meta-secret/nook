//! Acknowledge only complete publication under a freshly verified signed graph.
//! The local graph supplies bytes, including after an interrupted upload.
use super::outbox::{PendingManifest, PublicationOrder};
use super::{
    BTreeSet, EventId, EventStorageBytes, NookDatabase, NookError, NookVaultManager,
    PreparedProvider, PullPurpose,
};
use crate::manager::ManagerError;
use crate::manager::ProviderCacheRef;
use crate::manager::prepared_provider::{CloudPublication, NativeAdmission};
use crate::storage::checked_event_write::{CheckedEventWrite, CheckedEventWriteRequest};
use crate::storage::event_db::StoredKeyEpoch;
use crate::storage::event_store::RemoteEventStore;
use crate::storage::s3::S3Publication;
use nook_core::{
    EventGraph, EventGraphDeviceAccess, EventGraphDeviceAccessRequest, EventLogLocation, KeyEpoch,
    MultiDeviceError, NativeHistory, ProjectionEpoch, StorageMode, VaultMetaGraphProjection,
    VaultMetaState, VaultPlacement, VaultProjection, VaultType,
};
use std::borrow::Cow;

pub(in crate::manager) struct ManifestWrite<'a> {
    pub(in crate::manager) approved: &'a BTreeSet<EventId>,
    pub(in crate::manager) events: &'a [(EventId, EventStorageBytes)],
}

impl NookVaultManager {
    pub(super) async fn flush_manifest(&mut self) -> Result<(), NookError> {
        let location = EventLogLocation::try_from(&self.vault)?;
        let result = match self.publish_vault_manifest(&location).await {
            Err(error) if error.is_publication_conflict() => {
                // A competing publisher advanced beyond the admitted set.
                // Re-read every security boundary once, then leave durable retry to sync.
                self.publish_vault_manifest(&location)
                    .await
                    .map_err(|retry| {
                        NookError::from(ManagerError::PublicationRetry {
                            retry: Box::new(retry),
                            conflict: Box::new(error),
                        })
                    })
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
        let inventory = super::VaultEventPersistence::from(self.vault.store_id.as_str())
            .inventory()
            .await?;
        if !remote.iter().all(|id| inventory.bodies.contains_key(id)) {
            // Merge and project newly advertised security changes before a
            // local writer can publish into this namespace.
            self.merge_provider_inventory(&remote, PullPurpose::Sync)
                .await?;
        }
        let local = NookDatabase::load_local_event_store_strict(&self.vault.store_id).await?;
        let graph = local.load_graph(&self.vault.store_id)?;
        let plan = graph.native_publication(&remote)?;
        match plan.state {
            NativeHistory::Complete => {
                if !remote.is_empty() {
                    self.admit_manifest(location, &remote).await?;
                }
            }
            NativeHistory::RepairEpochPair { visible } => {
                if !matches!(
                    StorageMode::from(&self.storage),
                    StorageMode::GoogleDrive | StorageMode::ICloud
                ) {
                    return Err(NookError::Event(
                        nook_core::EventError::IncompleteEventManifest,
                    ));
                }
                self.vault.crypto.get()?;
                let super::LocalEventBytes::Stored(expected) = local.get_bytes(&visible) else {
                    return Err(NookError::Event(
                        nook_core::EventError::IncompleteEventManifest,
                    ));
                };
                let super::RemoteEventRead::Retrieved(actual) =
                    self.read_provider_event_at(location, &visible).await?
                else {
                    return Err(NookError::Event(
                        nook_core::EventError::IncompleteEventManifest,
                    ));
                };
                if actual != expected {
                    return Err(NookError::Event(
                        nook_core::EventError::IncompleteEventManifest,
                    ));
                }
            }
        }
        let provider_id = ProviderCacheRef::from(&self.storage.provider);
        let pending = provider_id
            .load_outbox()
            .await?
            .into_iter()
            .map(|event| event.event_id)
            .collect::<BTreeSet<_>>();
        let batch = PendingManifest::prepare(
            PublicationOrder {
                local: &local,
                order: plan.order,
            },
            &remote,
            &pending,
        )?;
        if batch.events.is_empty() {
            return Ok(());
        }
        self.authorize_manifest_writer(&graph).await?;
        batch.publish(self, &remote).await
    }

    async fn authorize_manifest_writer(&mut self, graph: &EventGraph) -> Result<(), NookError> {
        let publisher = self.unlocked_app_key()?;
        let signing_key =
            nook_core::DeviceSigningPublicKey::from(&self.ensure_signing_identity().await?);
        let projection = VaultProjection::from_graph(graph, &self.vault.store_id)?;
        if !matches!((&projection.epoch, &self.event_log.key_epoch), (ProjectionEpoch::Current(KeyEpoch(epoch)), StoredKeyEpoch::Recorded(current)) if epoch == current)
            || graph
                .authorized_roster()?
                .revoked
                .contains(publisher.app_id())
        {
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        let authorized = match self.vault.architecture.vault_type {
            VaultType::Simple => {
                EventGraphDeviceAccess::from(graph).has_access(&EventGraphDeviceAccessRequest {
                    expected_device_id: publisher.app_id(),
                    expected_public_key: &publisher.public_key(),
                    expected_signing_public_key: &signing_key,
                })?
            }
            VaultType::Sentinel => {
                let mut state = VaultMetaState::default();
                VaultMetaGraphProjection::from(graph).materialize(&mut state)?;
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
            return Err(MultiDeviceError::KeyringEnrollmentRequired.into());
        }
        Ok(())
    }

    pub(in crate::manager) async fn admit_manifest(
        &mut self,
        location: &EventLogLocation,
        ids: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        let PreparedProvider::Remote(remote) = &self.storage.provider else {
            return Err(NookError::Database(
                "Missing prepared cloud provider.".to_owned(),
            ));
        };
        let VaultPlacement::Filed(placed) = remote.placement(location).await? else {
            return Err(NookError::Database("Missing cloud namespace.".to_owned()));
        };
        if StorageMode::from(remote) != StorageMode::S3 {
            let device = self.checkpoint_device()?;
            return self
                .event_log
                .inventories
                .admit_native(NativeAdmission {
                    remote,
                    device,
                    placed: &placed,
                    ids,
                })
                .await;
        }
        let RemoteEventStore::S3(store) = remote.event_store(&placed).await? else {
            return Err(NookError::Database("Missing S3 manifest store.".to_owned()));
        };
        let snapshot = self
            .event_log
            .inventories
            .s3
            .snapshot(&ProviderCacheRef::from(remote), location)?;
        snapshot.admit(&store).await
    }

    pub(in crate::manager) async fn publish_events_at(
        &mut self,
        location: &EventLogLocation,
        write: ManifestWrite<'_>,
    ) -> Result<(), NookError> {
        let ManifestWrite { approved, events } = write;
        if events.is_empty() {
            return Ok(());
        }
        let PreparedProvider::Remote(remote) = &self.storage.provider else {
            return Err(NookError::Database(
                "Publication requires a prepared provider.".to_owned(),
            ));
        };
        let checked = events
            .iter()
            .map(|(event_id, bytes)| {
                CheckedEventWrite::try_from(CheckedEventWriteRequest {
                    bytes: Cow::Borrowed(bytes),
                    event_id,
                    location,
                    provider: remote.into(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let publisher = self.unlocked_app_key()?;
        let placed = self.placed_for_write(remote, location).await?;
        if StorageMode::from(remote) != StorageMode::S3 {
            return self
                .event_log
                .inventories
                .publish_native(CloudPublication {
                    device: &publisher,
                    remote,
                    placed: &placed,
                    approved,
                    events: &checked,
                })
                .await;
        }
        let RemoteEventStore::S3(store) = remote.event_store(&placed).await? else {
            return Err(NookError::Database(
                "S3 publication requires the selected S3 namespace.".to_owned(),
            ));
        };
        let discovery = self
            .event_log
            .inventories
            .s3
            .inventory(ProviderCacheRef::from(remote), location);
        store
            .publish_events(S3Publication {
                publisher: publisher.app_id(),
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
    use crate::test_fixtures::FixtureFailure;
    use crate::test_fixtures::WasmFixture;
    use anyhow::Context as _;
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
            .map_err(FixtureFailure::from)
            .context("clean fixture")?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect fixture")?;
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
        let retry = PendingManifest::prepare(
            PublicationOrder {
                local: &local,
                order: graph.topological_order()?,
            },
            &listed,
            &queued,
        )?;
        assert_eq!(retry.pending, listed);
        let repair = PendingManifest::prepare(
            PublicationOrder {
                local: &local,
                order: graph.topological_order()?,
            },
            &BTreeSet::new(),
            &BTreeSet::new(),
        )?;
        assert_eq!(retry.events, repair.events);
        assert_eq!(repair.events.len(), 1);
        assert!(repair.pending.is_empty());
        assert!(
            PendingManifest::prepare(
                PublicationOrder {
                    local: &local,
                    order: graph.topological_order()?
                },
                &listed,
                &BTreeSet::new()
            )?
            .events
            .is_empty()
        );
        // This local-only edit was never queued. An unchanged remote genesis
        // still requires repair when a later session re-enters manual sync.
        manager
            .set_vault_name("Durable edit")
            .await
            .map_err(FixtureFailure::from)
            .context("rename fixture")?;
        manager.storage.provider = PreparedProvider::from(WasmFixture::s3_connection()?);
        assert!(
            ProviderCacheRef::from(&manager.storage.provider)
                .load_outbox()
                .await?
                .is_empty()
        );
        let outcome = manager
            .merge_provider_inventory(&listed, PullPurpose::Sync)
            .await?;
        assert!(matches!(outcome, VaultPull::ManifestRepair));
        manager.event_log.key_epoch = StoredKeyEpoch::NotRecorded;
        assert!(manager.authorize_manifest_writer(&graph).await.is_err());
        manager.clear_vault_keys();
        assert!(matches!(
            outcome.finish(&mut manager).await,
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked
            ))
        ));
        manager
            .delete_local_browser_data()
            .await
            .map_err(FixtureFailure::from)
            .context("clear fixture")?;
        Ok(())
    }
}
