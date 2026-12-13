//! Local identity creation, selection, and session adoption.

pub(super) mod independent;
use super::session::LocalIdentityCreation;

use crate::storage::identity_record;
use crate::storage::identity_record::LocalIdentitySigner;
use crate::storage::identity_record::PreviousLocalSelection;
use crate::storage::identity_record::SimpleGenesisProgress;
use crate::storage::identity_record::StoredIdentityProtection;
use crate::storage::indexed_db::SentinelFinalizationJournal;
use crate::{NookDatabase, NookError};
use identity_record::{LocalIdentityRecovery, PendingSimpleGenesis};
use nook_core::{AppId, IdentityId, PublicKeyringLabel};
use wasm_bindgen::prelude::wasm_bindgen;
#[cfg(test)]
use zeroize::Zeroizing;

use super::{NookVaultManager, StorageSession};

const DEFAULT_IDENTITY_LABEL: &str = "Personal";

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::IdbPutStringRequest;
use crate::storage::identity_record::{
    IdentityDbSaveProtectedMember, MemberSigner, NewIdentityScope, ProtectedIdentityTarget,
};
impl NookVaultManager {
    fn finish_local_identity_activation(&mut self, app_id: &nook_core::AppId) {
        self.reset_local_identity_session();
        self.lock_device_identity();
        self.device.id = app_id.to_string();
        self.device.pending_local_identity_label = LocalIdentityCreation::ExistingIdentity;
    }

    fn reset_local_identity_session(&mut self) {
        self.reset_vault_session();
        self.storage = StorageSession::default();
    }

    pub(in crate::manager) fn is_creating_local_identity(&self) -> bool {
        matches!(
            &self.device.pending_local_identity_label,
            LocalIdentityCreation::Creating(_) | LocalIdentityCreation::BesideApplicant { .. }
        )
    }

    pub(in crate::manager) async fn persist_and_adopt_local_identity(
        &mut self,
        app_key: nook_core::AppKey,
        record: &nook_core::WrappedDeviceIdentity,
        signer: MemberSigner<'_>,
    ) -> Result<String, NookError> {
        let pending_label = self.device.pending_local_identity_label.clone();
        let (label, target) = Self::identity_target(&pending_label);
        self.save_and_adopt_member(IdentityDbSaveProtectedMember {
            app_key: &app_key,
            record,
            label,
            signer,
            target,
        })
        .await
    }

    fn identity_target(pending: &LocalIdentityCreation) -> (&str, ProtectedIdentityTarget<'_>) {
        match pending {
            LocalIdentityCreation::Creating(label) => (
                label.as_str(),
                ProtectedIdentityTarget::New(NewIdentityScope::Additional),
            ),
            LocalIdentityCreation::BesideApplicant { label, applicant } => (
                label.as_str(),
                ProtectedIdentityTarget::New(NewIdentityScope::BesideApplicant(applicant)),
            ),
            LocalIdentityCreation::ExistingIdentity => {
                (DEFAULT_IDENTITY_LABEL, ProtectedIdentityTarget::Existing)
            }
        }
    }

    /// Historical wrapped records are admitted only by fixture storage.
    #[cfg(test)]
    pub(crate) async fn legacy_pin_fixture(
        &mut self,
        pin: String,
    ) -> Result<(), crate::NookRejection> {
        let pin = Zeroizing::new(pin);
        let app_key = nook_core::AppKey::generate()?;
        let record =
            nook_core::DeviceIdentityProtection::new(&app_key.secret_string()).with_pin(&pin)?;
        let (label, target) = Self::identity_target(&self.device.pending_local_identity_label);
        let saved = NookDatabase::save_legacy_member_fixture(IdentityDbSaveProtectedMember {
            app_key: &app_key,
            record: &record,
            label,
            signer: MemberSigner::Installation,
            target,
        })
        .await?;
        self.reset_local_identity_session();
        self.use_unlocked_app_key(&app_key, saved.signing_public_key);
        self.device.pending_local_identity_label = LocalIdentityCreation::ExistingIdentity;
        Ok(())
    }

    pub(in crate::manager) async fn save_invited_device(
        &mut self,
        input: &nook_core::PasskeyRecoveryInput<'_>,
    ) -> Result<(), NookError> {
        let material = input.protect_invited_device()?;
        let app_key = nook_core::AppKey::from_secret_str(material.identity_secret())?;
        self.save_and_adopt_member(IdentityDbSaveProtectedMember {
            app_key: &app_key,
            record: material.record(),
            label: DEFAULT_IDENTITY_LABEL,
            signer: MemberSigner::Installation,
            target: ProtectedIdentityTarget::New(NewIdentityScope::FirstInvitedDevice),
        })
        .await?;
        Ok(())
    }

