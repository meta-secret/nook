//! `NookVaultManager` — the session state object that crosses the
//! wasm-bindgen boundary.
//!
//! The struct lives here; its public methods are spread across topic-based
//! submodules so each file holds one coherent concern:
//!
//! - [`connect`] — `connect` / `connect_fresh` / `assess_vault_connect` /
//!   genesis initialisation.
//! - [`sync`] — `sync_vault_from_storage` (periodic poll, mode-aware).
//! - [`multi_device`] — `init_device`, `list_pending_joins`,
//!   `list_vault_members`, request/approve/enroll flows.
//! - [`secrets`] — `add_secret` / `delete_secret`, search, password & id
//!   generation.
//! - [`status`] — direct and detached status channel reads.
//!
//! Cross-cutting plumbing (`prepare_storage`, `fetch_local_vault_content`,
//! `ensure_event_log_ready`, device-identity helpers, vault-key application) stays
//! in this file because every submodule depends on it.

use crate::VaultSnapshotLookup;

struct StorageInstallation<'a> {
    prepared: PreparedProvider,
    connection: &'a StorageConnection,
}

use crate::AuthProviderDatabase;
use crate::LoggerState;
use crate::NookDatabase;
use crate::storage::generation::SimpleGeneration;
use crate::storage::local_folder::LocalFolderHandles;
use nook_core::{
    AppKey, DeviceIdentitySecret, MultiDeviceError, StorageConnection, StorageMode, SymmetricKey,
    VaultKeys, VaultNameRef, VaultSessionProjection, VaultStoreIdentityRef, VaultType,
    VaultVersionWrite,
};
use nook_core::{
    VaultContent, VaultContentMetadata, VaultMetaState, VaultOperation, VaultProjectionCache,
};
use secrecy::{ExposeSecret, SecretString};
use std::mem;
mod access_check;
mod authenticator_enrollment;
mod authenticator_fill;
mod companion_pairing;
mod connect;
mod device_protection;
pub use device_protection::device_passphrase::{
    NookDevicePassphraseEntry, NookDevicePassphraseSetup,
};
use device_protection::first_device::FirstDeviceSlot;
pub use device_protection::first_device::NookPendingFirstDevice;
mod diagnostics;
mod error;
pub use error::ManagerError;
mod event_log;
mod genesis;
mod keyring;
mod keyring_control;
mod keyring_discovery;
mod local_keyring;
mod login_fill;
mod login_save;
mod member_lifecycle;
mod multi_device;
mod passkeys;
mod personal_fill;
mod prepared_provider;
mod search_catalog;
mod secrets;
mod self_enrollment;
mod sentinel;
mod session;
mod site_secret_listing;
mod status;
mod sync;
mod verified_access;

pub use companion_pairing::{
    NookCompanionPairingApprovalAuthority, NookCompanionPairingCandidateFailure,
    NookCompanionPairingCandidateOutcome, NookCompanionPairingCandidateOutcomeState,
    NookCompanionPairingExtensionEndpoint, NookPreparedCompanionPairingActivation,
    NookPrevalidatedCompanionPairingApproval, NookStoredCompanionPairingActivationCandidate,
};
pub use secrets::{
    NookEventLogRecords, NookEventLogStorageRecord, NookExtensionEventLogImportStatus,
    NookExternalEventLogRecords,
};
pub use sentinel::NookSentinelStoredDeliveriesRequest;
pub(crate) use sentinel::{PendingSentinelGenesisFinalization, StoredSentinelGenesisDelivery};
pub use session::{NookVaultManager, NookVaultNameState};
pub use status::{NookVaultStatusBatch, NookVaultStatusMessage, NookVaultStatusReceiver};
mod grant_authority;

pub(in crate::manager) use prepared_provider::{
    PreparedProvider, PreparedRemote, ProviderCacheRef, ProviderPreparation, ProviderSwitch,
};
pub(in crate::manager) use session::{
    EventLogSessionState, OutboxTarget, RecoveryEnrollment, SearchCatalogRestore,
    SearchCatalogState, StorageSession, SyncOutbox, VaultCryptoState, VaultNameState,
    VaultSessionState,
};

