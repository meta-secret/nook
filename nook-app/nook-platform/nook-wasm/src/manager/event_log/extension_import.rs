use super::{ExtensionEventLogImportStatus, ExternalEventLogRecord, NookVaultManager};
use crate::manager::{CeremonyState, EventLogSessionState, SyncOutbox, VaultSessionState};
use crate::storage::keyring::ProtectedKeyringLookup;
use crate::storage::keyring::ProtectedLocalKeyring;
use nook_core::ActiveVaultScope;

use crate::{NookDatabase, NookError};
use nook_core::{
    AppId, DevicePublicKey, DeviceSigningPublicKey, EventGraphDeviceAccess,
    EventGraphDeviceAccessRequest, SentinelGenesisPhase, StoreId, VaultApplication,
    VaultMetaGraphProjection, VaultMetaState,
};
use nook_core::{CheckedRemoteEvent, EventId, VaultEvent};
use std::mem;

pub(in crate::manager) struct ExtensionImportTargets {
    pub(in crate::manager) store_id: StoreId,
    pub(in crate::manager) device_id: AppId,
    pub(in crate::manager) device_public_key: DevicePublicKey,
    pub(in crate::manager) device_signing_public_key: DeviceSigningPublicKey,
}

impl NookVaultManager {
    fn validate_extension_import_records(
        expected_store_id: &nook_core::StoreId,
        records: &[ExternalEventLogRecord],
    ) -> Result<(), NookError> {
        for record in records {
            let event_id = EventId::parse(&record.event_id)?;
            Self::validate_event_record_id(&event_id, &record.event)?;
            record.event.validate_encrypted_payloads()?;
            let bytes = VaultEvent::serialize_event_storage_yaml(&record.event)?;
            let record_store_id = CheckedRemoteEvent::parse(&event_id, &bytes)
                .map(CheckedRemoteEvent::into_store_id)?;
            if record_store_id != *expected_store_id {
                return Err(NookError::Database(format!(
                    "Approved vault store_id {} does not match imported store_id {}.",
                    expected_store_id.as_str(),
                    record_store_id.as_str()
                )));
            }
        }
        Ok(())
    }

    async fn restore_rejected_extension_import(
        &mut self,
        previous_active_store_id: &ActiveVaultScope,
        previous_vault: VaultSessionState,
        previous_event_log: EventLogSessionState,
        previous_sync_outbox: SyncOutbox,
    ) -> Result<(), NookError> {
        self.vault.reset();
        self.vault = previous_vault;
        self.event_log = previous_event_log;
        self.sync_outbox = previous_sync_outbox;
        if let ActiveVaultScope::StoreId(store_id) = previous_active_store_id {
            NookDatabase::switch_active_vault(store_id).await?;
        } else {
            NookDatabase::clear_active_vault_id().await?;
        }
        Ok(())
    }