    async fn save_and_adopt_member(
        &mut self,
        request: IdentityDbSaveProtectedMember<'_>,
    ) -> Result<String, NookError> {
        let app_key = request.app_key;
        let saved = NookDatabase::save_protected_member(request).await?;
        if !saved.identity.has_app_id(app_key.app_id()) {
            return Err(NookError::Database(
                "Persisted local identity does not own its app key".to_owned(),
            ));
        }

        self.reset_local_identity_session();
        self.use_unlocked_app_key(app_key, saved.signing_public_key);
        self.device.pending_local_identity_label = LocalIdentityCreation::ExistingIdentity;
        Ok(self.device.id.clone())
    }

    pub(in crate::manager) async fn adopt_unlocked_local_identity(
        &mut self,
        app_key: nook_core::AppKey,
        record: &nook_core::WrappedDeviceIdentity,
    ) -> Result<(), NookError> {
        // Unlock never recreates a retired entry or writes a replacement key.
        let signing_public_key = LocalIdentitySigner { app_key: &app_key }
            .load_after_unlock(record)
            .await?;
        self.reset_local_identity_session();
        self.use_unlocked_app_key(&app_key, signing_public_key);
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
        self.device.ceremony_rp = nook_core::CreationRpId::Unrecorded;
        self.device.identity_private_key = app_key.secret_string().into_inner().into();
        self.event_log.signing_public_key = signing_public_key;
    }
}

impl NookVaultManager {
    pub(in crate::manager) fn local_identity_label(label: &str) -> Result<String, &'static str> {
        let label = label.trim();
        if label.is_empty() {
            return Err("Identity label cannot be empty.");
        }
        Ok(label.to_owned())
    }
}

impl NookVaultManager {
    /// Stage an internal join or connection label without publishing it.
    pub(in crate::manager) async fn stage_local_identity_creation(
        &mut self,
        label: &str,
    ) -> Result<(), NookError> {
        let label = Self::local_identity_label(label)
            .map_err(|error| NookError::Database(error.to_owned()))?;
        Self::ensure_no_pending_vault_creation().await?;
        self.device.pending_local_identity_label = LocalIdentityCreation::Creating(label);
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
        let recovery_cleanup_pending = LocalIdentityRecovery::has_pending().await?;
        if simple_pending || sentinel_pending || recovery_cleanup_pending {
            return Err(NookError::Database(
                "Pending vault creation or recovery cleanup must finish before changing identities"
                    .to_owned(),
            ));
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Stage a distinct local identity. No directory or keyring state is
    /// written until its browser-protection ceremony succeeds.
    #[wasm_bindgen]
    pub async fn begin_local_identity_creation(
        &mut self,
        label: &str,
    ) -> Result<(), crate::NookRejection> {
        let label = PublicKeyringLabel::parse(label).map_err(NookError::from)?;
        self.stage_local_identity_creation(label.as_str()).await?;
        Ok(())
    }

    #[wasm_bindgen]
    pub fn cancel_local_identity_creation(&mut self) {
        self.device.pending_local_identity_label = LocalIdentityCreation::ExistingIdentity;
    }

    #[wasm_bindgen(getter)]
    pub fn local_identity_creation_pending(&self) -> bool {
        matches!(
            &self.device.pending_local_identity_label,
            LocalIdentityCreation::Creating(_) | LocalIdentityCreation::BesideApplicant { .. }
        )
    }

    /// Select a protected identity on this browser and lock the prior one.
    /// The selected identity must authenticate before it can open vaults.
    #[wasm_bindgen]
    pub async fn activate_local_identity(
        &mut self,
        identity_id: String,
    ) -> Result<(), crate::NookRejection> {
        let identity_id = IdentityId::parse(&identity_id)?;
        NookVaultManager::ensure_no_pending_vault_creation().await?;
        let selection = NookDatabase::select_local_identity(identity_id).await?;
        self.finish_local_identity_activation(&selection.selected_app_id);
        Ok(())
    }

    /// Select the protected local identity that owns an app key. Extension
    /// grants identify their installation by app ID rather than identity ID.
    #[wasm_bindgen]
    pub async fn activate_local_identity_for_app_id(
        &mut self,
        app_id: String,
    ) -> Result<String, crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        NookVaultManager::ensure_no_pending_vault_creation().await?;
        let changes_live_identity = self.device.public_app_id() != app_id.as_str();
        let entry = match NookDatabase::load_entry_for_app_id(&app_id).await? {
            StoredIdentityProtection::Protected(value) => Ok(value),
            StoredIdentityProtection::Unprotected => Err(NookError::invariant(
                "App key has no protected local identity.",
            )),
        }?;
        let selection = NookDatabase::select_local_identity(entry.identity_id().clone()).await?;
        if changes_live_identity {
            self.finish_local_identity_activation(&selection.selected_app_id);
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
    fn cancelled_creation_leaves_no_pending_identity() -> Result<(), &'static str> {
        let mut manager = NookVaultManager::new();
        manager.device.pending_local_identity_label =
            LocalIdentityCreation::Creating(NookVaultManager::local_identity_label("Work")?);
        assert!(manager.local_identity_creation_pending());

        manager.cancel_local_identity_creation();

        assert!(!manager.local_identity_creation_pending());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn explicit_public_names_are_validated_before_staging() {
        let mut manager = NookVaultManager::new();
        let invalid = "x".repeat(81);
        let refused = manager.begin_local_identity_creation(&invalid).await;
        assert!(refused.is_err());
        assert!(!manager.local_identity_creation_pending());
    }

    #[wasm_bindgen_test]
    fn empty_identity_labels_are_rejected() {
        assert_eq!(
            NookVaultManager::local_identity_label("   "),
            Err("Identity label cannot be empty.")
        );
    }

    #[wasm_bindgen_test]
    fn identity_transition_clears_provider_session_state() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.storage.provider =
            PreparedProvider::github_fixture("prior-identity-token", "owner/repository")?;
        manager.sync_outbox = SyncOutbox::Bound(OutboxTarget {
            provider: manager.storage.provider.cache_ref(),
            connection: WasmFixture::github_connection("prior-outbox-token", "owner/repository")?,
        });

        manager.reset_local_identity_session();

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

    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn pending_recovery_cleanup_blocks_creation_before_browser_protection()
    -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: identity_record::PENDING_LOCAL_IDENTITY_RECOVERY_CLEANUP_KEY,
            value: "pending",
        })
        .await?;
        let mut manager = NookVaultManager::new();

        let result = manager.begin_local_identity_creation("Work").await;

        assert!(result.is_err());
        assert!(!manager.local_identity_creation_pending());
        NookDatabase::idb_delete_key(identity_record::PENDING_LOCAL_IDENTITY_RECOVERY_CLEANUP_KEY)
            .await
    }

