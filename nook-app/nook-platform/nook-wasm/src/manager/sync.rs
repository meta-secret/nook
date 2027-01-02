//! `sync_vault_from_storage` — periodic poll-and-merge of the remote vault.
//!
//! Returns a JS object shape (`{changed, access_status?, secrets?,
//! pending_joins?, vault_members?}`) consumed by the web layer's sync timer.
//! Event-log vaults union remote events. Projection YAML is never a sync source.

use super::sentinel::{GenesisCeremony, ShareInvitation, UnlockCeremony};
use super::{NookVaultManager, SyncOutbox};
use crate::TypedInput;
use crate::vault_api_local::NookActiveVaultSelectionState;
use crate::{NookDatabase, VaultSnapshotLookup};

use super::prepared_provider::S3Pull;
use crate::{NookError, NookStorageConnection, NookVaultSyncResult};
use nook_core::{
    ActiveVaultScope, AppKeyMembership, KeyringVaultAppGrant, KeyringVaultAppGrantKind,
    StorageConnection, StorageMode, StoreId, VaultAccessStatus, VaultFormatDocument,
};
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookVaultManager {
    /// Bind the held vault selected at startup before the first provider pull.
    /// This only scopes discovery. It grants no keys and never resets a ceremony.
    pub async fn restore_active_vault_session(
        &mut self,
        store_id: &str,
    ) -> Result<NookActiveVaultSelectionState, crate::NookRejection> {
        let selected = StoreId::parse(store_id)?;
        let id = selected.as_str();
        let refused = || NookError::Browser(nook_core::BrowserFailure::VaultSelectionFailed);
        let app_key = self.unlocked_app_key()?;
        if !self.vault.store_id.is_empty() && self.vault.store_id != id {
            return Err(refused().into());
        }
        if self.vault.store_id.is_empty()
            && (self.vault.crypto.is_unlocked()
                || self.event_log.enabled
                || !self.event_log.heads.is_empty()
                || !matches!(self.sync_outbox, SyncOutbox::Unbound)
                || matches!(self.sentinel_genesis, GenesisCeremony::Roster(_))
                || matches!(self.sentinel_unlock, UnlockCeremony::Collecting(_))
                || matches!(
                    self.pending_sentinel_genesis_request,
                    ShareInvitation::AwaitingDelivery(_)
                ))
        {
            return Err(refused().into());
        }
        let directory = NookDatabase::load_keyring_directory().await?;
        let AppKeyMembership::Enrolled(current) = directory.keyring_for_app_key(&app_key)? else {
            return Ok(NookActiveVaultSelectionState::NotSelected);
        };
        let granted = directory.keyrings().iter().any(|keyring| {
            keyring.keyring_id == current
                && KeyringVaultAppGrant {
                    keyring,
                    store_id: &selected,
                    app_id: app_key.app_id(),
                }
                .classify()
                    == KeyringVaultAppGrantKind::Granted
        });
        if !granted {
            return Ok(NookActiveVaultSelectionState::NotSelected);
        }
        let VaultSnapshotLookup::Stored(content) = NookDatabase::load_vault_blob(id).await? else {
            return Err(refused().into());
        };
        let architecture = VaultFormatDocument::from(content.as_str()).architecture()?;
        self.application
            .validate_session_access(architecture.vault_type)?;
        if NookDatabase::store_id_from_yaml(&content)? != id
            || !NookDatabase::list_vault_registry_entries()
                .await?
                .iter()
                .any(|entry| entry.store_id == id)
            || !matches!(NookDatabase::get_active_vault_id().await?, ActiveVaultScope::StoreId(active) if active == id)
        {
            return Err(refused().into());
        }
        if self.vault.store_id.is_empty() {
            id.clone_into(&mut self.vault.store_id);
        }
        Ok(NookActiveVaultSelectionState::Selected)
    }

    /// Only for additional focus/online wakes. Periodic and explicit sync always run.
    pub async fn should_sync_vault_on_wake(
        &self,
        connection: &tsify::Ts<NookStorageConnection>,
    ) -> Result<bool, crate::NookRejection> {
        let StorageConnection::S3 { connection } = connection.decode()? else {
            return Ok(true);
        };
        self.s3_wake_needed(&connection).await.map_err(Into::into)
    }

    pub async fn sync_vault_from_storage(
        &mut self,
        connection: &tsify::Ts<NookStorageConnection>,
    ) -> Result<NookVaultSyncResult, crate::NookRejection> {
        let connection = connection.decode()?;
        let storage_mode = StorageMode::from(&connection);
        tracing::debug!(
            scope = "wasm-sync",
            storage = %storage_mode,
            "sync_vault_from_storage started"
        );
        let initial_storage_mode = StorageMode::from(&self.storage);
        // `prepare_storage` clears the vault name on a mode/ref switch (it
        // assumes a *different* vault). A same-vault sync only toggles the
        // local-cache/remote tag, so preserve the vault metadata.
        self.prepare_storage_preserving_vault_metadata(&connection)
            .await?;

        if self.vault.store_id.is_empty() && storage_mode == StorageMode::Local {
            if self.vault.last_synced_content.is_empty() {
                return Ok(NookVaultSyncResult::unchanged());
            }
            self.vault.last_synced_content.clear();
            return Ok(NookVaultSyncResult::from(VaultAccessStatus::NewVault));
        }

        self.event_log.inventories.s3.pending = S3Pull::Ordinary;
        let sync_result = self.sync_event_log_from_storage().await;
        let candidate = mem::take(&mut self.event_log.inventories.s3.pending);
        let result = self
            .finish_event_log_sync(sync_result, initial_storage_mode, storage_mode)
            .await;
        if result.is_ok() {
            candidate.confirm(&mut self.event_log.inventories.s3);
        }
        result.map_err(Into::into)
    }
}