    async fn require_protected_device(device_id: &AppId) -> Result<(), NookError> {
        let ProtectedLocalKeyring {
            app_id: stored_device_id,
            ..
        } = *match NookDatabase::load_wrapped_device_identity_for_app_id(device_id.as_str()).await?
        {
            ProtectedKeyringLookup::Configured(value) => Ok(value),
            ProtectedKeyringLookup::Unconfigured => Err({
                NookError::IndexedDb(
                    "Extension device protection must be configured before vault import."
                        .to_owned(),
                )
            }),
        }?;
        if stored_device_id.as_str() != device_id.as_str() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::ExtensionGrantMismatch,
            ));
        }
        Ok(())
    }

    async fn evaluate_extension_import_grant(
        &mut self,
        targets: &ExtensionImportTargets,
        event_count: usize,
    ) -> Result<ExtensionEventLogImportStatus, NookError> {
        if self.vault.store_id != targets.store_id.as_str() {
            return Err(NookError::Database(format!(
                "Approved vault store_id {} does not match imported store_id {}.",
                targets.store_id.as_str(),
                self.vault.store_id
            )));
        }

        let store = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
        let graph = store.load_graph(&self.vault.store_id)?;
        let has_active_grant =
            EventGraphDeviceAccess::from(&graph).has_access(&EventGraphDeviceAccessRequest {
                expected_device_id: &targets.device_id,
                expected_public_key: &targets.device_public_key,
                expected_signing_public_key: &targets.device_signing_public_key,
            })?;
        // Derive envelopes from the same loaded graph, not a prior in-memory
        // meta snapshot that may disagree after quarantine filtering.
        let mut granted_meta = VaultMetaState::default();
        VaultMetaGraphProjection::from(&graph).materialize(&mut granted_meta)?;
        let auth_id = targets.device_public_key.auth_id()?;
        let has_device_envelope = granted_meta.auth.contains_key(&auth_id);
        let access_granted = has_active_grant && has_device_envelope;
        if access_granted {
            self.vault.meta = granted_meta;
        }

        Ok(ExtensionEventLogImportStatus {
            vault_store_id: targets.store_id.as_str().to_owned(),
            event_count,
            heads: self.event_log.heads.clone(),
            access_granted,
        })
    }

    async fn reject_extension_import(
        &mut self,
        store_id: &str,
        previous_active_store_id: &ActiveVaultScope,
        previous_vault: VaultSessionState,
        previous_event_log: EventLogSessionState,
        previous_sync_outbox: SyncOutbox,
        require_clear: bool,
    ) -> Result<(), NookError> {
        // Drop poisoned/quarantined bytes for this vault so a later Approve
        // retry is not permanently blocked by the rejected import.
        if require_clear {
            NookDatabase::clear_local_event_store(store_id).await?;
        } else {
            NookDatabase::clear_local_event_store(store_id).await.ok();
        }
        self.restore_rejected_extension_import(
            previous_active_store_id,
            previous_vault,
            previous_event_log,
            previous_sync_outbox,
        )
        .await
    }

    /// Import the website's encrypted event-log projection for the extension.
    ///
    /// The caller transports bytes only. Rust owns every trust decision: the
    /// application capability, protected local device identity, canonical event
    /// ids/signatures, vault store id, and current (non-revoked) device grant.
    pub(in crate::manager) async fn import_extension_event_log_records(
        &mut self,
        records: Vec<ExternalEventLogRecord>,
        resolve_targets: impl FnOnce() -> Result<ExtensionImportTargets, NookError>,
    ) -> Result<ExtensionEventLogImportStatus, NookError> {
        if self.application != VaultApplication::Extension {
            return Err(NookError::Database(
                "Extension event-log import requires the extension application capability."
                    .to_owned(),
            ));
        }
        if records.is_empty() {
            return Err(NookError::Database(
                "Extension event-log import requires at least one event.".to_owned(),
            ));
        }

        // Check application authority and record presence before decoding host input.
        let targets = resolve_targets()?;
        Self::require_protected_device(&targets.device_id).await?;
        if self.device.public_app_id() != targets.device_id.as_str() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::ExtensionGrantMismatch,
            ));
        }
        Self::validate_extension_import_records(&targets.store_id, &records)?;

        let previous_active_store_id = NookDatabase::get_active_vault_id().await?;
        let mut previous_vault = mem::take(&mut self.vault);
        let mut previous_event_log = mem::take(&mut self.event_log);
        let previous_sync_outbox = mem::take(&mut self.sync_outbox);
        let import = async {
            let merged = self.sync_external_event_log_records(records).await?;
            self.evaluate_extension_import_grant(&targets, merged.len())
                .await
        }
        .await;
        match import {
            Ok(status) if status.access_granted => {
                previous_vault.reset();
                previous_event_log.reset();
                // Dropping the previous outbox wipes its credential.
                drop(previous_sync_outbox);
                self.sentinel_genesis = CeremonyState::Inactive;
                self.sentinel_genesis_phase = SentinelGenesisPhase::Inactive;
                self.pending_sentinel_genesis_request = CeremonyState::Inactive;
                self.sentinel_unlock = CeremonyState::Inactive;
                Ok(status)
            }
            Ok(status) => {
                self.reject_extension_import(
                    targets.store_id.as_str(),
                    &previous_active_store_id,
                    previous_vault,
                    previous_event_log,
                    previous_sync_outbox,
                    true,
                )
                .await?;
                Ok(ExtensionEventLogImportStatus {
                    vault_store_id: targets.store_id.as_str().to_owned(),
                    event_count: status.event_count,
                    heads: Vec::new(),
                    access_granted: false,
                })
            }
            Err(error) => {
                self.reject_extension_import(
                    targets.store_id.as_str(),
                    &previous_active_store_id,
                    previous_vault,
                    previous_event_log,
                    previous_sync_outbox,
                    false,
                )
                .await?;
                Err(error)
            }
        }
    }
}