    #[wasm_bindgen_test]
    async fn app_activation_retains_target_after_another_tab_changes_selection()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
        manager
            .legacy_pin_fixture("personal identity pin".to_owned())
            .await
            .map_err(|error| anyhow::anyhow!("protect personal identity: {error:?}"))?;
        let personal_app_id = manager.device.public_app_id();
        manager
            .begin_local_identity_creation("Work")
            .await
            .map_err(|error| anyhow::anyhow!("begin work identity: {error:?}"))?;
        manager
            .legacy_pin_fixture("work identity pin".to_owned())
            .await
            .map_err(|error| anyhow::anyhow!("protect work identity: {error:?}"))?;
        assert_ne!(manager.device.public_app_id(), personal_app_id);

        manager.device.id.clone_from(&personal_app_id);
        manager.device.identity_private_key = Default::default();
        let previous_app_id = manager
            .activate_local_identity_for_app_id(personal_app_id.clone())
            .await
            .map_err(|error| anyhow::anyhow!("activate personal identity: {error:?}"))?;

        assert_ne!(previous_app_id, personal_app_id);
        let selected = match NookDatabase::load_selected_entry().await? {
            StoredIdentityProtection::Protected(value) => Ok(value),
            StoredIdentityProtection::Unprotected => {
                Err(anyhow::anyhow!("selected identity is missing"))
            }
        }?;
        assert_eq!(selected.app_id().as_str(), personal_app_id);
        assert_eq!(manager.device.public_app_id(), personal_app_id);

        let work_identity_id = NookDatabase::load_keyring()
            .await?
            .entries()
            .iter()
            .find(|entry| entry.app_id().as_str() != personal_app_id)
            .map(|entry| entry.identity_id().clone())
            .ok_or_else(|| anyhow::anyhow!("work identity is missing"))?;
        NookDatabase::select_local_identity(work_identity_id).await?;

        let listing = BrowserHeldVaults::load(&manager.device.public_app_id()).await?;
        let nook_core::ListingIdentity::InUse(listed_key) = listing.identity else {
            anyhow::bail!("provider listing lost the session's protected app key");
        };
        assert_eq!(listed_key.app_id.as_str(), personal_app_id);
        assert_eq!(manager.device.public_app_id(), personal_app_id);
        assert!(!manager.device.has_private_key());
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
        Ok(())
    }
}
