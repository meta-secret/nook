//! Verify the recipient before touching the active vault. Only the verified
//! merged graph may supply metadata, event heads or an optional catalog seed.
use super::{ExtensionEventLogImportStatus, ExternalEventLogRecord, NookVaultManager};
use crate::manager::search_catalog::extension_hint::{
    NookEncryptedSearchCatalogHint, NookExtensionLocalEventLogUpdate,
};
use crate::manager::sentinel::{GenesisCeremony, ShareInvitation, UnlockCeremony};
use crate::manager::{EventLogSessionState, SyncOutbox, VaultSessionState};
use crate::storage::event_db::LocalEventRows;
use crate::storage::indexed_db::SeedSecretSearchCatalogRequest;
use crate::storage::keyring::ProtectedKeyringLookup;
use crate::{NookDatabase, NookError};
use nook_core::{
    ActiveVaultScope, AppId, CheckedRemoteEvent, DeviceAuthorization, DevicePublicKey,
    DeviceSigningPublicKey, EventGraphDeviceAccess, EventGraphDeviceAccessRequest, EventId,
    PublishedSearchCatalogHintRequest, SearchCatalogHintAdmitRequest, SearchCatalogHintContext,
    SignedSearchCatalogHint, StoreId, VaultApplication, VaultEvent, VaultMetaGraphProjection,
    VaultMetaState,
};
use std::mem;

pub(in crate::manager) enum ExtensionImportSource<'a> {
    Website {
        store_id: &'a str,
        device_id: &'a str,
        public_key: &'a str,
        signing_public_key: &'a str,
    },
    Update(NookExtensionLocalEventLogUpdate),
}

impl TryFrom<ExtensionImportSource<'_>> for NookExtensionLocalEventLogUpdate {
    type Error = NookError;

    fn try_from(source: ExtensionImportSource<'_>) -> Result<Self, Self::Error> {
        match source {
            ExtensionImportSource::Website {
                store_id,
                device_id,
                public_key,
                signing_public_key,
            } => Ok(Self {
                vault_store_id: StoreId::parse(store_id)?,
                device_id: AppId::parse(device_id)?,
                device_public_key: DevicePublicKey::try_from(public_key.to_owned())?,
                device_signing_public_key: DeviceSigningPublicKey::parse(signing_public_key)?,
                catalog_hint: NookEncryptedSearchCatalogHint::Absent,
            }),
            ExtensionImportSource::Update(update) => Ok(update),
        }
    }
}

pub(in crate::manager) struct ExtensionImportRequest<'a> {
    pub(in crate::manager) source: ExtensionImportSource<'a>,
    pub(in crate::manager) records: Vec<ExternalEventLogRecord>,
}

struct CheckedExtensionImport {
    target: NookExtensionLocalEventLogUpdate,
    records: Vec<ExternalEventLogRecord>,
    published: Vec<EventId>,
}

impl ExtensionImportRequest<'_> {
    async fn check(self, manager: &NookVaultManager) -> Result<CheckedExtensionImport, NookError> {
        if manager.application != VaultApplication::Extension {
            return Err(NookError::Database(
                "Extension event-log import requires the extension application capability."
                    .to_owned(),
            ));
        }
        if self.records.is_empty() {
            return Err(NookError::Database(
                "Extension event-log import requires at least one event.".to_owned(),
            ));
        }

        // Check application authority and record presence before decoding host input.
        let target = NookExtensionLocalEventLogUpdate::try_from(self.source)?;
        let ProtectedKeyringLookup::Configured(protected) =
            NookDatabase::load_wrapped_device_identity_for_app_id(&target.device_id).await?
        else {
            return Err(NookError::IndexedDb(
                "Extension device protection must be configured before vault import.".to_owned(),
            ));
        };
        if protected.app_id != target.device_id
            || !matches!(AppId::try_from(manager.device.public_app_id()), Ok(id) if id == target.device_id)
        {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::ExtensionGrantMismatch,
            ));
        }
        let mut published = Vec::new();
        for record in &self.records {
            let event_id = EventId::parse(&record.event_id)?;
            NookVaultManager::validate_event_record_id(&event_id, &record.event)?;
            record.event.validate_encrypted_payloads()?;
            let bytes = VaultEvent::serialize_event_storage_yaml(&record.event)?;
            let record_store_id =
                CheckedRemoteEvent::parse(&event_id, &bytes).map(StoreId::from)?;
            if record_store_id != target.vault_store_id {
                return Err(NookError::Database(format!(
                    "Approved vault store_id {} does not match imported store_id {}.",
                    target.vault_store_id, record_store_id
                )));
            }
            if matches!(
                target.catalog_hint,
                NookEncryptedSearchCatalogHint::Sealed { .. }
            ) {
                published.push(event_id);
            }
        }
        Ok(CheckedExtensionImport {
            target,
            records: self.records,
            published,
        })
    }
}

