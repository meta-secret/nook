#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::EventDbQueueOutboxEntry;
use crate::EventDbSaveKeyEpoch;
use crate::VaultSnapshotLookup;
use crate::manager::prepared_provider::S3Pull;
use crate::storage::CheckpointDevice;
use crate::storage::event_db::{RemoteEventUnion, StoredKeyEpoch, VaultEventPersistence};
use crate::storage::remote_event::RemoteEventRead;
use nook_core::{
    CheckedRemoteEvent, EventLogNamespaceKind, EventStorageBytes, MultiDeviceError,
    ProjectionEpoch, RemoteEventBatch, RemoteEventWrites, RemoteStoreIdentity, StorageMode,
    StoreId, VaultEvent, VaultMetaGraphProjection, VaultType,
};
use nook_core::{EventError, LocalEventBytes, LocalEventWrite};
use std::collections::BTreeSet;

use super::{
    EventId, EventLogStorageRecord, ExternalEventLogRecord, LocalFolderEventWrite,
    LocalFolderHandles, NookDatabase, NookError, NookVaultManager, RemoteEventLogClassification,
    VaultCryptoState,
};
use crate::manager::{PreparedProvider, ProviderCacheRef, SyncOutbox};

mod checkpoint;
mod manifest;
pub(in crate::manager) use checkpoint::PullCheckpoint;
pub(in crate::manager) use manifest::ManifestWrite;
mod outbox;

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
                if NookDatabase::load_outbox(
                    (&ProviderCacheRef::from(&manager.storage.provider)).into(),
                )
                .await?
                .is_empty() =>
            {
                Ok(())
            }
            Self::ManifestCurrent | Self::ManifestRepair => {
                manager.vault.crypto.get()?;
                manager.flush_manifest().await
            }
        }
    }
}

/// During keyring opens, admit signed events without unlocking from the
/// cache or projecting any fields before the grant has been verified.
enum PullPurpose {
    Sync,
    KeyringOpen,
}

/// Only these selections may proceed to provider reads or writes.
enum AdmittedFolder<'a> {
    Empty,
    Single(&'a StoreId),
}

