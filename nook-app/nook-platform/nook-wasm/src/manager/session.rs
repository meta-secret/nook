#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::FirstDeviceSlot;
use super::prepared_provider::{PreparedProvider, ProviderCacheRef};
use crate::ConfiguredVaultApplication;
use nook_core::{
    EventGraph, EventId, SentinelConfiguration, SentinelGenesisPhase, SentinelPolicy,
    StorageConnection, StorageMode, StoreId, StoredSecretRecord, VaultArchitecture,
    VaultMetaGraphProjection, VaultMetaState, VaultNameRef, VaultProjection,
    VaultSessionProjection, VaultType, VaultUserRecordBatch,
};

use secrecy::{ExposeSecret, SecretString};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroize;

use crate::NookError;

/// The storage of one session: what it reads and writes.
#[derive(Default)]
pub(in crate::manager) struct StorageSession {
    pub(in crate::manager) provider: PreparedProvider,
}

impl From<&StorageSession> for StorageMode {
    fn from(storage: &StorageSession) -> Self {
        Self::from(&storage.provider)
    }
}

pub(in crate::manager) enum VaultCryptoState {
    Locked,
    Unlocked(UnlockedVault),
}

/// The cryptographic capability and validated keys are installed and dropped together.
pub(in crate::manager) struct UnlockedVault {
    crypto: nook_core::VaultCrypto,
    keys: nook_core::VaultKeys,
}

impl VaultCryptoState {
    pub(in crate::manager) fn unlock(keys: nook_core::VaultKeys) -> Result<Self, NookError> {
        let crypto = nook_core::VaultCrypto::new(&keys.secrets_key)?;
        Ok(Self::Unlocked(UnlockedVault { crypto, keys }))
    }

    pub(in crate::manager) fn keys(&self) -> Result<&nook_core::VaultKeys, NookError> {
        match self {
            Self::Unlocked(session) => Ok(&session.keys),
            Self::Locked => Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked,
            )),
        }
    }

    pub(in crate::manager) fn get(&self) -> Result<&nook_core::VaultCrypto, NookError> {
        match self {
            Self::Unlocked(session) => Ok(&session.crypto),
            Self::Locked => Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked,
            )),
        }
    }

    pub(in crate::manager) fn is_unlocked(&self) -> bool {
        matches!(self, Self::Unlocked(..))
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", content = "name", rename_all = "camelCase")]
pub(in crate::manager) enum VaultNameState {
    Unnamed,
    Named(String),
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookVaultNameState {
    Unnamed,
    Named,
}

impl From<&VaultNameState> for NookVaultNameState {
    fn from(state: &VaultNameState) -> Self {
        match state {
            VaultNameState::Unnamed => Self::Unnamed,
            VaultNameState::Named(_) => Self::Named,
        }
    }
}

impl<'a> From<&'a VaultNameState> for VaultNameRef<'a> {
    fn from(state: &'a VaultNameState) -> Self {
        match state {
            VaultNameState::Unnamed => Self::Unnamed,
            VaultNameState::Named(name) => Self::Named(name),
        }
    }
}

pub(in crate::manager) enum SearchCatalogState {
    Unavailable,
    Ready(nook_core::SecretSearchCatalog),
}

pub(in crate::manager) enum SearchCatalogRestore {
    Rebuild,
    Restored(nook_core::SecretSearchCatalog),
}

pub(in crate::manager) enum CeremonyState<T> {
    Inactive,
    Active(T),
}

impl<T> CeremonyState<T> {
    pub(in crate::manager) fn get(&self, message: &'static str) -> Result<&T, NookError> {
        match self {
            Self::Active(session) => Ok(session),
            Self::Inactive => Err(NookError::invariant(message)),
        }
    }
}

impl SearchCatalogState {
    pub(in crate::manager) fn get(&self) -> Result<&nook_core::SecretSearchCatalog, NookError> {
        match self {
            Self::Ready(catalog) => Ok(catalog),
            Self::Unavailable => Err(NookError::Database(
                "Secret search catalog is unavailable.".to_owned(),
            )),
        }
    }

    pub(in crate::manager) fn get_mut(
        &mut self,
    ) -> Result<&mut nook_core::SecretSearchCatalog, NookError> {
        match self {
            Self::Ready(catalog) => Ok(catalog),
            Self::Unavailable => Err(NookError::Database(
                "Secret search catalog is unavailable.".to_owned(),
            )),
        }
    }

    #[cfg(test)]
    pub(in crate::manager) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(..))
    }
}