struct PreviousExtensionSession {
    active_store: ActiveVaultScope,
    vault: VaultSessionState,
    event_log: EventLogSessionState,
    outbox: SyncOutbox,
}

impl PreviousExtensionSession {
    async fn suspend(manager: &mut NookVaultManager) -> Result<Self, NookError> {
        let active_store = NookDatabase::get_active_vault_id().await?;
        Ok(Self {
            active_store,
            vault: mem::take(&mut manager.vault),
            event_log: mem::take(&mut manager.event_log),
            outbox: mem::take(&mut manager.sync_outbox),
        })
    }

    async fn restore(self, manager: &mut NookVaultManager) -> Result<(), NookError> {
        manager.vault.reset();
        manager.vault = self.vault;
        manager.event_log = self.event_log;
        manager.sync_outbox = self.outbox;
        match self.active_store {
            ActiveVaultScope::StoreId(store_id) => {
                NookDatabase::switch_active_vault(&store_id).await?;
            }
            ActiveVaultScope::Unselected => NookDatabase::clear_active_vault_id().await?,
        }
        Ok(())
    }

    fn retire(mut self) {
        self.vault.reset();
        self.event_log.reset();
        drop(self.outbox);
    }
}

struct GrantedExtensionImport {
    target: NookExtensionLocalEventLogUpdate,
    published: Vec<EventId>,
    event_count: usize,
    meta: VaultMetaState,
}

enum MergedExtensionImport {
    Granted(Box<GrantedExtensionImport>),
    Denied { event_count: usize },
}

impl CheckedExtensionImport {
    async fn merge(
        self,
        manager: &mut NookVaultManager,
    ) -> Result<MergedExtensionImport, NookError> {
        let event_count = manager
            .sync_external_event_log_records(self.records)
            .await?
            .len();
        if !matches!(StoreId::parse(&manager.vault.store_id), Ok(id) if id == self.target.vault_store_id)
        {
            return Err(NookError::Database(format!(
                "Approved vault store_id {} does not match imported store_id {}.",
                self.target.vault_store_id, manager.vault.store_id
            )));
        }
        let store = NookDatabase::load_local_event_store(&manager.vault.store_id).await?;
        let graph = store.load_graph(&manager.vault.store_id)?;
        let authorization = EventGraphDeviceAccess::from(&graph).active_envelopes(
            &EventGraphDeviceAccessRequest {
                expected_device_id: &self.target.device_id,
                expected_public_key: &self.target.device_public_key,
                expected_signing_public_key: &self.target.device_signing_public_key,
            },
        )?;
        // Derive envelopes from the same graph as the grant after quarantine filtering.
        let mut meta = VaultMetaState::default();
        VaultMetaGraphProjection::from(&graph).materialize(&mut meta)?;
        let auth_id = self.target.device_public_key.auth_id()?;
        match authorization {
            DeviceAuthorization::Granted(_) if meta.auth.contains_key(&auth_id) => Ok(
                MergedExtensionImport::Granted(Box::new(GrantedExtensionImport {
                    target: self.target,
                    published: self.published,
                    event_count,
                    meta,
                })),
            ),
            DeviceAuthorization::Granted(_) | DeviceAuthorization::NotGranted => {
                Ok(MergedExtensionImport::Denied { event_count })
            }
        }
    }
}

