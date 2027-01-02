//! The two encrypted name fields used by provider discovery.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{AgeArmoredCiphertext, DecryptedPlaintext, OpaqueCiphertext, ProviderDisplayName};
use crate::VaultDecryptionSetupError;
use crate::{AppId, AppKey, MultiDeviceResult, VaultCrypto, VaultCryptoError, VaultCryptoResult};
use serde::{Deserialize, Serialize};

/// The keyring's name sealed to one member's encryption public key, so a
/// member's device can show it while the provider sees only ciphertext.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct MemberSealedName {
    pub app_id: AppId,
    pub name_ciphertext: AgeArmoredCiphertext,
}

/// The vault's display name as the event log last set it, still encrypted
/// under the epoch's `secrets_key`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ProjectedVaultName {
    /// No event named the vault.
    #[default]
    Unnamed,
    Named(OpaqueCiphertext),
}

impl AppKey {
    /// Only the member label addressed to this key may become its display name.
    pub fn open_keyring_name(
        &self,
        names: &[MemberSealedName],
    ) -> MultiDeviceResult<ProviderDisplayName> {
        let Some(name) = names.iter().find(|name| &name.app_id == self.app_id()) else {
            return Ok(ProviderDisplayName::default());
        };
        Ok(self.open_utf8(&name.name_ciphertext)?.publish_name())
    }
}

impl DecryptedPlaintext {
    /// Private to authenticated name reads. Wipe the source before publishing
    /// its visible label, including any discarded surrounding whitespace.
    fn publish_name(mut self) -> ProviderDisplayName {
        let display = ProviderDisplayName::from(self.0.trim());
        self.zeroize_plaintext();
        display
    }
}

impl ProjectedVaultName {
    pub fn open(&self, crypto: &VaultCrypto) -> VaultCryptoResult<ProviderDisplayName> {
        let Self::Named(encrypted) = self else {
            return Ok(ProviderDisplayName::default());
        };
        let armored = AgeArmoredCiphertext::try_from(encrypted)
            .map_err(VaultDecryptionSetupError::Armor)
            .map_err(VaultCryptoError::DecryptSetup)?;
        // The decryptor checks the age header and authenticates the payload.
        Ok(crypto.decrypt_value(&armored)?.publish_name())
    }
}