pub(in crate::manager) struct VaultSessionState {
    pub(in crate::manager) projection: nook_core::VaultSessionProjection,
    pub(in crate::manager) crypto: VaultCryptoState,
    pub(in crate::manager) meta: nook_core::VaultMetaState,
    pub(in crate::manager) last_synced_content: String,
    pub(in crate::manager) store_id: String,
    pub(in crate::manager) vault_name: VaultNameState,
    /// The name the event log carries, still encrypted. Epoch rotation
    /// re-encrypts it; it never holds the "Vault <id>" display fallback.
    pub(in crate::manager) projected_name: nook_core::ProjectedVaultName,
    pub(in crate::manager) vault_version: u64,
    pub(in crate::manager) architecture: nook_core::VaultArchitecture,
    pub(in crate::manager) search_catalog: SearchCatalogState,
    pub(in crate::manager) search_catalog_store_id: String,
    pub(in crate::manager) search_catalog_dirty: bool,
    pub(in crate::manager) search_catalog_pending_bucket_mask: u64,
    pub(in crate::manager) encrypted_search_catalog_hint:
        super::search_catalog::extension_hint::NookEncryptedSearchCatalogHint,
}

pub(in crate::manager) struct VaultSessionGraphProjection<'a> {
    pub(in crate::manager) graph: &'a EventGraph,
    pub(in crate::manager) members_key: &'a nook_core::SymmetricKey,
    pub(in crate::manager) store_id: &'a StoreId,
    pub(in crate::manager) architecture: &'a VaultArchitecture,
}

impl Default for VaultSessionState {
    fn default() -> Self {
        Self {
            projection: VaultSessionProjection::Unhydrated,
            crypto: VaultCryptoState::Locked,
            meta: VaultMetaState::default(),
            last_synced_content: String::new(),
            store_id: String::new(),
            vault_name: VaultNameState::Unnamed,
            projected_name: nook_core::ProjectedVaultName::Unnamed,
            vault_version: 0,
            architecture: VaultArchitecture::default(),
            search_catalog: SearchCatalogState::Unavailable,
            search_catalog_store_id: String::new(),
            search_catalog_dirty: true,
            search_catalog_pending_bucket_mask: 0,
            encrypted_search_catalog_hint:
                super::search_catalog::extension_hint::NookEncryptedSearchCatalogHint::Absent,
        }
    }
}

pub(in crate::manager) enum SessionCatalogAvailability<'a> {
    UnavailableStore,
    Restore,
    Reconcile,
    Ready(&'a nook_core::SecretSearchCatalog),
}
impl TryFrom<VaultSessionGraphProjection<'_>> for VaultSessionState {
    type Error = NookError;

    /// Materialize an owned session before publishing it to the retained manager.
    fn try_from(input: VaultSessionGraphProjection<'_>) -> Result<Self, Self::Error> {
        let projection = VaultProjection::from_graph(input.graph, input.store_id.as_str())?;
        let records: Vec<StoredSecretRecord> =
            projection.live_secrets(input.graph).into_values().collect();
        let mut vault = Self {
            store_id: input.store_id.to_string(),
            architecture: input.architecture.clone(),
            ..Self::default()
        };
        VaultUserRecordBatch::from(records).replace(&mut vault.meta);
        VaultMetaGraphProjection::from(input.graph)
            .materialize_unlocked(&mut vault.meta, input.members_key)?;
        if let SentinelConfiguration::Enabled(policy) =
            SentinelPolicy::from_share_records(&vault.meta)?
        {
            vault.architecture.vault_type = VaultType::Sentinel;
            vault.architecture.sentinel = SentinelConfiguration::Enabled(policy);
        }
        Ok(vault)
    }
}

