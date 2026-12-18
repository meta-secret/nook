#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Explicit opt-in for newly generated local app keys only.

use super::{NookError, NookVaultManager, ProtectedKeyringLookup};
use crate::manager::session::LocalKeyringCreation;
use crate::storage::keyring::{
    KeyringDbSaveProtectedMember, MemberSigner, NewKeyringScope, ProtectedKeyringTarget,
};
use nook_core::{
    AppKey, DeviceProtectionStatus, GeneratedWordPin, Refusal, WordPinEntry, WordPinUnlock,
};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

/// The browser can display the generated words but cannot construct a setup.
#[wasm_bindgen]
pub struct NookWordPinSetup {
    generated: GeneratedWordPin,
    target: LocalKeyringCreation,
}

/// Whether typed words are the displayed setup words.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookWordPinEntry {
    Matches,
    Differs,
}

impl From<WordPinEntry> for NookWordPinEntry {
    fn from(entry: WordPinEntry) -> Self {
        match entry {
            WordPinEntry::Matches => Self::Matches,
            WordPinEntry::Differs => Self::Differs,
        }
    }
}

#[wasm_bindgen]
impl NookWordPinSetup {
    #[wasm_bindgen]
    #[must_use]
    pub fn words(&self) -> String {
        self.generated.expose().to_owned()
    }

    /// Check typed words before submitting them. The setup stays usable, so a
    /// mistyped entry can be corrected or the words shown again.
    #[wasm_bindgen(js_name = checkEntry)]
    #[must_use]
    pub fn check_entry(&self, entry: String) -> NookWordPinEntry {
        let entry = Zeroizing::new(entry);
        self.generated.check(&entry).into()
    }
}

impl NookVaultManager {
    async fn require_new_word_pin_target(&self) -> Result<(), crate::NookRejection> {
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
    pub async fn begin_word_pin_setup(&self) -> Result<NookWordPinSetup, crate::NookRejection> {
        self.require_new_word_pin_target().await?;
        Ok(NookWordPinSetup {
            generated: GeneratedWordPin::generate()?,
            target: self.device.pending_local_keyring_label.clone(),
        })
    }

    /// Submitting spends the setup on every attempt, including mismatch.
    /// Check the entry with `checkEntry` first to keep the setup on a typo.
    #[wasm_bindgen]
    pub async fn setup_device_protection_with_word_pin(
        &mut self,
        setup: NookWordPinSetup,
        confirmation: String,
    ) -> Result<(), crate::NookRejection> {
        let confirmation = Zeroizing::new(confirmation);
        if setup.target != self.device.pending_local_keyring_label {
            return Err(NookError::Refusal(Refusal::DeviceProtectionAuthorizationRequired).into());
        }
        self.require_new_word_pin_target().await?;
        let confirmed = setup.generated.confirm(&confirmation)?;
        drop(confirmation);
        let (app_key, record) = confirmed.protect()?;
        let (label, target) = Self::keyring_target(&setup.target);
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
    pub async fn unlock_device_protection_with_word_pin(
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
            let secret = identity.wrapped_identity.unlock_word_pin(&WordPinUnlock {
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