impl NookVaultManager {
    async fn finish_event_log_sync(
        &mut self,
        sync_result: Result<bool, NookError>,
        initial_storage_mode: StorageMode,
        storage_mode: StorageMode,
    ) -> Result<NookVaultSyncResult, NookError> {
        let sync_result = match sync_result {
            Ok(changed) => {
                self.build_event_log_sync_result(changed, storage_mode)
                    .await
            }
            Err(error) => Err(error),
        };
        let restore_result = match initial_storage_mode {
            StorageMode::Local => {
                self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                    .await
            }
            StorageMode::Github
            | StorageMode::GoogleDrive
            | StorageMode::ICloud
            | StorageMode::S3 => Ok(()),
        };
        match (sync_result, restore_result) {
            (Err(operation), Err(restore)) => Err(super::ManagerError::ProviderReturn {
                operation: Box::new(operation),
                restore: Box::new(restore),
            }
            .into()),
            (Err(sync_error), Ok(())) => Err(sync_error),
            (Ok(_), Err(restore_error)) => Err(restore_error),
            (Ok(result), Ok(())) => Ok(result),
        }
    }

    async fn build_event_log_sync_result(
        &mut self,
        changed: bool,
        storage_mode: StorageMode,
    ) -> Result<NookVaultSyncResult, NookError> {
        if self.vault.crypto.is_unlocked() {
            if changed {
                self.persist_projection_cache().await?;
            }
        } else {
            // Locked sentinel joiners still need share/join meta for ceremony.
            self.materialize_vault_meta_from_events().await?;
        }
        let result = NookVaultSyncResult::session(self, changed)?;
        tracing::debug!(
            scope = "wasm-sync",
            changed,
            storage = %storage_mode,
            "sync_vault_from_storage (event log)"
        );
        Ok(result)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::manager::PreparedProvider;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn startup_restores_only_the_active_held_vault_without_unlocking_it()
    -> Result<(), crate::NookRejection> {
        let mut owner = NookVaultManager::new();
        owner.delete_local_browser_data().await?;
        owner.protect_passkey_fixture().await?;
        let device = owner.unlocked_app_key()?;
        owner.initialize_genesis_vault(&device)?;
        owner.initialize_empty().await?;
        owner.ensure_keyring_after_connect(&device).await?;
        let held = owner.vault_store_id();
        let other = StoreId::generate()?;
        let mut fresh = NookVaultManager::new();
        assert!(fresh.restore_active_vault_session(&held).await.is_err());
        fresh.use_unlocked_app_key(&device, Default::default());
        assert_eq!(
            fresh.restore_active_vault_session(other.as_str()).await?,
            NookActiveVaultSelectionState::NotSelected
        );
        fresh.begin_local_keyring_creation("Work").await?;
        fresh.protect_passkey_fixture().await?;
        assert_ne!(fresh.device_id(), owner.device_id());
        assert_eq!(
            fresh.restore_active_vault_session(&held).await?,
            NookActiveVaultSelectionState::NotSelected
        );
        assert!(fresh.vault.store_id.is_empty());
        fresh.use_unlocked_app_key(&device, Default::default());
        NookDatabase::set_active_vault_id(other.as_str()).await?;
        assert!(fresh.restore_active_vault_session(&held).await.is_err());
        assert!(fresh.vault.store_id.is_empty());
        NookDatabase::switch_active_vault(&held).await?;
        fresh.application = nook_core::VaultApplication::Sentinel;
        assert!(fresh.restore_active_vault_session(&held).await.is_err());
        fresh.application = nook_core::VaultApplication::Simple;
        fresh.event_log.enabled = true;
        let refusal = fresh
            .restore_active_vault_session(&held)
            .await
            .expect_err("a running session cannot be replaced");
        assert_eq!(
            nook_core::NookFailure::from(&refusal),
            nook_core::NookFailure::Browser(nook_core::BrowserFailure::VaultSelectionFailed)
        );
        assert!(fresh.event_log.enabled);
        fresh.event_log.enabled = false;
        assert_eq!(
            fresh.restore_active_vault_session(&held).await?,
            NookActiveVaultSelectionState::Selected
        );
        assert_eq!(fresh.vault.store_id, held);
        assert!(!fresh.vault.crypto.is_unlocked());
        assert!(fresh.vault.crypto.keys().is_err());
        fresh.begin_vault_session(other.as_str())?;
        assert!(fresh.restore_active_vault_session(&held).await.is_err());
        assert_eq!(fresh.vault.store_id, other.as_str());
        owner.restore_active_vault_session(&held).await?;
        assert!(owner.vault.crypto.is_unlocked());
        owner.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn sync_rejects_an_unknown_storage_mode_before_touching_session() -> Result<(), NookError>
    {
        use serde::Serialize;
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = "store_sync_fixture".to_owned();
        let unknown = tsify::Ts::new_unchecked(
            serde_json::json!({ "mode": "unknown" })
                .serialize(&serde_wasm_bindgen::Serializer::json_compatible())?,
        );
        assert!(manager.sync_vault_from_storage(&unknown).await.is_err());
        assert_eq!(manager.vault.store_id, "store_sync_fixture");
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn local_sync_without_content_reports_a_new_vault() -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        NookDatabase::clear_event_log_mode().await?;
        let identity = nook_core::AppKey::generate();
        manager.device.id = identity.app_id().to_string();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        manager.vault.last_synced_content = "stale local projection".to_owned();

        let result = manager
            .sync_vault_from_storage(&tsify::Tsify::into_ts(&StorageConnection::Local)?)
            .await?;
        assert!(result.changed());
        assert_eq!(result.access_status()?, VaultAccessStatus::NewVault);
        NookDatabase::clear_event_log_mode().await?;
        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn local_sync_with_matching_empty_content_reports_unchanged()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        NookDatabase::clear_event_log_mode().await?;

        let result = manager
            .sync_vault_from_storage(&tsify::Tsify::into_ts(&StorageConnection::Local)?)
            .await?;
        assert!(!result.changed());
        assert!(result.access_status().is_err());

        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn local_sync_with_matching_content_returns_session_projection()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        NookDatabase::clear_event_log_mode().await?;
        manager.vault.last_synced_content.clear();
        manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;

        let result = manager
            .sync_vault_from_storage(&tsify::Tsify::into_ts(&StorageConnection::Local)?)
            .await?;
        assert!(!result.changed());
        assert!(result.access_status().is_err());
        assert!(result.vault_members().is_empty());

        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn a_mode_marker_cannot_replace_the_selected_vault_log()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        NookDatabase::set_event_log_mode().await?;
        manager.vault.store_id = StoreId::generate()?.to_string();
        manager.event_log.enabled = true;
        let local = tsify::Tsify::into_ts(&StorageConnection::Local)?;
        assert!(manager.sync_vault_from_storage(&local).await.is_err());
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::Local);
        NookDatabase::clear_event_log_mode().await?;
        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn a_locked_projection_failure_cannot_confirm_a_successful_pull() -> anyhow::Result<()> {
        use crate::storage::event_db::CorruptEventFixture;
        let store = StoreId::generate()?;
        let id = nook_core::EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
        NookDatabase::install_corrupt_event_fixture(CorruptEventFixture {
            store_id: store.as_str(),
            event_id: &id,
            bytes: b"corrupt event bytes",
        })
        .await?;
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = store.as_str().to_owned();
        assert!(!manager.vault.crypto.is_unlocked());
        let result = manager
            .finish_event_log_sync(Ok(true), StorageMode::Local, StorageMode::S3)
            .await;
        NookDatabase::clear_local_event_store(store.as_str()).await?;
        assert!(matches!(result, Err(NookError::Event(_))));
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::Local);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn event_log_sync_propagates_github_403_and_restores_local_storage() -> anyhow::Result<()>
    {
        let mut manager = NookVaultManager::new();
        manager.storage.provider =
            PreparedProvider::github_fixture("TEST-ONLY-token", "owner/repo")?;
        use crate::storage::provider_request::ProviderRequestExt;
        let forbidden = nook_core::GitHubRequest::TreeRead.answered(reqwest::StatusCode::FORBIDDEN);

        let expected = nook_core::NookFailure::from(&forbidden);
        let result = manager
            .finish_event_log_sync(Err(forbidden), StorageMode::Local, StorageMode::Github)
            .await;

        let Err(error) = result else {
            anyhow::bail!("forbidden GitHub tree must reject sync")
        };
        assert_eq!(nook_core::NookFailure::from(&error), expected);
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::Local);
        Ok(())
    }
}