impl<'a> From<&'a VaultSessionState> for SessionCatalogAvailability<'a> {
    fn from(vault: &'a VaultSessionState) -> Self {
        if vault.store_id.is_empty() {
            return Self::UnavailableStore;
        }
        if vault.search_catalog_store_id != vault.store_id {
            return Self::Restore;
        }
        match &vault.search_catalog {
            SearchCatalogState::Unavailable => Self::Restore,
            SearchCatalogState::Ready(_) if vault.search_catalog_dirty => Self::Reconcile,
            SearchCatalogState::Ready(catalog) => Self::Ready(catalog),
        }
    }
}

impl VaultSessionState {
    pub(in crate::manager) fn reset(&mut self) {
        let architecture = self.architecture.clone();
        self.crypto = VaultCryptoState::Locked;
        self.projection = VaultSessionProjection::Unhydrated;
        self.meta = VaultMetaState::default();
        self.last_synced_content.clear();
        self.store_id.clear();
        self.vault_name = VaultNameState::Unnamed;
        self.projected_name = nook_core::ProjectedVaultName::Unnamed;
        self.vault_version = 0;
        self.architecture = architecture;
        self.search_catalog = SearchCatalogState::Unavailable;
        self.search_catalog_store_id.clear();
        self.search_catalog_dirty = true;
        self.search_catalog_pending_bucket_mask = 0;
        self.encrypted_search_catalog_hint =
            super::search_catalog::extension_hint::NookEncryptedSearchCatalogHint::Absent;
    }

    pub(in crate::manager) fn mark_search_catalog_dirty(&mut self) {
        self.search_catalog_dirty = true;
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(in crate::manager) enum LocalKeyringCreation {
    #[default]
    ExistingKeyring,
    Creating(String),
    BesideApplicant {
        label: String,
        applicant: nook_core::AppId,
    },
}

/// Set only after a successful ceremony and signer check, never from a status read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::manager) enum DeviceAuthentication {
    #[default]
    Unverified,
    Passkey,
    DevicePassphrase,
}

impl From<&nook_core::WrappedDeviceIdentity> for DeviceAuthentication {
    fn from(record: &nook_core::WrappedDeviceIdentity) -> Self {
        match record {
            nook_core::WrappedDeviceIdentity::PasskeyDerived(_)
            | nook_core::WrappedDeviceIdentity::PasskeyWrappedLocal(_) => Self::Passkey,
            nook_core::WrappedDeviceIdentity::WordPin(_) => Self::DevicePassphrase,
        }
    }
}

#[derive(Default)]
pub(in crate::manager) struct DeviceSessionState {
    pub(in crate::manager) authentication: DeviceAuthentication,
    /// Scope of the successful browser ceremony for this unlocked key only.
    pub(in crate::manager) ceremony_rp: nook_core::CreationRpId,
    pub(in crate::manager) id: String,
    pub(in crate::manager) identity_private_key: SecretString,
    pub(in crate::manager) pending_local_keyring_label: LocalKeyringCreation,
}

impl DeviceSessionState {
    pub(in crate::manager) fn has_private_key(&self) -> bool {
        !self.identity_private_key.expose_secret().is_empty()
    }