impl<'a> TryFrom<&'a RemoteEventLogClassification> for AdmittedFolder<'a> {
    type Error = NookError;

    fn try_from(classification: &'a RemoteEventLogClassification) -> Result<Self, NookError> {
        match classification {
            RemoteEventLogClassification::Empty => Ok(Self::Empty),
            RemoteEventLogClassification::SameStore { store_id } => Ok(Self::Single(store_id)),
            RemoteEventLogClassification::DifferentStore { .. }
            | RemoteEventLogClassification::MultipleStores { .. } => Err(NookError::Refusal(
                nook_core::Refusal::VaultFolderHoldsAnotherVault,
            )),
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
        NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id: &self.vault.store_id,
            epoch: key_epoch,
        })
        .await?;
        self.event_log.key_epoch = StoredKeyEpoch::Recorded(key_epoch.clone());
        Ok(())
    }

    fn projected_epoch_keys(
        meta: &nook_core::VaultMetaState,
        identity: &nook_core::AppKey,
    ) -> Result<nook_core::VaultKeys, NookError> {
        let envelopes = meta
            .auth
            .get(&identity.auth_id())
            .ok_or(NookError::Precondition(
                nook_core::EnginePrecondition::SecurityEpochUnauthorized,
            ))?;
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
        if matches!(&self.event_log.key_epoch, StoredKeyEpoch::Recorded(current) if current == key_epoch)
            && self.vault.crypto.is_unlocked()
        {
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
        let crypto = match VaultCryptoState::try_from(keys) {
            Ok(crypto) => crypto,
            Err(error) => {
                self.clear_vault_keys();
                return Err(error);
            }
        };
        if let Err(error) = NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
            store_id: &self.vault.store_id,
            epoch: key_epoch,
        })
        .await
        {
            self.clear_vault_keys();
            return Err(error);
        }
        self.vault.crypto = crypto;
        self.event_log.key_epoch = StoredKeyEpoch::Recorded(key_epoch.clone());
        Ok(())
    }

    pub(super) async fn queue_event_outbox_for_current_provider(
        &mut self,
        event: super::QueuedVaultEvent<'_>,
    ) -> Result<(), NookError> {
        let prepared;
        let provider = match (&self.storage.provider, &self.sync_outbox) {
            (PreparedProvider::Remote(remote), _) => {
                prepared = ProviderCacheRef::from(remote);
                &prepared
            }
            (PreparedProvider::ThisBrowser, SyncOutbox::Bound(target)) => &target.provider,
            (PreparedProvider::ThisBrowser, SyncOutbox::Unbound) => return Ok(()),
        };
        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id: provider.into(),
            event_id: event.event_id,
            bytes: event.bytes,
        })
        .await
    }

    async fn fetch_current_provider_events(
        &mut self,
        event_ids: impl IntoIterator<Item = EventId>,
    ) -> Result<Vec<(EventId, EventStorageBytes)>, NookError> {
        let mut events = Vec::new();
        for event_id in event_ids {
            // Never acknowledge an advertised but unreadable security change.
            if let RemoteEventRead::Retrieved(bytes) =
                self.read_current_provider_event(&event_id).await?
            {
                events.push((event_id, bytes));
            } else {
                return Err(EventError::MissingEvent { event_id }.into());
            }
        }
        Ok(events)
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
        if StorageMode::from(&self.storage) == StorageMode::Local {
            return Ok(());
        }
        self.flush_manifest().await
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
                nook_core::EventLogLocation::Keyring(_) => None,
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

    fn checkpoint_device(&self) -> Result<CheckpointDevice, NookError> {
        if !self.device.has_private_key()
            || matches!(
                StorageMode::from(&self.storage),
                StorageMode::S3 | StorageMode::Local
            )
        {
            return Ok(CheckpointDevice::Unavailable);
        }
        self.unlocked_app_key().map(CheckpointDevice::Unlocked)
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
                        device: self.checkpoint_device()?,
                        location,
                        inventories: &mut self.event_log.inventories,
                    })
                    .await?
            }
        })
    }

    /// Only an authorized sync may attempt to complete a signed epoch pair.
    /// Joins and read-only discovery always reject an incomplete snapshot.
    pub(in crate::manager) async fn pull_for_publication(
        &mut self,
    ) -> Result<VaultPull, NookError> {
        match self.sync_events_from_current_provider().await {
            Err(NookError::Event(nook_core::EventError::IncompleteEventManifest))
                if matches!(
                    StorageMode::from(&self.storage),
                    StorageMode::GoogleDrive | StorageMode::ICloud
                ) =>
            {
                self.vault.crypto.get()?;
                Ok(VaultPull::ManifestRepair)
            }
            result => result,
        }
    }

    pub(in crate::manager) async fn sync_events_from_current_provider(
        &mut self,
    ) -> Result<VaultPull, NookError> {
        self.pull_provider_events(PullPurpose::Sync).await
    }

    pub(in crate::manager) async fn sync_keyring_vault_provider(
        &mut self,
    ) -> Result<(), NookError> {
        if StorageMode::from(&self.storage) == StorageMode::Local || self.vault.store_id.is_empty()
        {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultNotAtProvider,
            ));
        }
        self.pull_provider_events(PullPurpose::KeyringOpen).await?;
        Ok(())
    }

    async fn pull_provider_events(&mut self, purpose: PullPurpose) -> Result<VaultPull, NookError> {
        if self.vault.store_id.is_empty()
            && self.discover_provider_vault().await? != VaultDiscovery::Chosen
        {
            return Ok(VaultPull::Ordinary);
        }
        self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        let location = nook_core::EventLogLocation::try_from(&self.vault)?;
        let result = self.pull_vault_inventory(&location, purpose).await;
        self.event_log.inventories.s3.finish_operation(&location);
        if result.is_err() {
            self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        }
        result
    }

    async fn pull_vault_inventory(
        &mut self,
        location: &nook_core::EventLogLocation,
        purpose: PullPurpose,
    ) -> Result<VaultPull, NookError> {
        let remote_ids = self.discover_provider_event_ids_at(location).await?;
        let outcome = self.merge_provider_inventory(&remote_ids, purpose).await?;
        if StorageMode::from(&self.storage) != StorageMode::Local && !remote_ids.is_empty() {
            self.admit_manifest(location, &remote_ids).await?;
        }
        Ok(outcome)
    }

    async fn merge_provider_inventory(
        &mut self,
        remote_ids: &BTreeSet<EventId>,
        purpose: PullPurpose,
    ) -> Result<VaultPull, NookError> {
        let inventory = VaultEventPersistence::from(self.vault.store_id.as_str())
            .inventory()
            .await?;
        if StorageMode::from(&self.storage) != StorageMode::Local && remote_ids.is_empty() {
            if inventory.bodies.is_empty() {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::CloudHistoryMissing,
                ));
            }
            // A never-published local log is eligible for bootstrap, not a
            // completed remote projection or an extra-wake suppression proof.
            self.event_log.inventories.s3.pending = S3Pull::Ordinary;
            return Ok(VaultPull::ManifestRepair);
        }
        let outcome = if StorageMode::from(&self.storage) == StorageMode::Local {
            VaultPull::Ordinary
        } else if inventory.bodies.keys().all(|id| remote_ids.contains(id)) {
            VaultPull::ManifestCurrent
        } else {
            VaultPull::ManifestRepair
        };
        if inventory.bodies.keys().eq(remote_ids.iter())
            && self.can_retain_projection(&inventory).await?
        {
            return Ok(outcome);
        }
        self.event_log.checkpoint = PullCheckpoint::default();
        let missing_ids = remote_ids
            .iter()
            .filter(|id| !inventory.bodies.contains_key(*id))
            .cloned();
        let fetched = self.fetch_current_provider_events(missing_ids).await?;
        let classification = RemoteEventBatch::from(fetched.as_slice()).classify(
            RemoteStoreIdentity::Identified(self.vault.store_id.as_str()),
        )?;
        // A provider's single vault must also match the exact local spelling.
        match AdmittedFolder::try_from(&classification)? {
            AdmittedFolder::Single(store_id)
                if StoreId::parse(&self.vault.store_id).as_ref() != Ok(store_id) =>
            {
                return Err(NookError::Refusal(
                    nook_core::Refusal::VaultFolderHoldsAnotherVault,
                ));
            }
            AdmittedFolder::Single(_) | AdmittedFolder::Empty => {}
        }
        let admission = if StorageMode::from(&self.storage) == StorageMode::Local {
            Admission::Ordinary
        } else {
            Admission::Manifest(remote_ids)
        };
        self.persist_merged_remote_events(&fetched, admission, purpose)
            .await?;
        // Locked sentinel sessions keep share/join meta in memory for ceremony
        // without rewriting a keyless projection cache.
        Ok(outcome)
    }

    async fn persist_merged_remote_events(
        &mut self,
        remote_events: &[(EventId, EventStorageBytes)],
        admission: Admission<'_>,
        purpose: PullPurpose,
    ) -> Result<(), NookError> {
        let storage_records = remote_events
            .iter()
            .map(|(event_id, bytes)| (event_id.clone(), bytes.clone().into()))
            .collect::<Vec<_>>();
        let persistence = VaultEventPersistence::from(self.vault.store_id.as_str());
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
        if matches!(purpose, PullPurpose::KeyringOpen) {
            return Ok(());
        }
        let graph = persisted.load_graph(&self.vault.store_id)?;
        VaultMetaGraphProjection::from(&graph).materialize(&mut self.vault.meta)?;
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
                Self::parse_event_log_storage_record(&file.event_id, &file.content)
                    .map(ExternalEventLogRecord::from)
            })
            .collect()
    }
}

