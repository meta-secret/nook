//! Local keyring creation, selection, and session adoption.

pub(super) mod independent;
use super::session::LocalKeyringCreation;

use crate::storage::indexed_db::SentinelFinalizationJournal;
use crate::storage::keyring;
use crate::storage::keyring::LocalKeyringSigner;
use crate::storage::keyring::PreviousLocalSelection;
use crate::storage::keyring::SimpleGenesisProgress;
use crate::storage::keyring::StoredKeyringProtection;
use crate::{NookDatabase, NookError};
use keyring::{LocalKeyringRecovery, PendingSimpleGenesis};
use nook_core::{AppId, KeyringId, PublicKeyringLabel};
use wasm_bindgen::prelude::wasm_bindgen;

use super::{NookVaultManager, StorageSession};

const DEFAULT_KEYRING_LABEL: &str = "Personal";

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::IdbPutStringRequest;
use crate::storage::keyring::{
    KeyringDbSaveProtectedMember, MemberSigner, NewKeyringScope, ProtectedKeyringTarget,
};

pub(super) struct LocalKeyringTarget<'a> {
    pub(super) label: &'a str,
    pub(super) target: ProtectedKeyringTarget<'a>,
}

impl<'a> From<&'a LocalKeyringCreation> for LocalKeyringTarget<'a> {
    fn from(pending: &'a LocalKeyringCreation) -> Self {
        match pending {
            LocalKeyringCreation::Creating(label) => Self {
                label,
                target: ProtectedKeyringTarget::New(NewKeyringScope::Additional),
            },
            LocalKeyringCreation::BesideApplicant { label, applicant } => Self {
                label,
                target: ProtectedKeyringTarget::New(NewKeyringScope::BesideApplicant(applicant)),
            },
            LocalKeyringCreation::ExistingKeyring => Self {
                label: DEFAULT_KEYRING_LABEL,
                target: ProtectedKeyringTarget::Existing,
            },
        }
    }
}

impl NookVaultManager {
    fn finish_local_keyring_activation(&mut self, app_id: &nook_core::AppId) {
        self.reset_local_keyring_session();
        self.lock_device_identity();
        self.device.id = app_id.to_string();
        self.device.pending_local_keyring_label = LocalKeyringCreation::ExistingKeyring;
    }

    fn reset_local_keyring_session(&mut self) {
        self.reset_vault_session();
        self.storage = StorageSession::default();
    }

    pub(in crate::manager) fn is_creating_local_keyring(&self) -> bool {
        matches!(
            &self.device.pending_local_keyring_label,
            LocalKeyringCreation::Creating(_) | LocalKeyringCreation::BesideApplicant { .. }
        )
    }

    pub(in crate::manager) async fn persist_and_adopt_local_keyring(
        &mut self,
        app_key: nook_core::AppKey,
        record: &nook_core::WrappedDeviceIdentity,
        signer: MemberSigner<'_>,
    ) -> Result<String, NookError> {
        let pending_label = self.device.pending_local_keyring_label.clone();
        let LocalKeyringTarget { label, target } = LocalKeyringTarget::from(&pending_label);
        self.save_and_adopt_member(KeyringDbSaveProtectedMember {
            app_key: &app_key,
            record,
            label,
            signer,
            target,
        })
        .await
    }

    /// Use the production passkey-backed keyring commit for browser tests.
    #[cfg(test)]
    pub(crate) async fn protect_passkey_fixture(&mut self) -> Result<(), crate::NookRejection> {
        let app_key = nook_core::AppKey::generate();
        let record = NookDatabase::passkey_fixture(&app_key)?;
        self.persist_and_adopt_local_keyring(app_key, &record, MemberSigner::Installation)
            .await?;
        Ok(())
    }

    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    pub(in crate::manager) async fn unlock_passkey_fixture(
        &mut self,
    ) -> Result<(), crate::NookRejection> {
        self.unlock_device_identity(vec![41; 32]).await
    }

    pub(in crate::manager) async fn save_invited_device(
        &mut self,
        input: &nook_core::PasskeyRecoveryInput<'_>,
    ) -> Result<(), NookError> {
        let material = input.protect_invited_device()?;
        self.save_first_device_material(&material).await
    }

    pub(in crate::manager) async fn save_first_device_material(
        &mut self,
        material: &nook_core::PasskeyDeviceIdentityMaterial,
    ) -> Result<(), NookError> {
        let app_key = nook_core::AppKey::try_from(material.identity_secret())?;
        self.save_and_adopt_member(KeyringDbSaveProtectedMember {
            app_key: &app_key,
            record: material.record(),
            label: DEFAULT_KEYRING_LABEL,
            signer: MemberSigner::Installation,
            target: ProtectedKeyringTarget::New(NewKeyringScope::FirstDevice),
        })
        .await?;
        Ok(())
    }

