//! Session-scoped vault encryption.

use crate::{VaultCryptoError, VaultKeys};
pub use nook_auth2::VaultCrypto;

/// The cipher and the keys that opened it share one unlocked session.
pub struct VaultSessionCrypto {
    crypto: VaultCrypto,
    keys: VaultKeys,
}

impl TryFrom<VaultKeys> for VaultSessionCrypto {
    type Error = VaultCryptoError;

    fn try_from(keys: VaultKeys) -> Result<Self, Self::Error> {
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        Ok(Self { crypto, keys })
    }
}

impl VaultSessionCrypto {
    #[must_use]
    pub fn keys(&self) -> &VaultKeys {
        &self.keys
    }

    #[must_use]
    pub fn crypto(&self) -> &VaultCrypto {
        &self.crypto
    }
}