use crate::NookError;
use crate::{NookJoinRequest, NookSecretRecord, NookVaultArchitecture, NookVaultMember};
use sentinel::{GenesisCeremony, ShareInvitation, UnlockCeremony};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen(getter)]
    pub fn storage_mode(&self) -> String {
        StorageMode::from(&self.storage).to_string()
    }

    #[wasm_bindgen(getter, js_name = vaultApplication)]
    pub fn vault_application(&self) -> nook_core::VaultApplication {
        self.application
    }

    #[wasm_bindgen(getter, js_name = vaultStoreId)]
    pub fn vault_store_id(&self) -> String {
        self.vault.store_id.clone()
    }

    #[wasm_bindgen(getter, js_name = vaultStoreIdPresence)]
    pub fn vault_store_id_presence(
        &self,
    ) -> Result<crate::NookStoreIdPresence, crate::NookRejection> {
        crate::NookStoreIdPresence::try_from(self.vault.store_id.as_str()).map_err(Into::into)
    }

    #[wasm_bindgen(getter, js_name = vaultVersion)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the vault version to JavaScript as a bigint"
        )
    )]
    pub fn vault_version(&self) -> u64 {
        self.vault.vault_version
    }

    #[wasm_bindgen(getter, js_name = vaultArchitecture)]
    pub fn vault_architecture(&self) -> NookVaultArchitecture {
        NookVaultArchitecture::from(self.vault.architecture.clone())
    }

    #[wasm_bindgen]
    pub fn set_vault_architecture(
        &mut self,
        architecture: &NookVaultArchitecture,
    ) -> Result<(), crate::NookRejection> {
        let architecture: &nook_core::VaultArchitecture = architecture.into();
        architecture.validate().map_err(NookError::from)?;
        self.application
            .validate_session_access(architecture.vault_type)
            .map_err(NookError::from)?;
        if !self.vault.store_id.is_empty() && architecture != &self.vault.architecture {
            return Err(NookError::invariant(
                "Vault architecture is immutable after vault creation.",
            )
            .into());
        }
        architecture
            .validate_records(&self.stored_records_snapshot()?)
            .map_err(nook_core::VaultFormatError::from)
            .map_err(NookError::from)?;
        self.vault.architecture.clone_from(architecture);
        Ok(())
    }

    #[wasm_bindgen]
    pub fn can_create_secret_for_vault_architecture(&self) -> bool {
        self.stored_records_snapshot().is_ok_and(|records| {
            self.vault
                .architecture
                .can_create_secret_with_records(&records)
        })
    }

    #[wasm_bindgen(getter, js_name = vaultNameState)]
    pub fn vault_name_state(&self) -> NookVaultNameState {
        (&self.vault.vault_name).into()
    }

    #[wasm_bindgen(getter, js_name = vaultName)]
    pub fn vault_name(&self) -> Result<String, crate::NookRejection> {
        match &self.vault.vault_name {
            VaultNameState::Unnamed => Err(NookError::invariant("vault is unnamed").into()),
            VaultNameState::Named(name) => Ok(name.clone()),
        }
    }

    /// Name the open vault for every member: the name is recorded in the
    /// vault event log, encrypted under the vault key, and projected back.
    #[wasm_bindgen]
    pub async fn set_vault_name(&mut self, name: &str) -> Result<(), crate::NookRejection> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(NookError::invariant("Vault name cannot be empty.").into());
        }
        self.ensure_vault_crypto_from_cache().await?;
        let ciphertext = self.vault.crypto.get()?.encrypt_value(trimmed)?;
        self.persist_vault_change(vec![VaultOperation::VaultNamed {
            name: nook_core::OpaqueCiphertext::from(ciphertext),
        }])
        .await?;
        Ok(())
    }

    fn assign_vault_name(&mut self, name: &str) {
        let trimmed = name.trim();
        self.vault.vault_name = if trimmed.is_empty() {
            VaultNameState::Unnamed
        } else {
            VaultNameState::Named(trimmed.to_owned())
        };
    }

    #[wasm_bindgen(getter)]
    pub fn device_id(&self) -> String {
        self.device.id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn device_public_key(&self) -> String {
        if !self.device.has_private_key() {
            return String::new();
        }
        // The published getter represents an unusable identity as an absent key.
        // Rust operations use device_identity() and retain its typed rejection.
        match self.device_identity() {
            Ok(identity) => String::from(identity.public_key()),
            Err(_) => String::new(),
        }
    }

    /// Drop in-memory vault session state when switching storage providers.
    /// Device identity and configured storage credentials are preserved.
    #[wasm_bindgen]
    pub fn reset_vault_session(&mut self) {
        self.vault.reset();
        self.event_log.reset();
        self.end_private_operations();
    }

    /// Start a fresh session for the vault this browser selected, so every
    /// later sync reads that vault and never has to discover or choose one.
    /// A malformed id is refused before the current session is touched.
    #[wasm_bindgen]
    pub fn begin_vault_session(&mut self, store_id: &str) -> Result<(), crate::NookRejection> {
        let store_id = nook_core::StoreId::parse(store_id)?;
        self.reset_vault_session();
        self.vault.store_id = store_id.as_str().to_owned();
        Ok(())
    }

    /// Zeroize the active session and clear every Nook-owned browser database.
    /// Remote sync replicas and platform authenticator credentials are not touched.
    #[wasm_bindgen]
    pub async fn delete_local_browser_data(&mut self) -> Result<(), crate::NookRejection> {
        self.reset_vault_session();
        // Replacing the session drops the prepared provider, whose
        // credential wipes itself.
        self.storage = StorageSession::default();
        self.device.id.clear();
        self.device.ceremony_rp = nook_core::CreationRpId::Unrecorded;
        self.device.identity_private_key = SecretString::default();
        self.device.authentication = session::DeviceAuthentication::Unverified;

        let mut errors = Vec::new();
        if let Err(error) = LoggerState::clear_logs_db().await {
            errors.push(error);
        }
        if let Err(error) = LocalFolderHandles::current().clear().await {
            errors.push(error);
        }
        if let Err(error) = AuthProviderDatabase::clear_auth_providers_db().await {
            errors.push(error);
        }
        if let Err(error) = SimpleGeneration::clear_browser_vaults().await {
            errors.push(error);
        }
        let mut errors = errors.into_iter();
        match errors.next() {
            None => Ok(()),
            Some(first) => Err(ManagerError::BrowserCleanup {
                first: Box::new(first),
                remaining: errors.collect(),
            }
            .into()),
        }
    }
}

