#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! A new keyring must not consume the protected app key awaiting approval.

use super::{LocalKeyringCreation, NookDatabase, NookVaultManager, StoredKeyringProtection};
use crate::NookError;
use crate::storage::keyring::MemberSigner;
use crate::{BrowserPasskeyClient, NookPasskeyUnlockOptions};
use nook_core::{
    AppKey, PasskeyDeviceProtectionMode, PasskeyIdentityUnlock, PasskeyRegistration,
    PasskeyRegistrationInput, PublicKeyringLabel, WebAuthnPrfOutput,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookFirstRunKeyringPreparation {
    Ready,
    ProtectSeparateKey,
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Only stage a second protection ceremony when the unlocked key must
    /// remain available for approval. No new key is stored on cancellation.
    #[wasm_bindgen]
    pub async fn prepare_first_run_keyring(
        &mut self,
        label: &str,
    ) -> Result<NookFirstRunKeyringPreparation, crate::NookRejection> {
        let label = PublicKeyringLabel::parse(label).map_err(NookError::from)?;
        let key = self.unlocked_app_key()?;
        let directory = NookDatabase::load_keyring_directory().await?;
        let record = directory.selected().map_err(NookError::from)?;
        if !record.has_app_id(key.app_id()) {
            return Err(NookError::invariant("The selected keyring changed during setup.").into());
        }
        self.cancel_local_keyring_creation();
        if let nook_auth2::JoinReservations::Clear = record.reservations() {
            return Ok(NookFirstRunKeyringPreparation::Ready);
        }
        Self::ensure_no_pending_vault_creation().await?;
        let StoredKeyringProtection::Protected(_) =
            NookDatabase::load_entry_for_app_id(key.app_id()).await?
        else {
            return Err(NookError::invariant("No protection for the selected applicant.").into());
        };
        self.device.pending_local_keyring_label = LocalKeyringCreation::BesideApplicant {
            label: label.as_str().to_owned(),
            applicant: key.app_id().clone(),
        };
        Ok(NookFirstRunKeyringPreparation::ProtectSeparateKey)
    }

    /// Verify the applicant's credential again and wrap an independent
    /// installation key with it. Never retain PRF bytes between ceremonies.
    #[wasm_bindgen]
    pub async fn protect_separate_keyring_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<(), crate::NookRejection> {
        let key = self.unlocked_app_key()?;
        if !matches!(&self.device.pending_local_keyring_label, LocalKeyringCreation::BesideApplicant {applicant, ..} if applicant == key.app_id())
        {
            return Err(NookError::invariant("No separate keyring is being prepared.").into());
        }
        let StoredKeyringProtection::Protected(entry) =
            NookDatabase::load_entry_for_app_id(key.app_id()).await?
        else {
            return Err(NookError::invariant("No protected applicant.").into());
        };
        let record = entry.wrapped_app_key();
        let options = NookPasskeyUnlockOptions::try_from(&record)?.request_options(rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&options).await?;
        let material = {
            let prf = WebAuthnPrfOutput::try_from(&credential)?;
            let _verified = record.unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: key.app_id(),
                prf_output: &prf,
            })?;
            PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &nook_core::WebAuthnCredentialId::try_from(&record)?,
                user_handle: &nook_core::WebAuthnUserHandle::try_from(&record)?,
                prf_input: &nook_core::WebAuthnPrfInput::try_from(&record)?,
                mode: PasskeyDeviceProtectionMode::AntiHacker,
            })
            .complete(&prf)?
        };
        let app_key = AppKey::try_from(material.identity_secret())?;
        let ceremony_rp = BrowserPasskeyClient::ceremony_rp(rp_id);
        self.persist_and_adopt_local_keyring(
            app_key,
            material.record(),
            MemberSigner::Installation,
        )
        .await?;
        self.device.ceremony_rp = ceremony_rp;
        Ok(())
    }
}
