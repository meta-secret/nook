//! Key-material errors become crypto failures.

use super::super::{CryptoFailure, NookFailure};
use crate::{
    AgeCryptoError, AgeCryptoErrorKind, DeviceKeyProtectionError, DeviceKeyProtectionErrorKind,
    RecoveryPassphraseError, RecoveryPassphraseErrorKind, VaultCryptoError, VaultCryptoErrorKind,
};

impl From<&VaultCryptoError> for NookFailure {
    fn from(error: &VaultCryptoError) -> Self {
        match error {
            VaultCryptoError::Age(inner) => Self::from(inner),
            VaultCryptoError::EncryptSetup(_)
            | VaultCryptoError::ArmorWrap(_)
            | VaultCryptoError::Encrypt(_)
            | VaultCryptoError::Write(_)
            | VaultCryptoError::Finish(_)
            | VaultCryptoError::ArmorFinish(_)
            | VaultCryptoError::InvalidUtf8Armor(_)
            | VaultCryptoError::DecryptSetup(_)
            | VaultCryptoError::Decrypt(_)
            | VaultCryptoError::Read(_) => Self::Crypto(CryptoFailure::VaultCrypto(
                VaultCryptoErrorKind::from(error),
            )),
        }
    }
}

impl From<&AgeCryptoError> for NookFailure {
    fn from(error: &AgeCryptoError) -> Self {
        Self::Crypto(CryptoFailure::Age(AgeCryptoErrorKind::from(error)))
    }
}

impl From<&DeviceKeyProtectionError> for NookFailure {
    fn from(error: &DeviceKeyProtectionError) -> Self {
        Self::Crypto(CryptoFailure::DeviceKeyProtection(
            DeviceKeyProtectionErrorKind::from(error),
        ))
    }
}

impl From<&RecoveryPassphraseError> for NookFailure {
    fn from(error: &RecoveryPassphraseError) -> Self {
        Self::Crypto(CryptoFailure::RecoveryPassphrase(
            RecoveryPassphraseErrorKind::from(error),
        ))
    }
}
