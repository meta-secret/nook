//! A saved passkey can be tried from welcome without publishing a keyring.
use super::{BrowserPasskeyClient, NookError, NookVaultManager, device_access};
use crate::passkey_browser::{ReportedCredentialId, ReportedUserHandle};
use nook_core::{
    CreationRpId, PasskeyBrowserObservation, PasskeyDeviceIdentityMaterial, PasskeyRecoveryInput,
    Refusal, WebAuthnCredentialId, WebAuthnUserHandle,
};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
use wasm_bindgen::prelude::wasm_bindgen;

struct FirstDevice {
    material: PasskeyDeviceIdentityMaterial,
    rp: CreationRpId,
    fingerprint: nook_auth2::CredentialLabel,
    observation: PasskeyBrowserObservation,
}

/// The manager owns all sensitive state. Replacing this slot on lock, reset,
/// or another ceremony drops it even if the browser keeps the old handle.
#[derive(Default)]
pub(in crate::manager) struct FirstDeviceSlot(Rc<Cell<Option<FirstDevice>>>);

/// A one-use reference to the current manager's unpublished device.
#[wasm_bindgen]
pub struct NookPendingFirstDevice(Weak<Cell<Option<FirstDevice>>>);

impl Drop for NookPendingFirstDevice {
    fn drop(&mut self) {
        if let Some(slot) = self.0.upgrade() {
            slot.take();
        }
    }
}

impl FirstDeviceSlot {
    fn stage(&mut self, device: FirstDevice) -> NookPendingFirstDevice {
        self.0 = Rc::new(Cell::new(Some(device)));
        NookPendingFirstDevice(Rc::downgrade(&self.0))
    }

    fn consume(&self, pending: &NookPendingFirstDevice) -> Result<FirstDevice, NookError> {
        if !pending.0.ptr_eq(&Rc::downgrade(&self.0)) {
            return Err(NookError::Refusal(
                Refusal::DeviceProtectionAuthorizationRequired,
            ));
        }
        self.0.take().ok_or(NookError::Refusal(
            Refusal::DeviceProtectionAuthorizationRequired,
        ))
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Authenticate once and prepare an independent installation for the
    /// empty browser. No local identity or provider data is written here.
    #[wasm_bindgen]
    pub async fn prepare_first_device_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<NookPendingFirstDevice, crate::NookRejection> {
        self.first_device = FirstDeviceSlot::default();
        self.require_empty_device_for_setup().await?;
        let options = BrowserPasskeyClient::recovery_options(rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&options).await?;
        let id = ReportedCredentialId::try_from(&credential)?;
        let credential_id = WebAuthnCredentialId::try_from(id)?;
        let fingerprint = nook_auth2::CredentialFingerprint::from(&credential_id).into();
        let input = PasskeyRecoveryInput {
            credential_id: &credential_id,
            user_handle: &WebAuthnUserHandle::try_from(ReportedUserHandle::try_from(&credential)?)?,
            prf_output: &BrowserPasskeyClient::require_prf_output(&credential)?,
        };
        Ok(self.first_device.stage(FirstDevice {
            material: input.protect_invited_device()?,
            rp: BrowserPasskeyClient::ceremony_rp(rp_id),
            fingerprint,
            observation: PasskeyBrowserObservation::from(&credential),
        }))
    }

    /// Commit only after a storage choice. The database rechecks the empty
    /// installation atomically, including when another tab finished first.
    #[wasm_bindgen]
    pub async fn commit_first_device(
        &mut self,
        pending: NookPendingFirstDevice,
    ) -> Result<(), crate::NookRejection> {
        let device = self.first_device.consume(&pending)?;
        drop(pending);
        self.require_empty_device_for_setup().await?;
        self.save_first_device_material(&device.material).await?;
        self.device.ceremony_rp = device.rp;
        drop(
            device_access::AppPasskeyUse {
                app_id: &self.device.public_app_id(),
                credential_fingerprint: &device.fingerprint,
                observation: device.observation,
            }
            .apply()
            .await,
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{DeviceProtectionStatus, WebAuthnPrfOutput};
    use wasm_bindgen_test::wasm_bindgen_test;

    fn stage(manager: &mut NookVaultManager) -> Result<NookPendingFirstDevice, NookError> {
        let input = PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_output: &WebAuthnPrfOutput::try_from(vec![10; 32])?,
        };
        Ok(manager.first_device.stage(FirstDevice {
            material: input.protect_invited_device()?,
            rp: CreationRpId::Unrecorded,
            fingerprint: nook_auth2::CredentialFingerprint::from(input.credential_id).into(),
            observation: PasskeyBrowserObservation::default(),
        }))
    }

    #[wasm_bindgen_test]
    async fn first_device_staging_cancels_without_publishing_and_rechecks_on_commit()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let cancelled = stage(&mut manager)?;
        drop(cancelled);
        assert!(manager.first_device.0.take().is_none());
        let stale = stage(&mut manager)?;
        manager.lock_device_identity();
        assert!(manager.commit_first_device(stale).await.is_err());
        let mut other = NookVaultManager::new();
        let wrong_manager = stage(&mut manager)?;
        assert!(other.commit_first_device(wrong_manager).await.is_err());
        assert_eq!(
            manager.device_protection_status().await?,
            DeviceProtectionStatus::Missing
        );
        drop(manager.begin_device_passphrase_setup().await?);
        let racing = stage(&mut other)?;
        let pending = stage(&mut manager)?;
        manager.commit_first_device(pending).await?;
        assert_eq!(
            manager.device_protection_status().await?,
            DeviceProtectionStatus::Unlocked
        );
        assert!(other.commit_first_device(racing).await.is_err());
        manager.lock_device_identity();
        assert_eq!(
            manager.device_protection_status().await?,
            DeviceProtectionStatus::Passkey
        );
        manager.delete_local_browser_data().await?;
        Ok(())
    }
}