    pub(in crate::manager) async fn save_and_adopt_member(
        &mut self,
        request: KeyringDbSaveProtectedMember<'_>,
    ) -> Result<String, NookError> {
        let app_key = request.app_key;
        let record = request.record;
        let saved = NookDatabase::save_protected_member(request).await?;
        if !saved.keyring.has_app_id(app_key.app_id()) {
            return Err(NookError::Database(
                "Persisted local keyring does not own its app key".to_owned(),
            ));
        }

        self.reset_local_keyring_session();
        self.use_unlocked_app_key(app_key, saved.signing_public_key);
        self.device.authentication = record.into();
        self.device.pending_local_keyring_label = LocalKeyringCreation::ExistingKeyring;
        Ok(self.device.id.clone())
    }

    pub(in crate::manager) async fn adopt_unlocked_local_keyring(
        &mut self,
        app_key: nook_core::AppKey,
        record: &nook_core::WrappedDeviceIdentity,
    ) -> Result<(), NookError> {
        // Unlock never recreates a retired entry or writes a replacement key.
        let signing_public_key = LocalKeyringSigner { app_key: &app_key }
            .load_after_unlock(record)
            .await?;
        self.reset_local_keyring_session();
        self.use_unlocked_app_key(&app_key, signing_public_key);
        self.device.authentication = record.into();
        Ok(())
    }

    /// Install the key and its verified signer after resetting the previous
    /// vault session. Provider recovery keeps its staged provider.
    pub(in crate::manager) fn use_unlocked_app_key(
        &mut self,
        app_key: &nook_core::AppKey,
        signing_public_key: nook_core::DeviceSigningPublicKey,
    ) {
        self.device.id = app_key.app_id().to_string();
        self.device.authentication = super::session::DeviceAuthentication::Unverified;
        self.device.ceremony_rp = nook_core::CreationRpId::Unrecorded;
        self.device.identity_private_key = app_key.secret_string().into_inner().into();
        self.event_log.signing_public_key = signing_public_key;
    }
}

impl NookVaultManager {
    pub(in crate::manager) fn local_keyring_label(label: &str) -> Result<String, NookError> {
        let label = label.trim();
        if label.is_empty() {
            return Err(NookError::EmptyLocalKeyringLabel);
        }
        Ok(label.to_owned())
    }
}

impl NookVaultManager {
    /// Stage an internal join or connection label without publishing it.
    pub(in crate::manager) async fn stage_local_keyring_creation(
        &mut self,
        label: &str,
    ) -> Result<(), NookError> {
        let label = Self::local_keyring_label(label)?;
        Self::ensure_no_pending_vault_creation().await?;
        self.device.pending_local_keyring_label = LocalKeyringCreation::Creating(label);
        Ok(())
    }

