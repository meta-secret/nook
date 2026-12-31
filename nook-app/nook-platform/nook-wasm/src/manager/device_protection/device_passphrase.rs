#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Explicit opt-in for newly generated local app keys only.

use super::{NookError, NookVaultManager, ProtectedKeyringLookup};
use crate::manager::local_keyring::LocalKeyringTarget;
use crate::manager::session::LocalKeyringCreation;
use crate::storage::keyring::{
    KeyringDbSaveProtectedMember, MemberSigner, NewKeyringScope, ProtectedKeyringTarget,
};
use nook_core::{
    AppKey, DevicePassphraseEntry, DevicePassphraseUnlock, DeviceProtectionStatus,
    GeneratedDevicePassphrase, Refusal,
};
use secrecy::ExposeSecret;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

/// The browser can display the generated words but cannot construct a setup.
#[wasm_bindgen]
pub struct NookDevicePassphraseSetup {
    generated: GeneratedDevicePassphrase,
    target: LocalKeyringCreation,
}

/// Whether typed words are the displayed setup words.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookDevicePassphraseEntry {
    Matches,
    Differs,
}

impl From<DevicePassphraseEntry> for NookDevicePassphraseEntry {
    fn from(entry: DevicePassphraseEntry) -> Self {
        match entry {
            DevicePassphraseEntry::Matches => Self::Matches,
            DevicePassphraseEntry::Differs => Self::Differs,
        }
    }
}

#[wasm_bindgen]
impl NookDevicePassphraseSetup {
    /// Keep the canonical extension response readable by previously installed popups.
    #[wasm_bindgen]
    #[must_use]
    pub fn words(&self) -> String {
        self.generated.expose().to_owned()
    }

    /// The passphrase shown during web setup.
    #[wasm_bindgen]
    #[must_use]
    pub fn display_words(&self) -> String {
        self.generated.display().expose_secret().to_owned()
    }

    /// Check typed words before submitting them. The setup stays usable, so a
    /// mistyped entry can be corrected or the words shown again.
    #[wasm_bindgen]
    #[must_use]
    pub fn check_entry(&self, entry: String) -> NookDevicePassphraseEntry {
        let entry = Zeroizing::new(entry);
        self.generated.check(&entry).into()
    }
}

impl NookVaultManager {
    async fn require_new_device_passphrase_target(&self) -> Result<(), crate::NookRejection> {
        if !self.is_creating_local_keyring()
            && self.device_protection_status().await? != DeviceProtectionStatus::Missing
        {
            return Err(NookError::Refusal(Refusal::DeviceProtectionAuthorizationRequired).into());
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn begin_device_passphrase_setup(
        &self,
    ) -> Result<NookDevicePassphraseSetup, crate::NookRejection> {
        self.require_new_device_passphrase_target().await?;
        Ok(NookDevicePassphraseSetup {
            generated: GeneratedDevicePassphrase::generate()?,
            target: self.device.pending_local_keyring_label.clone(),
        })
    }

    /// Submitting spends the setup on every attempt, including mismatch.
    /// Check the entry with `check_entry` first to keep the setup on a typo.
    #[wasm_bindgen]
    pub async fn setup_device_protection_with_device_passphrase(
        &mut self,
        setup: NookDevicePassphraseSetup,
        confirmation: String,
    ) -> Result<(), crate::NookRejection> {
        let confirmation = Zeroizing::new(confirmation);
        if setup.target != self.device.pending_local_keyring_label {
            return Err(NookError::Refusal(Refusal::DeviceProtectionAuthorizationRequired).into());
        }
        self.require_new_device_passphrase_target().await?;
        let confirmed = setup.generated.confirm(&confirmation)?;
        drop(confirmation);
        let (app_key, record) = confirmed.protect()?;
        let LocalKeyringTarget { label, target } = LocalKeyringTarget::from(&setup.target);
        // Recheck an empty installation in the same transaction as publication.
        let scope = match target {
            ProtectedKeyringTarget::Existing => NewKeyringScope::FirstDevice,
            ProtectedKeyringTarget::New(scope) => scope,
        };
        self.save_and_adopt_member(KeyringDbSaveProtectedMember {
            app_key: &app_key,
            record: &record,
            label,
            signer: MemberSigner::Installation,
            target: ProtectedKeyringTarget::New(scope),
        })
        .await?;
        Ok(())
    }

    #[wasm_bindgen]
    pub async fn unlock_device_protection_with_device_passphrase(
        &mut self,
        pin: String,
    ) -> Result<(), crate::NookRejection> {
        let pin = Zeroizing::new(pin);
        let ProtectedKeyringLookup::Configured(identity) =
            self.load_protected_local_keyring().await?
        else {
            return Err(NookError::Refusal(Refusal::DeviceProtectionAuthorizationRequired).into());
        };
        let app_key = {
            let secret =
                identity
                    .wrapped_identity
                    .unlock_device_passphrase(&DevicePassphraseUnlock {
                        stored_device_id: identity.app_id.as_str(),
                        pin: &pin,
                    })?;
            AppKey::from_secret_str(&secret)?
        };
        drop(pin);
        self.adopt_unlocked_local_keyring(app_key, &identity.wrapped_identity)
            .await?;
        Ok(())
    }
}