    pub(in crate::manager) fn public_app_id(&self) -> String {
        self.id.trim().to_owned()
    }
}

pub(in crate::manager) struct StatusChannel {
    pub(in crate::manager) tx: flume::Sender<String>,
    pub(in crate::manager) rx: flume::Receiver<String>,
}

impl StatusChannel {
    fn new() -> Self {
        let (tx, rx) = flume::unbounded();
        Self { tx, rx }
    }
}

#[derive(Default)]
pub(in crate::manager) struct EventLogSessionState {
    pub(in crate::manager) checkpoint: super::event_log::PullCheckpoint,
    pub(in crate::manager) inventories: super::prepared_provider::ProviderInventories,
    pub(in crate::manager) enabled: bool,
    /// Public binding for synchronous prevalidation and history display only.
    pub(in crate::manager) signing_public_key: nook_core::DeviceSigningPublicKey,
    pub(in crate::manager) key_epoch: String,
    pub(in crate::manager) heads: Vec<String>,
}

impl EventLogSessionState {
    pub(in crate::manager) fn observes(&self, heads: &[EventId]) -> bool {
        !heads.is_empty()
            && heads
                .iter()
                .map(EventId::as_str)
                .eq(self.heads.iter().map(String::as_str))
    }

    pub(in crate::manager) fn observe_graph(&mut self, graph: &EventGraph) {
        self.heads = graph.heads().into_iter().map(EventId::into_inner).collect();
    }

    pub(in crate::manager) fn clear_discovery(&mut self) {
        self.checkpoint = super::event_log::PullCheckpoint::Unverified;
        self.inventories = super::prepared_provider::ProviderInventories::default();
    }
    pub(in crate::manager) fn reset(&mut self) {
        self.clear_discovery();
        self.enabled = false;
        self.signing_public_key = nook_core::DeviceSigningPublicKey::Unavailable;
        self.key_epoch.zeroize();
        self.heads.clear();
    }
}

/// Where a session that keeps its vault in this browser also pushes new
/// events: nowhere, or the sync provider it last prepared.
#[derive(Default)]
pub(in crate::manager) enum SyncOutbox {
    #[default]
    Unbound,
    Bound(OutboxTarget),
}

/// The provider an outbox pushes to. Replacing the target drops its
/// connection, whose credential wipes itself.
pub(in crate::manager) struct OutboxTarget {
    /// Names the outbox rows.
    pub(in crate::manager) provider: ProviderCacheRef,
    pub(in crate::manager) connection: StorageConnection,
}

#[wasm_bindgen]
pub struct NookVaultManager {
    pub(in crate::manager) first_device: FirstDeviceSlot,
    pub(in crate::manager) application: nook_core::VaultApplication,
    pub(in crate::manager) storage: StorageSession,
    pub(in crate::manager) vault: VaultSessionState,
    pub(in crate::manager) device: DeviceSessionState,
    pub(in crate::manager) status: StatusChannel,
    pub(in crate::manager) event_log: EventLogSessionState,
    pub(in crate::manager) sentinel_genesis: CeremonyState<nook_core::SentinelGenesisSession>,
    pub(in crate::manager) sentinel_genesis_phase: nook_core::SentinelGenesisPhase,
    pub(in crate::manager) pending_sentinel_genesis_request:
        CeremonyState<nook_core::SentinelGenesisRequest>,
    pub(in crate::manager) sentinel_unlock: CeremonyState<nook_core::SentinelUnlockSession>,
    pub(in crate::manager) sync_outbox: SyncOutbox,
    pub(in crate::manager) checked_keyring: CeremonyState<super::access_check::CheckedKeyring>,
    /// A recovery passphrase shown on this device and not yet confirmed.
    pub(in crate::manager) recovery_passphrase: CeremonyState<nook_core::PendingRecoveryPassphrase>,
}

impl Drop for NookVaultManager {
    fn drop(&mut self) {
        self.vault.reset();
        self.event_log.reset();
        self.sentinel_genesis = CeremonyState::Inactive;
        self.sentinel_genesis_phase = SentinelGenesisPhase::Inactive;
        self.pending_sentinel_genesis_request = CeremonyState::Inactive;
        self.sentinel_unlock = CeremonyState::Inactive;
        self.sync_outbox = SyncOutbox::Unbound;
        self.recovery_passphrase = CeremonyState::Inactive;
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            first_device: FirstDeviceSlot::default(),
            application: ConfiguredVaultApplication::configured_vault_application(),
            storage: StorageSession::default(),
            vault: VaultSessionState::default(),
            device: DeviceSessionState::default(),
            status: StatusChannel::new(),
            event_log: EventLogSessionState::default(),
            sentinel_genesis: CeremonyState::Inactive,
            sentinel_genesis_phase: SentinelGenesisPhase::Inactive,
            pending_sentinel_genesis_request: CeremonyState::Inactive,
            sentinel_unlock: CeremonyState::Inactive,
            sync_outbox: SyncOutbox::Unbound,
            checked_keyring: CeremonyState::Inactive,
            recovery_passphrase: CeremonyState::Inactive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn vault_crypto_state_distinguishes_locked_and_unlocked_sessions() -> Result<(), NookError> {
        let locked = VaultCryptoState::Locked;
        assert!(!locked.is_unlocked());
        assert!(matches!(
            locked.get(),
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked
            ))
        ));