impl GrantedExtensionImport {
    async fn seed_catalog(&self, manager: &NookVaultManager) -> Result<(), NookError> {
        let NookEncryptedSearchCatalogHint::Sealed { encoded } = &self.target.catalog_hint else {
            return Ok(());
        };
        let store_id = &self.target.vault_store_id;
        match StoreId::parse(&manager.vault.store_id) {
            Ok(id) if &id == store_id => {}
            Err(cause) => return Err(crate::manager::ManagerError::CatalogScope(cause).into()),
            Ok(_) => {
                return Err(NookError::Database(
                    "Catalog scope did not match.".to_owned(),
                ));
            }
        }
        let store = NookDatabase::load_local_event_store(&manager.vault.store_id).await?;
        let graph = store.load_graph(&manager.vault.store_id)?;
        let recipient = EventGraphDeviceAccessRequest {
            expected_device_id: &self.target.device_id,
            expected_public_key: &self.target.device_public_key,
            expected_signing_public_key: &self.target.device_signing_public_key,
        };
        let buckets =
            SignedSearchCatalogHint::admit_published(PublishedSearchCatalogHintRequest {
                hint: SearchCatalogHintAdmitRequest {
                    encoded,
                    context: SearchCatalogHintContext {
                        store_id,
                        graph: &graph,
                    },
                },
                event_ids: &self.published,
                recipient: &recipient,
            })?;
        NookDatabase::seed_secret_search_catalog_if_empty(SeedSecretSearchCatalogRequest {
            store_id,
            buckets: &buckets,
        })
        .await
    }

    async fn install(mut self, manager: &mut NookVaultManager) -> ExtensionEventLogImportStatus {
        manager.vault.meta = mem::take(&mut self.meta);
        manager.sentinel_genesis = GenesisCeremony::Inactive;
        manager.pending_sentinel_genesis_request = ShareInvitation::Absent;
        manager.sentinel_unlock = UnlockCeremony::Inactive;
        if self.seed_catalog(manager).await.is_err() {
            tracing::warn!(
                scope = "wasm-search",
                action = "seed-extension-catalog",
                "could not seed optional encrypted catalog hint"
            );
        }
        ExtensionEventLogImportStatus::Granted {
            vault_store_id: self.target.vault_store_id,
            event_count: self.event_count,
            heads: manager.event_log.heads.clone(),
        }
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn import_extension_event_log_records(
        &mut self,
        request: ExtensionImportRequest<'_>,
    ) -> Result<ExtensionEventLogImportStatus, NookError> {
        let checked = request.check(self).await?;
        let vault_store_id = checked.target.vault_store_id.clone();
        let previous = PreviousExtensionSession::suspend(self).await?;
        match checked.merge(self).await {
            Ok(MergedExtensionImport::Granted(grant)) => {
                previous.retire();
                Ok(grant.install(self).await)
            }
            Ok(MergedExtensionImport::Denied { event_count }) => {
                // A denied import is not complete until quarantine cleanup succeeds.
                LocalEventRows::from(&vault_store_id).clear().await?;
                previous.restore(self).await?;
                Ok(ExtensionEventLogImportStatus::Denied {
                    vault_store_id,
                    event_count,
                })
            }
            Err(error) => {
                // Restoration always runs. A failed restore remains the primary
                // rejection, while a cleanup failure cannot mask the merge.
                let cleanup = LocalEventRows::from(&vault_store_id).clear().await;
                let restored = previous.restore(self).await;
                let merge = match cleanup {
                    Ok(()) => error,
                    Err(cleanup) => crate::manager::ManagerError::ExtensionCleanup {
                        merge: Box::new(error),
                        cleanup: Box::new(cleanup),
                    }
                    .into(),
                };
                match restored {
                    Ok(()) => Err(merge),
                    Err(restore) => Err(crate::manager::ManagerError::ExtensionRestore {
                        restore: Box::new(restore),
                        merge: Box::new(merge),
                    }
                    .into()),
                }
            }
        }
    }
}
