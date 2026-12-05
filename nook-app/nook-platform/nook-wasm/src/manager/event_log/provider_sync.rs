#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::EventDbAppendOutboxIndex;
use crate::EventDbQueueOutboxEntry;
use crate::EventDbRemoveOutboxEntry;
use crate::EventDbSaveKeyEpoch;
use crate::VaultSnapshotLookup;
use crate::manager::prepared_provider::S3Pull;
use crate::storage::event_db::{RemoteEventUnion, VaultEventPersistence};
use crate::storage::remote_event::RemoteEventRead;
use nook_core::{
    CheckedRemoteEvent, EventLogNamespaceKind, EventStorageBytes, MultiDeviceError,
    ProjectionEpoch, RemoteEventBatch, RemoteEventWrites, RemoteStoreIdentity, StorageMode,
    StoreId, VaultCrypto, VaultEvent, VaultMetaGraphProjection, VaultType,
};
use nook_core::{EventError, LocalEventBytes};
use std::collections::BTreeSet;

use super::{
    EventId, EventLogStorageRecord, ExternalEventLogRecord, LocalFolderEventWrite,
    LocalFolderHandles, NookDatabase, NookError, NookVaultManager, RemoteEventLogClassification,
    VaultCryptoState,
};
use crate::manager::{PreparedProvider, SyncOutbox};

mod checkpoint;
mod manifest;
pub(in crate::manager) use checkpoint::PullCheckpoint;
pub(in crate::manager) use manifest::ManifestWrite;
mod outbox;
use outbox::{OutboxIndexScope, PendingOutboxEvent};

/// Whether a provider vault was chosen for a session that had none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::manager) enum VaultDiscovery {
    Empty,
    Chosen,
    /// The provider holds several vaults and none was chosen.
    Several,
}
/// Read-only callers stop at admission. Authorized sync also repairs any
/// unpublished local history, even after the submitting tab has disappeared.
pub(in crate::manager) enum VaultPull {
    Ordinary,
    ManifestCurrent,
    ManifestRepair,
}
impl VaultPull {
    pub(super) async fn finish(self, manager: &mut NookVaultManager) -> Result<(), NookError> {
        match self {
            Self::Ordinary => Ok(()),
            Self::ManifestCurrent
                if NookDatabase::load_outbox(&manager.local_cache_ref())
                    .await?
                    .is_empty() =>
            {
                Ok(())
            }
            Self::ManifestCurrent | Self::ManifestRepair => {
                manager.vault.crypto.get()?;
                manager.flush_s3_manifest().await
            }
        }
    }
}