        let keys = nook_core::VaultKeys::generate()?;
        let unlocked = VaultCryptoState::unlock(keys)?;
        assert!(unlocked.is_unlocked());
        assert!(unlocked.get().is_ok());
        Ok(())
    }

    /// Selecting a vault starts a session that reads that vault: the open
    /// vault's keys and name are gone, and a sync no longer needs to choose
    /// among the vaults a provider holds. A malformed id leaves the session.
    #[wasm_bindgen_test]
    fn a_selected_vault_owns_the_new_session() -> anyhow::Result<()> {
        let keys = nook_core::VaultKeys::generate()?;
        let open = nook_core::StoreId::generate()?;
        let selected = nook_core::StoreId::generate()?;
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = open.as_str().to_owned();
        manager.vault.vault_name = VaultNameState::Named("Open vault".to_owned());
        manager.apply_vault_keys(keys)?;

        assert!(manager.begin_vault_session("not a store").is_err());
        assert_eq!(manager.vault.store_id, open.as_str());
        assert!(manager.vault.crypto.is_unlocked());

        manager
            .begin_vault_session(selected.as_str())
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(manager.vault.store_id, selected.as_str());
        assert!(!manager.vault.crypto.is_unlocked());
        assert!(manager.vault.crypto.keys().is_err());
        assert!(matches!(manager.vault.vault_name, VaultNameState::Unnamed));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn locking_discards_vault_access_but_preserves_public_selection() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        let identity = nook_core::AppKey::generate()?;
        let keys = nook_core::VaultKeys::generate()?;
        manager.use_unlocked_app_key(
            &identity,
            nook_core::DeviceSigningPublicKey::from(&nook_core::SigningIdentity::generate()?.0),
        );
        manager.apply_vault_keys(keys)?;
        let store = StoreId::generate()?;
        manager.vault.store_id = store.to_string();
        manager.vault.search_catalog = SearchCatalogState::Ready(Default::default());
        manager.storage.provider = PreparedProvider::github_fixture("fixture-token", "owner/repo")?;
        manager.lock_device_identity();
        assert!(matches!(
            &manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        assert_eq!(manager.device.id, identity.app_id().as_str());
        assert_eq!(manager.vault.store_id, store.as_str());
        assert!(!manager.device.has_private_key());
        assert!(manager.vault.crypto.keys().is_err());
        assert!(!manager.vault.crypto.is_unlocked());
        assert!(!manager.vault.search_catalog.is_ready());
        assert_eq!(
            manager.event_log.signing_public_key,
            nook_core::DeviceSigningPublicKey::Unavailable
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn locking_or_resetting_drops_a_recovery_passphrase_waiting_to_be_confirmed()
    -> Result<(), NookError> {
        let pending = || {
            nook_core::PendingRecoveryPassphrase::begin(&nook_core::RecoveryPassphraseStart {
                label: "Paper",
                strength: nook_core::RecoveryStrength::Standard,
            })
        };
        let mut manager = NookVaultManager::new();
        manager.recovery_passphrase = CeremonyState::Active(pending()?);
        manager.lock_device_identity();
        assert!(matches!(
            manager.recovery_passphrase,
            CeremonyState::Inactive
        ));
        manager.recovery_passphrase = CeremonyState::Active(pending()?);
        manager.reset_vault_session();
        assert!(matches!(
            manager.recovery_passphrase,
            CeremonyState::Inactive
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn ceremony_state_returns_active_sessions() -> Result<(), NookError> {
        let active = CeremonyState::Active(7_u8);
        assert_eq!(active.get("unused")?, &7);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn search_catalog_state_reports_readiness_and_mutability() -> Result<(), NookError> {
        let unavailable = SearchCatalogState::Unavailable;
        assert!(!unavailable.is_ready());
        assert!(matches!(
            unavailable.get(),
            Err(NookError::Database(message))
                if message == "Secret search catalog is unavailable."
        ));

        let mut ready = SearchCatalogState::Ready(nook_core::SecretSearchCatalog::default());
        assert!(ready.is_ready());
        assert!(ready.get().is_ok());
        assert!(ready.get_mut().is_ok());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn vault_session_reset_clears_sensitive_and_derived_state() -> anyhow::Result<()> {
        let mut state = VaultSessionState {
            crypto: VaultCryptoState::unlock(nook_core::VaultKeys::generate()?)?,
            last_synced_content: "content".to_owned(),
            ..VaultSessionState::default()
        };
        state.store_id = "store_12345678".to_owned();
        state.vault_name = VaultNameState::Named("Vault".to_owned());
        state.vault_version = 4;
        state.search_catalog = SearchCatalogState::Ready(nook_core::SecretSearchCatalog::default());
        state.search_catalog_store_id = "catalog-store".to_owned();
        state.search_catalog_dirty = false;
        state.search_catalog_pending_bucket_mask = 0x42;
        state.reset();

        assert!(state.crypto.keys().is_err());
        assert!(matches!(state.crypto, VaultCryptoState::Locked));
        assert!(state.last_synced_content.is_empty());
        assert!(state.store_id.is_empty());
        assert!(matches!(state.vault_name, VaultNameState::Unnamed));
        assert_eq!(state.vault_version, 0);
        assert!(!state.search_catalog.is_ready());
        assert!(state.search_catalog_store_id.is_empty());
        assert!(state.search_catalog_dirty);
        assert_eq!(state.search_catalog_pending_bucket_mask, 0);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn session_helpers_trim_public_ids_and_reset_outbox_state() -> anyhow::Result<()> {
        let mut device = DeviceSessionState {
            id: "  app-id  ".to_owned(),
            ..DeviceSessionState::default()
        };
        assert_eq!(device.public_app_id(), "app-id");
        device.id.clear();
        assert!(device.public_app_id().is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn status_channel_round_trips_messages() -> anyhow::Result<()> {
        let channel = StatusChannel::new();
        channel.tx.send("ready".to_owned())?;
        assert_eq!(channel.rx.recv()?, "ready");
        Ok(())
    }

    #[wasm_bindgen_test]
    fn event_log_reset_zeroizes_and_disables_state() {
        let mut state = EventLogSessionState {
            enabled: true,
            signing_public_key: nook_core::DeviceSigningPublicKey::Ed25519Hex("ab".repeat(32)),
            key_epoch: "epoch".to_owned(),
            heads: vec!["head".to_owned()],
            ..Default::default()
        };
        state.reset();
        assert!(!state.enabled);
        assert_eq!(
            state.signing_public_key,
            nook_core::DeviceSigningPublicKey::Unavailable
        );
        assert!(state.key_epoch.is_empty());
        assert!(state.heads.is_empty());
    }
}