    async fn ensure_no_pending_vault_creation() -> Result<(), NookError> {
        let simple_pending = matches!(
            PendingSimpleGenesis::load().await?,
            SimpleGenesisProgress::Pending(_)
        );
        let sentinel_pending = matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::Pending(_)
        );
        let recovery_cleanup_pending = LocalKeyringRecovery::has_pending().await?;
        if simple_pending || sentinel_pending || recovery_cleanup_pending {
            return Err(NookError::Database(
                "Pending vault creation or recovery cleanup must finish before changing keyrings"
                    .to_owned(),
            ));
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Stage a distinct local keyring. No directory or keyring state is
    /// written until its browser-protection ceremony succeeds.
    #[wasm_bindgen]
    pub async fn begin_local_keyring_creation(
        &mut self,
        label: &str,
    ) -> Result<(), crate::NookRejection> {
        let label = PublicKeyringLabel::parse(label).map_err(NookError::from)?;
        self.stage_local_keyring_creation(label.as_str()).await?;
        Ok(())
    }

    #[wasm_bindgen]
    pub fn cancel_local_keyring_creation(&mut self) {
        self.device.pending_local_keyring_label = LocalKeyringCreation::ExistingKeyring;
    }

    #[wasm_bindgen(getter)]
    pub fn local_keyring_creation_pending(&self) -> bool {
        matches!(
            &self.device.pending_local_keyring_label,
            LocalKeyringCreation::Creating(_) | LocalKeyringCreation::BesideApplicant { .. }
        )
    }

    /// Select a protected keyring on this browser and lock the prior one.
    /// The selected keyring must authenticate before it can open vaults.
    #[wasm_bindgen]
    pub async fn activate_local_keyring(
        &mut self,
        keyring_id: String,
    ) -> Result<(), crate::NookRejection> {
        let keyring_id = KeyringId::parse(&keyring_id)?;
        NookVaultManager::ensure_no_pending_vault_creation().await?;
        let selection = NookDatabase::select_local_keyring(keyring_id).await?;
        self.finish_local_keyring_activation(&selection.selected_app_id);
        Ok(())
    }

    /// Select the protected local keyring that owns an app key. Extension
    /// grants identify their installation by app ID rather tha keyring ID.
    #[wasm_bindgen]
    pub async fn activate_local_keyring_for_app_id(
        &mut self,
        app_id: String,
    ) -> Result<String, crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        NookVaultManager::ensure_no_pending_vault_creation().await?;
        let changes_live_keyring = self.device.public_app_id() != app_id.as_str();
        let entry = match NookDatabase::load_entry_for_app_id(&app_id).await? {
            StoredKeyringProtection::Protected(value) => Ok(value),
            StoredKeyringProtection::Unprotected => Err(NookError::invariant(
                "App key has no protected local keyring.",
            )),
        }?;
        let selection = NookDatabase::select_local_keyring(entry.keyring_id().clone()).await?;
        if changes_live_keyring {
            self.finish_local_keyring_activation(&selection.selected_app_id);
        }
        Ok(match selection.previous {
            PreviousLocalSelection::Unselected => String::new(),
            PreviousLocalSelection::Selected(app_id) => app_id.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::{OutboxTarget, PreparedProvider, SyncOutbox};
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn cancelled_creation_leaves_no_pending_keyring() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        manager.device.pending_local_keyring_label =
            LocalKeyringCreation::Creating(NookVaultManager::local_keyring_label("Work")?);
        assert!(manager.local_keyring_creation_pending());

        manager.cancel_local_keyring_creation();

        assert!(!manager.local_keyring_creation_pending());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn explicit_public_names_are_validated_before_staging() {
        let mut manager = NookVaultManager::new();
        let invalid = "x".repeat(81);
        let refused = manager.begin_local_keyring_creation(&invalid).await;
        assert!(refused.is_err());
        assert!(!manager.local_keyring_creation_pending());
    }

    #[wasm_bindgen_test]
    fn empty_keyring_labels_are_rejected() {
        assert!(matches!(
            NookVaultManager::local_keyring_label("   "),
            Err(NookError::EmptyLocalKeyringLabel)
        ));
    }

    #[wasm_bindgen_test]
    fn keyring_transition_clears_provider_session_state() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.storage.provider =
            PreparedProvider::github_fixture("prior-keyring-token", "owner/repository")?;
        manager.sync_outbox = SyncOutbox::Bound(OutboxTarget {
            provider: (&manager.storage.provider).into(),
            connection: WasmFixture::github_connection("prior-outbox-token", "owner/repository")?,
        });

        manager.reset_local_keyring_session();

        assert!(matches!(
            manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        assert!(matches!(manager.sync_outbox, SyncOutbox::Unbound));
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::storage::provider_vault_listing::BrowserHeldVaults;
    use crate::test_fixtures::FixtureFailure;
    use anyhow::Context as _;

    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn pending_recovery_cleanup_blocks_creation_before_browser_protection()
    -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: keyring::PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            value: "pending",
        })
        .await?;
        let mut manager = NookVaultManager::new();

        let result = manager.begin_local_keyring_creation("Work").await;

        assert!(result.is_err());
        assert!(!manager.local_keyring_creation_pending());
        NookDatabase::idb_delete_key(keyring::PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY).await
    }

    #[wasm_bindgen_test]
    async fn app_activation_retains_target_after_another_tab_changes_selection()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(FixtureFailure::from)
            .context("clear browser data")?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect personal keyring")?;
        let personal_app_id = manager.device.public_app_id();
        manager
            .begin_local_keyring_creation("Work")
            .await
            .map_err(FixtureFailure::from)
            .context("begin work keyring")?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect work keyring")?;
        assert_ne!(manager.device.public_app_id(), personal_app_id);

        manager.device.id.clone_from(&personal_app_id);
        manager.device.identity_private_key = Default::default();
        let previous_app_id = manager
            .activate_local_keyring_for_app_id(personal_app_id.clone())
            .await
            .map_err(FixtureFailure::from)
            .context("activate personal keyring")?;

        assert_ne!(previous_app_id, personal_app_id);
        let selected = match NookDatabase::load_selected_entry().await? {
            StoredKeyringProtection::Protected(value) => Ok(value),
            StoredKeyringProtection::Unprotected => {
                Err(anyhow::anyhow!("selected keyring is missing"))
            }
        }?;
        assert_eq!(selected.app_id().as_str(), personal_app_id);
        assert_eq!(manager.device.public_app_id(), personal_app_id);

        let work_keyring_id = NookDatabase::load_local_key_store()
            .await?
            .entries()
            .iter()
            .find(|entry| entry.app_id().as_str() != personal_app_id)
            .map(|entry| entry.keyring_id().clone())
            .ok_or_else(|| anyhow::anyhow!("work keyring is missing"))?;
        NookDatabase::select_local_keyring(work_keyring_id).await?;

        let listing = BrowserHeldVaults::load(&manager.device.public_app_id()).await?;
        let nook_core::ListingKeyring::InUse(listed_key) = listing.keyring else {
            anyhow::bail!("provider listing lost the session's protected app key");
        };
        assert_eq!(listed_key.app_id.as_str(), personal_app_id);
        assert_eq!(manager.device.public_app_id(), personal_app_id);
        assert!(!manager.device.has_private_key());
        manager
            .delete_local_browser_data()
            .await
            .map_err(FixtureFailure::from)
            .context("clear browser data")?;
        Ok(())
    }
}
