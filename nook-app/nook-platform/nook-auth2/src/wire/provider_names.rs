//! The two encrypted name fields used by provider discovery.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{AgeArmoredCiphertext, DecryptedPlaintext, OpaqueCiphertext, ProviderDisplayName};
use crate::{AppId, AppKey, MultiDeviceResult, VaultCrypto, VaultCryptoError, VaultCryptoResult};
use age::armor::ArmoredReader;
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
        let DecryptedPlaintext(label) = &self.open_utf8(&name.name_ciphertext)?;
        Ok(ProviderDisplayName::from(label.as_str()))
    }
}

impl TryFrom<&OpaqueCiphertext> for AgeArmoredCiphertext {
    type Error = VaultCryptoError;

    /// Preserve age's header check and error. The subsequent authenticated
    /// decrypt still rejects invalid recipients, plaintext and payload tags.
    fn try_from(ciphertext: &OpaqueCiphertext) -> VaultCryptoResult<Self> {
        let OpaqueCiphertext(armor) = ciphertext;
        age::Decryptor::new_buffered(ArmoredReader::new(armor.as_bytes()))
            .map_err(|error| VaultCryptoError::DecryptSetup(error.to_string()))?;
        Ok(Self(armor.clone()))
    }
}

impl ProjectedVaultName {
    pub fn open(&self, crypto: &VaultCrypto) -> VaultCryptoResult<ProviderDisplayName> {
        let Self::Named(encrypted) = self else {
            return Ok(ProviderDisplayName::default());
        };
        let armored = AgeArmoredCiphertext::try_from(encrypted)?;
        let DecryptedPlaintext(label) = &crypto.decrypt_value(&armored)?;
        Ok(ProviderDisplayName::from(label.as_str()))
    }
}
