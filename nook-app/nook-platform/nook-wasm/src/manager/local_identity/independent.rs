#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! A new keyring must not consume the protected app key awaiting approval.

use super::{LocalIdentityCreation, NookDatabase, NookVaultManager, StoredIdentityProtection};
use crate::NookError;
use crate::storage::identity_record::MemberSigner;
use crate::{BrowserPasskeyClient, NookPasskeyUnlockOptions};
use nook_core::{
    AppKey, PasskeyDeviceProtectionMode, PasskeyIdentityUnlock, PasskeyRegistration,
    PasskeyRegistrationInput, PublicKeyringLabel, WebAuthnPrfOutput, WrappedDeviceIdentity,
};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookFirstRunIdentityPreparation {
    Ready,
    ProtectSeparateKey,
    ProtectSeparatePin,
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Only stage a second protection ceremony when the unlocked key must
    /// remain available for approval. No new key is stored on cancellation.
    #[wasm_bindgen]
    pub async fn prepare_first_run_identity(
        &mut self,
        label: &str,
    ) -> Result<NookFirstRunIdentityPreparation, crate::NookRejection> {
        let label = PublicKeyringLabel::parse(label).map_err(NookError::from)?;
        let key = self.unlocked_app_key()?;
        let directory = NookDatabase::load_identity_directory().await?;
        let record = directory
            .selected()
            .map_err(NookDatabase::map_domain_error)?;
        if !record.has_app_id(key.app_id()) {
            return Err(NookError::invariant("The selected keyring changed during setup.").into());
        }
        self.cancel_local_identity_creation();
        if !record.has_reserved_join() {
            return Ok(NookFirstRunIdentityPreparation::Ready);
        }
        Self::ensure_no_pending_vault_creation().await?;
        let StoredIdentityProtection::Protected(entry) =
            NookDatabase::load_entry_for_app_id(key.app_id()).await?
        else {
            return Err(NookError::invariant("No protection for the selected applicant.").into());
        };
        self.device.pending_local_identity_label = LocalIdentityCreation::BesideApplicant {
            label: label.as_str().to_owned(),
            applicant: key.app_id().clone(),
        };
        Ok(match entry.wrapped_app_key() {
            WrappedDeviceIdentity::Pin(_) => NookFirstRunIdentityPreparation::ProtectSeparatePin,
            WrappedDeviceIdentity::PasskeyWrappedLocal(_)
            | WrappedDeviceIdentity::PasskeyDerived(_) => {
                NookFirstRunIdentityPreparation::ProtectSeparateKey
            }
        })
    }

    /// Verify the applicant's credential again and wrap an independent
    /// installation key with it. Never retain PRF bytes between ceremonies.
    #[wasm_bindgen]
    pub async fn protect_separate_identity_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<(), crate::NookRejection> {
        let key = self.unlocked_app_key()?;
        if !matches!(&self.device.pending_local_identity_label, LocalIdentityCreation::BesideApplicant {applicant, ..} if applicant == key.app_id())
        {
            return Err(NookError::invariant("No separate keyring is being prepared.").into());
        }
        let StoredIdentityProtection::Protected(entry) =
            NookDatabase::load_entry_for_app_id(key.app_id()).await?
        else {
            return Err(NookError::invariant("No protected applicant.").into());
        };
        let record = entry.wrapped_app_key();
        let options = NookPasskeyUnlockOptions::from_core(record)?.request_options(rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&options).await?;
        let material = {
            let output = Zeroizing::new(BrowserPasskeyClient::require_prf_output(&credential)?);
            let prf = WebAuthnPrfOutput::try_from(output.to_vec())?;
            let _verified = record.unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: key.app_id().as_str(),
                prf_output: &prf,
            })?;
            PasskeyRegistration::new(PasskeyRegistrationInput {
                credential_id: &record.credential_id()?,
                user_handle: &record.user_handle()?,
                prf_input: &record.prf_input()?,
                mode: PasskeyDeviceProtectionMode::AntiHacker,
            })
            .complete(&prf)?
        };
        let app_key = AppKey::from_secret_str(material.identity_secret())?;
        let ceremony_rp = BrowserPasskeyClient::ceremony_rp(rp_id)?;
        self.persist_and_adopt_local_identity(
            app_key,
            material.record(),
            MemberSigner::Installation,
        )
        .await?;
        self.device.ceremony_rp = ceremony_rp;
        Ok(())
    }
}