enum Admission<'a> {
    Ordinary,
    Manifest(&'a BTreeSet<EventId>),
    LocalFolder,
}
impl NookVaultManager {
    pub(in crate::manager) async fn persist_projected_key_epoch(
        &mut self,
        projection: &nook_core::VaultProjection,
    ) -> Result<(), NookError> {
        let ProjectionEpoch::Current(nook_core::KeyEpoch(key_epoch)) = &projection.epoch else {
            return Ok(());
        };
        let next_epoch = key_epoch.as_str().to_owned();
        NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id: &self.vault.store_id,
            epoch: &next_epoch,
        })
        .await?;
        self.event_log.key_epoch = next_epoch;
        Ok(())
    }

    fn projected_epoch_keys(
        meta: &nook_core::VaultMetaState,
        identity: &nook_core::DeviceIdentity,
    ) -> Result<nook_core::VaultKeys, NookError> {
        let envelopes = meta.auth.get(&identity.auth_id()).ok_or_else(|| {
            NookError::Database(
                "The current security epoch no longer authorizes this device.".to_owned(),
            )
        })?;
        Ok(nook_core::VaultKeys {
            secrets_key: identity.decrypt_envelope(&envelopes.secrets_key)?,
            members_key: identity.decrypt_envelope(&envelopes.members_key)?,
        })
    }

    pub(in crate::manager) async fn adopt_projected_security_epoch(
        &mut self,
        projection: &nook_core::VaultProjection,
    ) -> Result<(), NookError> {
        let ProjectionEpoch::Current(nook_core::KeyEpoch(key_epoch)) = &projection.epoch else {
            return Ok(());
        };
        if self.event_log.key_epoch == key_epoch.as_str() && self.vault.crypto.is_unlocked() {
            return Ok(());
        }
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            let error = NookError::from(MultiDeviceError::SentinelCeremonyRequired);
            self.clear_vault_keys();
            return Err(error);
        }
        let keys = match self
            .device_identity()
            .and_then(|identity| Self::projected_epoch_keys(&self.vault.meta, &identity))
        {
            Ok(keys) => keys,
            Err(error) => {
                self.clear_vault_keys();
                return Err(error);
            }
        };
        let crypto = match VaultCrypto::new(&keys.secrets_key) {
            Ok(crypto) => crypto,
            Err(error) => {
                self.clear_vault_keys();
                return Err(error.into());
            }
        };
        let next_epoch = key_epoch.as_str().to_owned();
        if let Err(error) = NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id: &self.vault.store_id,
            epoch: &next_epoch,
        })
        .await
        {
            self.clear_vault_keys();
            return Err(error);
        }
        self.vault.secrets_key = keys.secrets_key.as_str().to_owned();
        self.vault.members_key = keys.members_key.as_str().to_owned();
        self.vault.crypto = VaultCryptoState::Unlocked(crypto);
        self.event_log.key_epoch = next_epoch;
        Ok(())
    }

    pub(super) async fn queue_event_outbox_for_current_provider(
        &mut self,
        event_id: &EventId,
        bytes: &[u8],
    ) -> Result<(), NookError> {
        let provider_id = match (&self.storage.provider, &self.sync_outbox) {
            (PreparedProvider::Remote(remote), _) => remote.cache_ref(),
            (PreparedProvider::ThisBrowser, SyncOutbox::Bound(target)) => target.provider.clone(),
            (PreparedProvider::ThisBrowser, SyncOutbox::Unbound) => return Ok(()),
        }
        .as_str()
        .to_owned();
        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: &provider_id,
            event_id: event_id.as_str(),
            bytes,
        })
        .await?;
        NookDatabase::append_outbox_index(EventDbAppendOutboxIndex {
            provider_id: &provider_id,
            event_id: event_id.as_str(),
        })
        .await?;
        Ok(())
    }

    /// Sync goes on only when the vault's folder holds this vault's events.
    /// Another vault's events there stop it, observably and without repair.
    fn guard_remote_event_log_classification(
        classification: &RemoteEventLogClassification,
    ) -> Result<(), NookError> {
        match classification {
            RemoteEventLogClassification::Empty
            | RemoteEventLogClassification::SameStore { .. } => Ok(()),
            RemoteEventLogClassification::DifferentStore { .. }
            | RemoteEventLogClassification::MultipleStores { .. } => {
                Err(NookError::VaultFolderHoldsAnotherVault)
            }
        }
    }

    async fn fetch_current_provider_events(
        &mut self,
        event_ids: impl IntoIterator<Item = EventId>,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        let mut events = Vec::new();
        for event_id in event_ids {
            // Listed names can outlive readable content (Drive junk duplicates).
            // Skip absent ids so sync/assess can recover by publishing local bytes.
            if let RemoteEventRead::Retrieved(bytes) =
                self.read_current_provider_event(&event_id).await?
            {
                events.push((event_id, bytes));
            } else if self.storage.mode() == StorageMode::S3 {
                return Err(EventError::MissingEvent {
                    event_id: event_id.into_inner(),
                }
                .into());
            }
        }
        Ok(events)
    }

    async fn guard_current_provider_writable_for_active_store(
        &mut self,
        remote_ids: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        if self.vault.store_id.trim().is_empty() || remote_ids.is_empty() {
            return Ok(());
        }
        let local_ids: BTreeSet<EventId> =
            NookDatabase::load_local_event_store(&self.vault.store_id)
                .await?
                .event_ids()
                .into_iter()
                .collect();
        // Already-local remote ids share this store (content-addressed). Only fetch
        // missing ids — foreign-store events never match local ids.
        let missing = remote_ids
            .difference(&local_ids)
            .cloned()
            .collect::<Vec<_>>();
        if missing.is_empty() {
            return Ok(());
        }
        let remote_events = self.fetch_current_provider_events(missing).await?;
        let classification = RemoteEventBatch::new(&remote_events).classify(
            RemoteStoreIdentity::Identified(self.vault.store_id.as_str()),
        )?;
        Self::guard_remote_event_log_classification(&classification)
    }

    pub(in crate::manager) async fn flush_sync_event_outbox(&mut self) -> Result<(), NookError> {
        // The clone keeps the outbox bound when the flush fails.
        let connection = match (&self.storage.provider, &self.sync_outbox) {
            (PreparedProvider::Remote(_), _) => return self.flush_event_outbox().await,
            (PreparedProvider::ThisBrowser, SyncOutbox::Unbound) => return Ok(()),
            (PreparedProvider::ThisBrowser, SyncOutbox::Bound(target)) => target.connection.clone(),
        };
        let sync_result = async {
            self.prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            self.flush_event_outbox().await
        }
        .await;
        let restore_result = self
            .prepare_storage_preserving_vault_metadata(&nook_core::StorageConnection::Local)
            .await;
        sync_result.and(restore_result)
    }

    pub(in crate::manager) async fn flush_event_outbox(&mut self) -> Result<(), NookError> {
        if self.storage.mode() == StorageMode::Local {
            return Ok(());
        }
        if self.storage.mode() == StorageMode::S3 {
            return self.flush_s3_manifest().await;
        }
        let provider_id = self.local_cache_ref();
        let mut remote_ids = self.list_current_provider_event_ids().await?;
        self.guard_current_provider_writable_for_active_store(&remote_ids)
            .await?;
        let local_ids = if self.vault.store_id.is_empty() {
            OutboxIndexScope::Unrestricted
        } else {
            OutboxIndexScope::CurrentVault(
                NookDatabase::load_local_event_store(&self.vault.store_id)
                    .await?
                    .event_ids()
                    .into_iter()
                    .collect::<BTreeSet<_>>(),
            )
        };
        let mut pending = NookDatabase::load_outbox(&provider_id)
            .await?
            .into_iter()
            .map(|(event_id, bytes)| Ok((EventId::parse(&event_id)?, bytes.into())))
            .collect::<Result<Vec<_>, NookError>>()?;
        RemoteEventWrites::new(&mut pending).order()?;
        for (event_id, bytes) in pending {
            let pending = PendingOutboxEvent {
                provider_id: &provider_id,
                event_id,
                bytes,
                local_ids: &local_ids,
            };
            if !pending.is_current() {
                pending.discard().await?;
                continue;
            }
            let event_id = pending.publish(self).await?.acknowledge().await?;
            remote_ids.insert(event_id);
        }

        if !self.vault.store_id.is_empty() {
            let local = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
            let mut missing = local
                .missing_event_ids(&remote_ids)
                .into_iter()
                .map(|event_id| {
                    let bytes = match local.get_bytes(&event_id) {
                        LocalEventBytes::Stored(bytes) => bytes,
                        LocalEventBytes::UnknownEvent => {
                            return Err(NookError::Database(format!(
                                "Local event {event_id} is missing"
                            )));
                        }
                    };
                    Ok((event_id, bytes))
                })
                .collect::<Result<Vec<_>, NookError>>()?;
            RemoteEventWrites::new(&mut missing).order()?;
            for (event_id, bytes) in missing {
                self.put_current_provider_event_if_absent(&event_id, bytes.as_ref())
                    .await?;
                remote_ids.insert(event_id);
            }
        }
        Ok(())
    }

    /// Choose the vault a provider holds when none is chosen yet. Nothing
    /// to choose when the provider holds no vault; several need a choice.
    pub(in crate::manager) async fn discover_provider_vault(
        &mut self,
    ) -> Result<VaultDiscovery, NookError> {
        let store_ids = self.list_vault_ids_at_current_provider().await?;
        self.choose_discovered_vault(&store_ids).await
    }

    /// The vaults a local folder holds; one is chosen on its own, several
    /// are left for the user to choose.
    pub(in crate::manager) async fn discover_folder_vaults(
        &mut self,
        handle_id: &str,
    ) -> Result<VaultDiscovery, NookError> {
        let store_ids = LocalFolderHandles::current()
            .open_folder(handle_id)
            .await?
            .list_namespaces(EventLogNamespaceKind::Vault)
            .await?
            .into_iter()
            .filter_map(|placed| match placed.location() {
                nook_core::EventLogLocation::Vault(store_id) => Some(store_id.clone()),
                nook_core::EventLogLocation::Identity(_) => None,
            })
            .collect::<Vec<_>>();
        self.choose_discovered_vault(&store_ids).await
    }

    /// One vault is chosen on its own; several are left unchosen.
    async fn choose_discovered_vault(
        &mut self,
        store_ids: &[StoreId],
    ) -> Result<VaultDiscovery, NookError> {
        match store_ids {
            [] => Ok(VaultDiscovery::Empty),
            [store_id] => {
                self.vault.store_id = store_id.as_str().to_owned();
                self.activate_event_log_mode().await?;
                Ok(VaultDiscovery::Chosen)
            }
            _ => Ok(VaultDiscovery::Several),
        }
    }

    pub(in crate::manager) async fn discover_provider_event_ids_at(
        &mut self,
        location: &nook_core::EventLogLocation,
    ) -> Result<BTreeSet<EventId>, NookError> {
        Ok(match &self.storage.provider {
            PreparedProvider::ThisBrowser => BTreeSet::new(),
            PreparedProvider::Remote(remote) => {
                remote
                    .discover_event_ids(crate::manager::prepared_provider::PullDiscovery {
                        location,
                        inventories: &mut self.event_log.inventories,
                    })
                    .await?
            }
        })
    }

    pub(in crate::manager) async fn sync_events_from_current_provider(
        &mut self,
    ) -> Result<VaultPull, NookError> {
        if self.vault.store_id.is_empty()
            && self.discover_provider_vault().await? != VaultDiscovery::Chosen
        {
            return Ok(VaultPull::Ordinary);
        }
        self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        let location = self.current_vault_location()?;
        let result = self.pull_vault_inventory(&location).await;
        self.event_log.inventories.s3.finish_operation(&location);
        if result.is_err() {
            self.event_log.inventories.invalidate(&location);
            self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        }
        result
    }

    async fn pull_vault_inventory(
        &mut self,
        location: &nook_core::EventLogLocation,
    ) -> Result<VaultPull, NookError> {
        let remote_ids = self.discover_provider_event_ids_at(location).await?;
        let outcome = self.merge_provider_inventory(location, &remote_ids).await?;
        if self.storage.mode() == StorageMode::S3 && !remote_ids.is_empty() {
            self.admit_s3_manifest(location).await?;
        }
        Ok(outcome)
    }

    async fn merge_provider_inventory(
        &mut self,
        location: &nook_core::EventLogLocation,
        remote_ids: &BTreeSet<EventId>,
    ) -> Result<VaultPull, NookError> {
        let inventory = VaultEventPersistence::new(&self.vault.store_id)
            .inventory()
            .await?;
        let local_ids = inventory.available();
        if self.storage.mode() == StorageMode::S3 && remote_ids.is_empty() {
            if local_ids.is_empty() {
                return Err(NookError::Database(
                    "No committed S3 vault history.".to_owned(),
                ));
            }
            // A never-published local log is eligible for bootstrap, not a
            // completed remote projection or an extra-wake suppression proof.
            self.event_log.inventories.s3.pending = S3Pull::Ordinary;
            return Ok(VaultPull::ManifestRepair);
        }
        let outcome = if self.storage.mode() != StorageMode::S3 {
            VaultPull::Ordinary
        } else if local_ids.is_subset(remote_ids) {
            VaultPull::ManifestCurrent
        } else {
            VaultPull::ManifestRepair
        };
        if &local_ids == remote_ids && self.can_retain_projection(&inventory).await? {
            return Ok(outcome);
        }
        self.event_log.checkpoint = PullCheckpoint::default();
        let missing_ids = remote_ids.difference(&local_ids).cloned();
        let mut fetched = self.fetch_current_provider_events(missing_ids).await?;
        if fetched.len() != remote_ids.difference(&local_ids).count() {
            self.event_log.inventories.invalidate(location);
            self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        }
        let classification = RemoteEventBatch::new(&fetched).classify(
            RemoteStoreIdentity::Identified(self.vault.store_id.as_str()),
        )?;
        Self::guard_remote_event_log_classification(&classification)?;
        // Classification already verified every envelope and ruled out mixed stores.
        // Retain the exact local ID check even though classification trims its input.
        if let RemoteEventLogClassification::SameStore { store_id } = classification
            && store_id != self.vault.store_id
        {
            fetched.clear();
        }
        let admission = if self.storage.mode() == StorageMode::S3 {
            Admission::Manifest(remote_ids)
        } else {
            Admission::Ordinary
        };
        self.persist_merged_remote_events(&fetched, admission)
            .await?;
        // Locked sentinel sessions keep share/join meta in memory for ceremony
        // without rewriting a keyless projection cache.
        Ok(outcome)
    }

    async fn persist_merged_remote_events(
        &mut self,
        remote_events: &[(EventId, EventStorageBytes)],
        admission: Admission<'_>,
    ) -> Result<(), NookError> {
        let storage_records = remote_events
            .iter()
            .map(|(event_id, bytes)| (event_id.clone(), bytes.clone().into()))
            .collect::<Vec<_>>();
        let persistence = VaultEventPersistence::new(&self.vault.store_id);
        let request = RemoteEventUnion {
            events: &storage_records,
        };
        let (heads, persisted) = match admission {
            Admission::Manifest(ids) => persistence.union_manifest(request, ids).await?,
            Admission::Ordinary | Admission::LocalFolder => {
                persistence.union_remote(request).await?
            }
        };
        let persist_locked_projection = matches!(admission, Admission::LocalFolder);
        self.event_log.heads = heads;
        let graph = persisted.load_graph(&self.vault.store_id)?;
        VaultMetaGraphProjection::new(&graph).materialize(&mut self.vault.meta)?;
        let projection = nook_core::VaultProjection::from_graph(&graph, &self.vault.store_id)?;
        self.ensure_sentinel_architecture_from_shares()?;
        let unlocked =
            self.vault.crypto.is_unlocked() || self.ensure_vault_crypto_from_cache().await.is_ok();
        if unlocked {
            self.adopt_projected_security_epoch(&projection).await?;
            self.apply_loaded_event_projection(&graph)?;
        } else if persist_locked_projection {
            self.persist_projected_key_epoch(&projection).await?;
            self.hydrate_locked_projection_from_events().await?;
        }
        if unlocked || persist_locked_projection {
            self.persist_projection_cache().await?;
        }
        self.event_log.checkpoint = self.projected_checkpoint(&persisted, &admission)?;
        Ok(())
    }

    pub(in crate::manager) async fn read_external_local_folder_records(
        handle_id: &str,
        location: &nook_core::EventLogLocation,
    ) -> Result<Vec<ExternalEventLogRecord>, NookError> {
        let folder = LocalFolderHandles::current().open_folder(handle_id).await?;
        let nook_core::VaultPlacement::Filed(placed) = folder.placement(location).await? else {
            return Ok(Vec::new());
        };
        folder
            .read_events(&placed)
            .await?
            .into_iter()
            .map(|file| {
                Self::parse_event_log_storage_record(&file.event_id, &file.content).map(|record| {
                    ExternalEventLogRecord {
                        event_id: record.event_id,
                        event: record.event,
                    }
                })
            })
            .collect()
    }

    pub(in crate::manager) async fn sync_external_event_log_records(
        &mut self,
        records: Vec<ExternalEventLogRecord>,
    ) -> Result<Vec<EventLogStorageRecord>, NookError> {
        let parsed_records: Vec<(EventId, EventStorageBytes)> = records
            .into_iter()
            .map(|record| {
                let event_id = EventId::parse(&record.event_id)?;
                Self::validate_event_record_id(&event_id, &record.event)?;
                let bytes = VaultEvent::serialize_event_storage_yaml(&record.event)?;
                Ok((event_id, bytes))
            })
            .collect::<Result<_, nook_core::VaultError>>()?;

        let mut remote_events = Vec::new();
        if self.vault.store_id.is_empty() {
            let mut discovered_store_ids = BTreeSet::new();
            let mut fetched = Vec::new();
            for (event_id, bytes) in parsed_records {
                let store_id = CheckedRemoteEvent::parse(&event_id, &bytes)
                    .map(CheckedRemoteEvent::into_store_id)?;
                let store_id = store_id.as_str().to_owned();
                discovered_store_ids.insert(store_id.clone());
                fetched.push((event_id, bytes, store_id));
            }
            // Without a chosen vault, sync only a folder that holds one.
            if discovered_store_ids.len() != 1 {
                return self.export_event_log_records().await;
            }
            self.vault.store_id = discovered_store_ids.into_iter().next().ok_or_else(|| {
                NookError::Database(
                    "Backup folder event discovery returned no vault store id.".to_owned(),
                )
            })?;
            self.activate_event_log_mode().await?;
            remote_events = fetched
                .into_iter()
                .filter(|(_, _, store_id)| store_id == &self.vault.store_id)
                .map(|(event_id, bytes, _)| (event_id, bytes))
                .collect();
        } else {
            let classification = RemoteEventBatch::new(&parsed_records).classify(
                RemoteStoreIdentity::Identified(self.vault.store_id.as_str()),
            )?;
            Self::guard_remote_event_log_classification(&classification)?;
            for (event_id, bytes) in parsed_records {
                if !CheckedRemoteEvent::parse(&event_id, &bytes)
                    .map(|event| event.belongs_to_store(&self.vault.store_id))?
                {
                    continue;
                }
                remote_events.push((event_id, bytes));
            }
        }

        if !self.vault.store_id.is_empty() {
            self.persist_merged_remote_events(&remote_events, Admission::LocalFolder)
                .await?;
        }

        self.export_event_log_records().await
    }

    /// Sync the session's vault with a local folder. A failure is logged at
    /// warn with its message, which names the refused step and holds no key
    /// or secret, so a folder sync that fails stays observable.
    pub(in crate::manager) async fn sync_local_folder_provider(
        &mut self,
        handle_id: &str,
    ) -> Result<String, NookError> {
        let synced = self.sync_local_folder_provider_events(handle_id).await;
        if let Err(failure) = &synced {
            tracing::warn!(
                scope = "wasm-sync",
                failure = %failure,
                "local folder sync failed"
            );
        }
        synced
    }

    async fn sync_local_folder_provider_events(
        &mut self,
        handle_id: &str,
    ) -> Result<String, NookError> {
        if self.vault.store_id.is_empty()
            && self.discover_folder_vaults(handle_id).await? != VaultDiscovery::Chosen
        {
            return Ok(match NookDatabase::load_from_indexed_db().await? {
                VaultSnapshotLookup::Stored(content) => content,
                VaultSnapshotLookup::NotStored => String::new(),
            });
        }
        let location = self.current_vault_location()?;
        let remote_records = Self::read_external_local_folder_records(handle_id, &location).await?;
        let remote_event_ids = remote_records
            .iter()
            .map(|record| record.event_id.clone())
            .collect::<BTreeSet<_>>();
        let merged = self.sync_external_event_log_records(remote_records).await?;
        let mut writes = merged
            .iter()
            .filter(|record| !remote_event_ids.contains(&record.event_id))
            .map(|record| {
                Ok((
                    EventId::parse(&record.event_id)?,
                    Self::serialize_event_log_storage_record(record)?
                        .into_bytes()
                        .into(),
                ))
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        RemoteEventWrites::new(&mut writes).order()?;
        let writes = writes
            .into_iter()
            .map(|(event_id, content)| {
                Ok(LocalFolderEventWrite {
                    event_id: event_id.into_inner(),
                    content: String::from_utf8(content.into())
                        .map_err(|error| NookError::Serialization(error.to_string()))?,
                })
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        let folder = LocalFolderHandles::current().open_folder(handle_id).await?;
        let placed = match (folder.placement(&location).await?, &location) {
            (nook_core::VaultPlacement::Filed(placed), _) => placed,
            (nook_core::VaultPlacement::Unfiled, nook_core::EventLogLocation::Vault(store_id)) => {
                nook_core::VaultPlacement::Unfiled.for_writer(
                    store_id.clone(),
                    Self::current_identity_id(&self.unlocked_app_key()?).await?,
                )
            }
            (
                nook_core::VaultPlacement::Unfiled,
                nook_core::EventLogLocation::Identity(identity),
            ) => nook_core::PlacedNamespace::identity_log(identity.clone()),
        };
        folder.write_events(&placed, &writes).await?;
        Ok(match NookDatabase::load_from_indexed_db().await? {
            VaultSnapshotLookup::Stored(content) => content,
            VaultSnapshotLookup::NotStored => String::new(),
        })
    }
}

#[cfg(test)]
#[path = "provider_sync_tests.rs"]
mod tests;