impl NookVaultManager {
    pub(crate) fn query_secret_page(
        &self,
        query: &str,
        secret_type_filter: nook_core::SecretTypeFilter,
        offset: u32,
        limit: u32,
    ) -> Result<nook_core::SecretPage, NookError> {
        let crypto = self.vault.crypto.get()?;
        let offset = usize::try_from(offset).unwrap_or(usize::MAX);
        let limit = usize::try_from(limit).unwrap_or(nook_core::DEFAULT_SECRET_PAGE_SIZE);
        if let session::SessionCatalogAvailability::Ready(catalog) =
            session::SessionCatalogAvailability::from(&self.vault)
        {
            return Ok(catalog.query(query, secret_type_filter, offset.into(), limit.into()));
        }
        Ok(
            nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).query(
                query,
                secret_type_filter,
                offset.into(),
                limit.into(),
            )?,
        )
    }

    /// Typed secret list for the active decrypted session.
    pub(crate) fn get_records(&self) -> Result<Vec<NookSecretRecord>, NookError> {
        let crypto = self.vault.crypto.get()?;
        self.vault
            .meta
            .secrets
            .keys()
            .map(|id| {
                nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto)
                    .decrypt(id)
                    .map(NookSecretRecord::from)
                    .map_err(NookError::from)
            })
            .collect()
    }

    pub(crate) fn pending_joins(&self) -> Result<Vec<NookJoinRequest>, NookError> {
        Ok(
            nook_core::VaultRecordView::from(self.stored_records_snapshot()?.as_slice())
                .list_join_requests()?
                .into_iter()
                .map(NookJoinRequest::from)
                .collect(),
        )
    }

    /// Sync can report the public vault state before its member key is unlocked.
    pub(crate) fn sync_vault_members(&self) -> Result<Vec<NookVaultMember>, NookError> {
        match &self.vault.crypto {
            VaultCryptoState::Locked => Ok(Vec::new()),
            VaultCryptoState::Unlocked(_) => self.vault_members(),
        }
    }

    pub(crate) fn vault_members(&self) -> Result<Vec<NookVaultMember>, NookError> {
        Ok(
            nook_core::VaultMember::resolve_member_roster(nook_core::ResolveMemberRosterRequest {
                records: &self.stored_records_snapshot()?,
                members_key: &self.vault.crypto.keys()?.members_key,
            })?
            .into_iter()
            .map(NookVaultMember::from)
            .collect(),
        )
    }

    pub(in crate::manager) fn serialize_current_projection_yaml(
        &self,
    ) -> Result<String, NookError> {
        if self.vault.store_id.is_empty() {
            return Err(NookError::Database(
                "Vault store id is not initialized.".to_owned(),
            ));
        }
        let records = self.stored_records_snapshot()?;
        Ok(
            nook_core::VaultRecordSet::serialize_yaml_with_name_architecture(
                &records,
                VaultStoreIdentityRef::Assigned(self.vault.store_id.as_str()),
                VaultNameRef::from(&self.vault.vault_name),
                VaultVersionWrite::Initial,
                &self.vault.architecture,
            )?
            .into_inner(),
        )
    }

    pub(crate) fn device_identity(&self) -> Result<nook_core::AppKey, NookError> {
        Ok(AppKey::try_from(&DeviceIdentitySecret::parse(
            self.device.identity_private_key.expose_secret(),
        )?)?)
    }

    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    pub(crate) fn set_test_app_key(&mut self, identity: &nook_core::AppKey) {
        self.device.id = identity.app_id().as_str().to_owned();
        self.device.identity_private_key = identity.secret_string().into_inner().into();
    }

    #[cfg(test)]
    pub(crate) async fn protect_test_identity(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<(), NookError> {
        let record = NookDatabase::passkey_fixture(identity)?;
        let saved = NookDatabase::save_new_protected_local_keyring(
            crate::storage::keyring::KeyringDbSaveNewProtectedLocalKeyring {
                app_key: identity,
                record: &record,
                label: "Test identity",
            },
        )
        .await?;
        self.use_unlocked_app_key(identity, saved.signing_public_key);
        self.device.authentication = (&record).into();
        Ok(())
    }

    /// Adopt the cache metadata for the selected store before replaying signed events.
    pub(in crate::manager) fn capture_vault_metadata(
        &mut self,
        content: &str,
    ) -> Result<(), NookError> {
        let metadata = VaultContentMetadata::try_from(VaultContent::from(content))?;
        self.application
            .validate_session_access(metadata.architecture.vault_type)?;
        self.vault.store_id = metadata.store_id;
        self.vault.vault_name = VaultNameState::Named(metadata.vault_name);
        self.vault.vault_version = metadata.version.into();
        self.vault.architecture = metadata.architecture;
        Ok(())
    }

    pub(in crate::manager) fn apply_vault_keys(
        &mut self,
        keys: VaultKeys,
    ) -> Result<(), NookError> {
        let crypto = VaultCryptoState::try_from(keys)?;
        self.vault.projection = VaultSessionProjection::Unhydrated;
        self.event_log.checkpoint = event_log::PullCheckpoint::Unverified;
        self.vault.crypto = crypto;
        Ok(())
    }

    fn end_private_operations(&mut self) {
        self.first_device = FirstDeviceSlot::default();
        self.sentinel_genesis = GenesisCeremony::Inactive;
        self.pending_sentinel_genesis_request = ShareInvitation::Absent;
        self.sentinel_unlock = UnlockCeremony::Inactive;
        // Drop the live credential without acknowledging any durable outbox rows.
        self.sync_outbox = SyncOutbox::Unbound;
        self.clear_keyring_passkey_check();
        self.recovery_passphrase = RecoveryEnrollment::Idle;
    }

    pub(in crate::manager) fn clear_vault_keys(&mut self) {
        self.event_log.clear_discovery();
        self.vault.projection = VaultSessionProjection::Unhydrated;
        self.vault.crypto = VaultCryptoState::Locked;
    }

    /// Restore `VaultCrypto` from the local projection-cache YAML when the in-memory
    /// session lost it (for example after switching sync providers).
    pub(in crate::manager) async fn ensure_vault_crypto_from_cache(
        &mut self,
    ) -> Result<(), NookError> {
        if self.vault.crypto.is_unlocked() {
            return Ok(());
        }
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            return Err(MultiDeviceError::SentinelCeremonyRequired.into());
        }
        let identity = self.unlocked_app_key()?;
        let restore = |cache: &str| -> Result<VaultKeys, NookError> {
            let session_store;
            let scope = if self.vault.store_id.trim().is_empty() {
                nook_core::ProjectionCacheScope::Unselected
            } else {
                session_store = nook_core::StoreId::parse(self.vault.store_id.trim())?;
                nook_core::ProjectionCacheScope::Vault(&session_store)
            };
            Ok(VaultProjectionCache::from(cache)
                .bind(scope)?
                .unlock(&identity)?)
        };
        if !self.vault.last_synced_content.trim().is_empty() {
            let keys = restore(&self.vault.last_synced_content)?;
            self.apply_vault_keys(keys)?;
            return Ok(());
        }
        // The stored cache is the active local vault's, which need not be the
        // vault this session reads: only that vault's own cache unlocks it.
        if let VaultSnapshotLookup::Stored(cache) = NookDatabase::load_from_indexed_db().await?
            && !cache.trim().is_empty()
        {
            let keys = restore(&cache)?;
            self.apply_vault_keys(keys)?;
            self.vault.last_synced_content = cache;
            return Ok(());
        }
        Err(NookError::Precondition(
            nook_core::EnginePrecondition::VaultLocked,
        ))
    }

    /// Only the signed graph and its checkpoints can add roster members.
    fn project_member_records(
        graph: &nook_core::EventGraph,
        meta: &mut VaultMetaState,
        members_key: &SymmetricKey,
    ) -> Result<bool, NookError> {
        match nook_core::VaultMetaGraphProjection::from(graph)
            .project_member_records(meta, members_key)?
        {
            nook_core::MemberRecordProjection::Unchanged => Ok(false),
            nook_core::MemberRecordProjection::Updated(records) => {
                meta.replace_member_records(&records)?;
                Ok(true)
            }
        }
    }

    pub(in crate::manager) async fn ensure_vault_roster_hydrated(
        &mut self,
    ) -> Result<bool, NookError> {
        if self.vault.architecture.vault_type != VaultType::Simple
            || !self.vault.crypto.is_unlocked()
            || self.vault.store_id.is_empty()
        {
            return Ok(false);
        }
        let store = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
        let graph = store.load_graph(&self.vault.store_id)?;
        let members_key = &self.vault.crypto.keys()?.members_key;
        let changed = Self::project_member_records(&graph, &mut self.vault.meta, members_key)?;
        if changed {
            self.persist_projection_cache().await?;
        }
        Ok(changed)
    }

    pub(in crate::manager) fn stored_records_snapshot(
        &self,
    ) -> Result<Vec<nook_core::StoredSecretRecord>, MultiDeviceError> {
        self.vault.meta.to_stored_records()
    }

    pub(in crate::manager) fn needs_genesis_persist(&self) -> Result<bool, NookError> {
        Ok(
            !nook_core::VaultRecordView::from(self.stored_records_snapshot()?.as_slice())
                .has_multi_device_records()?,
        )
    }

    /// Prepare one connection as the session's storage. The prepared
    /// provider is assigned once, so a failed prepare keeps the previous one;
    /// the provider it replaces drops, and its credential wipes itself.
    pub(in crate::manager) async fn prepare_storage(
        &mut self,
        connection: &StorageConnection,
    ) -> Result<(), NookError> {
        let prepared = PreparedProvider::prepare(ProviderPreparation {
            connection,
            status: &self.status.tx,
        })
        .await?;

        self.install_storage(StorageInstallation {
            prepared,
            connection,
        });
        Ok(())
    }

    /// Install only a fully prepared provider. A temporary operation can
    /// keep the original handle to restore without another network request.
    fn install_storage(&mut self, installation: StorageInstallation<'_>) -> PreparedProvider {
        let StorageInstallation {
            prepared,
            connection,
        } = installation;
        let previous = mem::replace(&mut self.storage.provider, prepared);
        if let ProviderSwitch::OtherStorage = ProviderCacheRef::from(&previous)
            .switch_to(&ProviderCacheRef::from(&self.storage.provider))
        {
            self.clear_keyring_passkey_check();
            self.vault.vault_name = VaultNameState::Unnamed;
        }
        if let PreparedProvider::Remote(remote) = &self.storage.provider {
            self.sync_outbox = SyncOutbox::Bound(OutboxTarget {
                provider: remote.into(),
                connection: connection.clone(),
            });
        }
        previous
    }

    pub(in crate::manager) async fn prepare_storage_preserving_vault_metadata(
        &mut self,
        connection: &StorageConnection,
    ) -> Result<(), NookError> {
        let vault_name = self.vault.vault_name.clone();
        self.prepare_storage(connection).await?;
        self.vault.vault_name = vault_name;
        Ok(())
    }

    async fn fetch_local_vault_content(&self) -> Result<String, NookError> {
        drop(self.status.tx.send("IDB_LOAD_START".to_owned()));
        let stored = NookDatabase::load_from_indexed_db().await?;
        drop(self.status.tx.send("IDB_LOAD_SUCCESS".to_owned()));
        Ok(match stored {
            VaultSnapshotLookup::Stored(content) => content,
            VaultSnapshotLookup::NotStored => String::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{VaultNameRef, VaultStoreIdentityRef, VaultVersionWrite};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn vault_name_assignment_trims_and_clears_blank_values() {
        let mut manager = NookVaultManager::new();

        manager.assign_vault_name("  Personal  ");
        assert_eq!(manager.vault_name_state(), NookVaultNameState::Named);
        assert_eq!(
            VaultNameRef::from(&manager.vault.vault_name),
            VaultNameRef::Named("Personal")
        );
        assert!(matches!(
            manager.vault.vault_name,
            VaultNameState::Named(ref name) if name == "Personal"
        ));

        manager.assign_vault_name(" \t ");
        assert_eq!(manager.vault_name_state(), NookVaultNameState::Unnamed);
        assert_eq!(
            VaultNameRef::from(&manager.vault.vault_name),
            VaultNameRef::Unnamed
        );
        assert!(matches!(manager.vault.vault_name, VaultNameState::Unnamed));
    }

    #[wasm_bindgen_test]
    fn device_public_key_projects_only_a_valid_identity() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        assert!(manager.device_public_key().is_empty());

        let identity = AppKey::generate();
        let expected = String::from(identity.public_key());
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        assert_eq!(manager.device_public_key(), expected);

        let rejected = "TEST-ONLY-rejected-device-identity";
        manager.device.identity_private_key = rejected.into();
        let Err(error) = manager.device_identity() else {
            anyhow::bail!("malformed identity accepted");
        };
        assert!(
            std::error::Error::source(&error)
                .is_some_and(|cause| cause.is::<nook_core::ValidationError>())
        );
        assert!(!format!("{error:?}").contains(rejected));
        assert!(manager.device_public_key().is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn sync_target_retains_the_store_id_rejection() -> anyhow::Result<()> {
        use std::error::Error;

        let manager = NookVaultManager::new();
        let Err(error) = nook_core::EventLogLocation::try_from(&manager.vault) else {
            anyhow::bail!("an unselected vault acquired a sync target");
        };
        let cause = error
            .source()
            .and_then(|cause| cause.downcast_ref::<ManagerError>())
            .ok_or_else(|| anyhow::anyhow!("missing manager cause"))?;
        assert!(matches!(cause, ManagerError::SyncTarget(_)));
        assert!(
            cause
                .source()
                .is_some_and(|cause| cause.is::<nook_core::ValidationError>())
        );
        assert_eq!(
            error.to_string(),
            "Database error: Choose a vault before syncing its events."
        );
        assert_eq!(
            nook_core::NookFailure::from(&error),
            nook_core::NookFailure::Engine(nook_core::EngineFailure::Precondition(
                nook_core::EnginePrecondition::StateInvariant
            ))
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn reset_session_keeps_device_and_provider_configuration() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        let identity = AppKey::generate();
        manager.device.id = "device-stable".to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        manager.storage.provider =
            PreparedProvider::github_fixture("provider-token", "owner/repo")?;
        manager.vault.store_id = "store_sessionreset1".to_owned();
        manager.sync_outbox = SyncOutbox::Bound(OutboxTarget {
            provider: (&manager.storage.provider).into(),
            connection: StorageConnection::Local,
        });

        manager.reset_vault_session();

        assert_eq!(manager.device.id, "device-stable");
        assert!(manager.device.has_private_key());
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("github:owner/repo:")
        );
        assert!(manager.vault.store_id.is_empty());
        assert!(matches!(manager.sync_outbox, SyncOutbox::Unbound));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn projection_serialization_requires_a_store_identity() {
        let manager = NookVaultManager::new();
        assert!(matches!(
            manager.serialize_current_projection_yaml(),
            Err(NookError::Database(message)) if message == "Vault store id is not initialized."
        ));
    }

    #[wasm_bindgen_test]
    fn capture_metadata_adopts_metadata_and_version() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        let store_id = nook_core::StoreId::generate()?;
        let yaml = nook_core::VaultRecordSet::serialize_yaml_with_name_architecture(
            &[],
            VaultStoreIdentityRef::Assigned(store_id.as_str()),
            VaultNameRef::Named("Captured"),
            VaultVersionWrite::Initial,
            &manager.vault.architecture,
        )?
        .into_inner();

        manager.capture_vault_metadata(&yaml)?;

        assert_eq!(manager.vault.store_id, store_id.as_str());
        assert!(matches!(
            manager.vault.vault_name,
            VaultNameState::Named(ref name) if name == "Captured"
        ));
        assert_eq!(manager.vault.vault_version, 0);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn unlocked_app_key_requires_authorization() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        assert!(manager.unlocked_app_key().is_err());

        let identity = AppKey::generate();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        assert_eq!(manager.unlocked_app_key()?.app_id(), identity.app_id());
        Ok(())
    }

    #[wasm_bindgen_test]
    /// The cache names stay the ones this browser has always stored under.
    fn local_cache_reference_names_each_prepared_storage() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("local")
        );
        manager.storage.provider = PreparedProvider::github_fixture("token", "owner/repo")?;
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("github:owner/repo:")
        );
        manager.storage.provider = PreparedProvider::drive_fixture("token", "folder-a")?;
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("drive:folder-a")
        );
        manager.storage.provider = PreparedProvider::drive_fixture("token", "folder-b")?;
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("drive:folder-b")
        );
        manager.storage.provider = PreparedProvider::from(WasmFixture::s3_connection()?);
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("s3:http://127.0.0.1:8333/nook-dev/e2e")
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn s3_storage_is_prepared_from_its_connection_alone() -> anyhow::Result<()> {
        let connection = StorageConnection::S3 {
            connection: WasmFixture::s3_connection()?,
        };
        let mut manager = NookVaultManager::new();
        // Preparing S3 reads nothing yet: the first request signs with the key.
        manager.prepare_storage(&connection).await?;
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::S3);
        // The cache and the outbox name the location, never the key.
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("s3:http://127.0.0.1:8333/nook-dev/e2e")
        );
        let SyncOutbox::Bound(target) = &manager.sync_outbox else {
            anyhow::bail!("preparing a provider binds the outbox");
        };
        assert_eq!(
            target.provider,
            ProviderCacheRef::from(&manager.storage.provider)
        );
        assert_eq!(target.connection, connection);
        assert_eq!(
            target.provider,
            ProviderCacheRef::from("s3:http://127.0.0.1:8333/nook-dev/e2e")
        );

        manager.prepare_storage(&StorageConnection::Local).await?;
        assert!(matches!(
            manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        // A local session keeps pushing to the provider it last prepared.
        assert!(matches!(manager.sync_outbox, SyncOutbox::Bound(_)));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn moving_to_other_storage_resets_vault_metadata_unless_preserved() -> anyhow::Result<()>
    {
        let s3 = StorageConnection::S3 {
            connection: WasmFixture::s3_connection()?,
        };
        let mut manager = NookVaultManager::new();
        manager.vault.vault_name = VaultNameState::Named("Kept".to_owned());
        manager
            .prepare_storage_preserving_vault_metadata(&s3)
            .await?;
        assert!(matches!(&manager.vault.vault_name, VaultNameState::Named(name) if name == "Kept"));
        // The same storage again is no move.
        manager.prepare_storage(&s3).await?;
        assert!(matches!(&manager.vault.vault_name, VaultNameState::Named(name) if name == "Kept"));
        manager.prepare_storage(&StorageConnection::Local).await?;
        assert!(matches!(manager.vault.vault_name, VaultNameState::Unnamed));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg(feature = "browser-wasm-tests")]
    async fn a_malformed_event_reaches_no_prepared_provider() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::FetchStub;
        let mut manager = NookVaultManager::new();
        manager.storage.provider = PreparedProvider::from(WasmFixture::s3_connection()?);
        manager.vault.store_id = nook_core::StoreId::generate()?.as_str().to_owned();
        let stub = FetchStub::install(Vec::new())?;
        let event_id = nook_core::EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        match manager
            .publish_events_at(
                &nook_core::EventLogLocation::try_from(&manager.vault)?,
                super::event_log::ManifestWrite {
                    approved: &std::collections::BTreeSet::new(),
                    events: &[(event_id, b"not an event".to_vec().into())],
                },
            )
            .await
        {
            Err(
                error @ NookError::Storage(crate::storage::StorageError::ProviderEvent {
                    provider: crate::storage::checked_event_write::EventWriteProvider::S3,
                    ..
                }),
            ) => {
                assert!(
                    error
                        .to_string()
                        .starts_with("Serialization error: S3 event parse:")
                );
            }
            Err(error) => return Err(anyhow::Error::new(error).context("unexpected refusal")),
            Ok(()) => anyhow::bail!("a malformed event was written"),
        }
        assert!(stub.calls().is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg(feature = "browser-wasm-tests")]
    async fn a_failed_prepare_keeps_the_previous_provider() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        let mut manager = NookVaultManager::new();
        manager.storage.provider = PreparedProvider::from(WasmFixture::s3_connection()?);
        let _stub =
            FetchStub::install(vec![FetchRoute::failing("GET", "api.github.com/user", 401)])?;
        let github = WasmFixture::github_connection("rejected-token", "repo")?;
        assert!(manager.prepare_storage(&github).await.is_err());
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::S3);
        assert_eq!(
            ProviderCacheRef::from(&manager.storage.provider),
            ProviderCacheRef::from("s3:http://127.0.0.1:8333/nook-dev/e2e")
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn stored_snapshot_and_genesis_requirement_follow_current_records() -> Result<(), NookError> {
        let manager = NookVaultManager::new();
        assert!(manager.stored_records_snapshot()?.is_empty());
        assert!(manager.needs_genesis_persist()?);
        Ok(())
    }
}

// ---- Cross-cutting private helpers ----------------------------------------
//
// These are called from multiple submodules of `manager` and therefore live
// here at the parent. Visibility is `pub(in crate::manager)` so the
// submodules can call them without leaking into the rest of the crate.