impl TryFrom<ExternalEventLogRecord> for LocalEventWrite {
    type Error = nook_core::VaultError;

    fn try_from(record: ExternalEventLogRecord) -> Result<Self, Self::Error> {
        let event_id = EventId::try_from(record.event_id)?;
        NookVaultManager::validate_event_record_id(&event_id, &record.event)?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&record.event)?;
        Ok(Self { event_id, bytes })
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn sync_keyring_vault_records(
        &mut self,
        store_id: &StoreId,
        records: Vec<ExternalEventLogRecord>,
    ) -> Result<(), NookError> {
        let events = records
            .into_iter()
            .map(LocalEventWrite::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        if events.is_empty() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ));
        }
        for LocalEventWrite { event_id, bytes } in &events {
            if CheckedRemoteEvent::parse(event_id, bytes)?.store_id() != store_id {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::VaultRecordMismatch,
                ));
            }
        }
        let events = events
            .into_iter()
            .map(|LocalEventWrite { event_id, bytes }| (event_id, bytes))
            .collect::<Vec<_>>();
        self.vault.store_id = store_id.to_string();
        self.persist_merged_remote_events(&events, Admission::LocalFolder, PullPurpose::KeyringOpen)
            .await
    }

    pub(in crate::manager) async fn sync_external_event_log_records(
        &mut self,
        records: Vec<ExternalEventLogRecord>,
    ) -> Result<Vec<EventLogStorageRecord>, NookError> {
        let parsed_records = records
            .into_iter()
            .map(LocalEventWrite::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let mut remote_events = Vec::new();
        if self.vault.store_id.is_empty() {
            let mut discovered_store_ids = BTreeSet::new();
            let mut fetched = Vec::new();
            for LocalEventWrite { event_id, bytes } in parsed_records {
                let store_id = CheckedRemoteEvent::parse(&event_id, &bytes).map(StoreId::from)?;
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
            let parsed_records = parsed_records
                .into_iter()
                .map(|LocalEventWrite { event_id, bytes }| (event_id, bytes))
                .collect::<Vec<_>>();
            let classification = RemoteEventBatch::from(parsed_records.as_slice()).classify(
                RemoteStoreIdentity::Identified(self.vault.store_id.as_str()),
            )?;
            // Classification has already verified every signed row.
            match AdmittedFolder::try_from(&classification)? {
                AdmittedFolder::Single(store_id)
                    if StoreId::parse(&self.vault.store_id).as_ref() == Ok(store_id) =>
                {
                    remote_events = parsed_records;
                }
                AdmittedFolder::Empty | AdmittedFolder::Single(_) => {}
            }
        }

        if !self.vault.store_id.is_empty() {
            self.persist_merged_remote_events(
                &remote_events,
                Admission::LocalFolder,
                PullPurpose::Sync,
            )
            .await?;
        }

        self.export_event_log_records().await
    }

    /// Sync the session's vault with a local folder. Only the typed failure
    /// reaches the log, never a file name or parser diagnostic.
    pub(in crate::manager) async fn sync_local_folder_provider(
        &mut self,
        handle_id: &str,
    ) -> Result<String, NookError> {
        let synced = self.sync_local_folder_provider_events(handle_id).await;
        if let Err(failure) = &synced {
            tracing::warn!(
                scope = "wasm-sync",
                failure = ?nook_core::NookFailure::from(failure),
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
        let location = nook_core::EventLogLocation::try_from(&self.vault)?;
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
                let LocalEventWrite { event_id, bytes } = LocalEventWrite::try_from(record)?;
                Ok((event_id, bytes))
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        RemoteEventWrites::from(writes.as_mut_slice()).order()?;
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
                    Self::current_keyring_id(&self.unlocked_app_key()?).await?,
                )
            }
            (nook_core::VaultPlacement::Unfiled, nook_core::EventLogLocation::Keyring(keyring)) => {
                nook_core::PlacedNamespace::from(keyring.clone())
            }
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
