//! Local device-protection persistence and destructive recovery.

use super::NookVaultManager;
use crate::AuthProviderDatabase;
use crate::manager::ManagerError;
use crate::manager::PreparedProvider;
use crate::manager::session::DeviceAuthentication;
use crate::storage::keyring::MemberSigner;
use crate::storage::keyring::{LocalKeyringRecoveryRequest, ProtectedKeyringLookup};
use crate::storage::keyring::{RecoveryTarget, RetiredInstallation};
use crate::{NookDatabase, NookError};
use nook_core::{AppId, AppKey, DeviceProtectionStatus, PasskeyMemberSigner};
use secrecy::SecretString;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookVaultManager {
    /// Resolve the persisted app identity targeted by locked local recovery.
    #[wasm_bindgen]
    pub async fn local_keyring_recovery_app_id(&self) -> Result<String, crate::NookRejection> {
        match self.load_protected_local_keyring().await? {
            ProtectedKeyringLookup::Configured(identity) => Ok(identity.app_id.as_str().to_owned()),
            ProtectedKeyringLookup::Unconfigured => {
                Err(NookError::invariant("No protected local keyring found for recovery.").into())
            }
        }
    }

    /// Zeroize this tab before another tab performs destructive local recovery.
    #[wasm_bindgen]
    pub fn quiesce_for_local_recovery(&mut self) {
        self.reset_vault_session();
        self.device.identity_private_key = SecretString::default();
        self.device.authentication = DeviceAuthentication::Unverified;
        self.device.id.clear();
        self.device.ceremony_rp = nook_core::CreationRpId::Unrecorded;
        // Dropping the prepared provider wipes its credential.
        self.storage.provider = PreparedProvider::ThisBrowser;
    }

    /// Destructive local recovery: forget the inaccessible keyring and its
    /// app-key-sealed provider credentials, preserving local encrypted vaults.
    #[wasm_bindgen]
    pub async fn reset_device_protection_for_recovery(
        &mut self,
        expected_app_id: &str,
    ) -> Result<(), crate::NookRejection> {
        let target = if expected_app_id.trim().is_empty() {
            match AppId::parse(&self.device.public_app_id()) {
                Ok(app_id) => RecoveryTarget::App(app_id),
                Err(_) => RecoveryTarget::Unspecified,
            }
        } else {
            RecoveryTarget::App(AppId::parse(expected_app_id)?)
        };
        self.quiesce_for_local_recovery();
        let recovery =
            NookDatabase::delete_device_identity_for_recovery(LocalKeyringRecoveryRequest {
                target,
            })
            .await?;
        if recovery.has_remaining_local_keyrings {
            if let RetiredInstallation::App(app_id) = &recovery.retired_app_id {
                AuthProviderDatabase::delete_auth_providers_for_app_id(app_id).await?;
            }
        } else {
            AuthProviderDatabase::delete_auth_providers_db().await?;
        }
        recovery.complete().await?;
        Ok(())
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn load_protected_local_keyring(
        &self,
    ) -> Result<ProtectedKeyringLookup, NookError> {
        let session_app_id = self.device.public_app_id();
        if session_app_id.is_empty() {
            NookDatabase::load_wrapped_device_identity().await
        } else {
            let session_app_id =
                AppId::try_from(session_app_id).map_err(ManagerError::RecoveryIdentity)?;
            NookDatabase::load_wrapped_device_identity_for_app_id(&session_app_id).await
        }
    }

    pub(super) async fn persisted_device_protection_status(
        &self,
    ) -> Result<nook_core::DeviceProtectionStatus, NookError> {
        Ok(match self.load_protected_local_keyring().await? {
            ProtectedKeyringLookup::Configured(identity)
                if matches!(
                    identity.wrapped_identity,
                    nook_core::WrappedDeviceIdentity::WordPin(_)
                ) =>
            {
                DeviceProtectionStatus::DevicePassphrase
            }
            ProtectedKeyringLookup::Configured(_) => DeviceProtectionStatus::Passkey,
            ProtectedKeyringLookup::Unconfigured => DeviceProtectionStatus::Missing,
        })
    }

    pub(super) fn clear_failed_device_protection(&mut self) {
        self.device.id.clear();
        self.lock_device_identity();
    }

    pub(super) async fn save_passkey_material(
        &mut self,
        material: &nook_core::PasskeyDeviceIdentityMaterial,
    ) -> Result<String, NookError> {
        let identity = AppKey::try_from(material.identity_secret())?;
        let signer = match material.signer() {
            PasskeyMemberSigner::Derived(seed) => MemberSigner::Passkey(seed),
            PasskeyMemberSigner::Installation => MemberSigner::Installation,
        };
        self.persist_and_adopt_local_keyring(identity, material.record(), signer)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn quiesce_clears_sensitive_session_state() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.device.id = "device-id".to_owned();
        manager.device.identity_private_key = "private-key".into();
        manager.event_log.signing_public_key =
            nook_core::DeviceSigningPublicKey::Ed25519Hex("ab".repeat(32));
        manager.storage.provider = PreparedProvider::from(WasmFixture::s3_connection()?);

        manager.quiesce_for_local_recovery();

        assert!(manager.device.id.is_empty());
        assert!(!manager.device.has_private_key());
        assert_eq!(
            manager.event_log.signing_public_key,
            nook_core::DeviceSigningPublicKey::Unavailable
        );
        // The prepared provider, with its key, is gone.
        assert!(matches!(
            manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        Ok(())
    }
}
