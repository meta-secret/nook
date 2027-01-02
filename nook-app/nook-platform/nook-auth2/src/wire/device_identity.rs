//! Device protection parses the age identity once, keeping its original spelling.

use super::{DecryptedBytes, DecryptedPlaintext, DeviceIdentitySecret, SigningSeedHex};
use crate::auth::device_key_protection::DETERMINISTIC_SIGNER_HKDF_INFO;
use crate::{
    AppId, AppKey, DeviceIdentityError, DeviceKeyProtectionError, DeviceKeyProtectionResult,
    SigningSeedError,
};
use age::pq::Identity;
use sha2::Sha256;
use std::mem;
use zeroize::Zeroizing;

pub(crate) struct UnlockedDeviceIdentity {
    key: AppKey,
    secret: DeviceIdentitySecret,
}

impl TryFrom<DecryptedBytes> for UnlockedDeviceIdentity {
    type Error = DeviceIdentityError;

    fn try_from(bytes: DecryptedBytes) -> Result<Self, Self::Error> {
        let mut plaintext = DecryptedPlaintext::try_from(bytes)?;
        let DecryptedPlaintext(encoded) = &mut plaintext;
        Self::try_from(Zeroizing::new(mem::take(encoded)))
    }
}

impl TryFrom<DeviceIdentitySecret> for UnlockedDeviceIdentity {
    type Error = DeviceIdentityError;

    fn try_from(mut secret: DeviceIdentitySecret) -> Result<Self, Self::Error> {
        let DeviceIdentitySecret(encoded) = &mut secret;
        Self::try_from(Zeroizing::new(mem::take(encoded)))
    }
}

impl TryFrom<Zeroizing<String>> for UnlockedDeviceIdentity {
    type Error = DeviceIdentityError;

    fn try_from(mut encoded: Zeroizing<String>) -> Result<Self, Self::Error> {
        // The age PQ parser returns a static explanation, not an Error.
        let trimmed = encoded.trim();
        let Ok(identity) = trimmed.parse::<Identity>() else {
            return Err(DeviceIdentityError::InvalidAgeIdentity);
        };
        let secret = if trimmed.len() == encoded.len() {
            DeviceIdentitySecret(mem::take(&mut *encoded))
        } else {
            DeviceIdentitySecret(trimmed.to_owned())
        };
        Ok(Self {
            key: AppKey::derive_app_id(identity),
            secret,
        })
    }
}

impl UnlockedDeviceIdentity {
    pub(crate) fn require_device(self, stored: &AppId) -> DeviceKeyProtectionResult<Self> {
        if self.key.app_id() != stored {
            return Err(DeviceKeyProtectionError::DeviceIdentityMismatch);
        }
        Ok(self)
    }
}

impl From<UnlockedDeviceIdentity> for DeviceIdentitySecret {
    fn from(identity: UnlockedDeviceIdentity) -> Self {
        identity.secret
    }
}

impl From<UnlockedDeviceIdentity> for AppKey {
    fn from(identity: UnlockedDeviceIdentity) -> Self {
        identity.key
    }
}

impl<'a> From<&'a UnlockedDeviceIdentity> for &'a AppId {
    fn from(identity: &'a UnlockedDeviceIdentity) -> Self {
        identity.key.app_id()
    }
}

impl SigningSeedHex {
    pub(crate) fn derive_device_signer(
        hkdf: &hkdf::Hkdf<Sha256>,
    ) -> Result<Self, hkdf::InvalidLength> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        hkdf.expand(DETERMINISTIC_SIGNER_HKDF_INFO, bytes.as_mut())?;
        Ok(Self(hex::encode(bytes.as_slice())))
    }
}

impl From<hex::FromHexError> for SigningSeedError {
    fn from(error: hex::FromHexError) -> Self {
        match error {
            hex::FromHexError::InvalidHexCharacter { .. } => Self::InvalidEncoding,
            hex::FromHexError::OddLength | hex::FromHexError::InvalidStringLength => {
                Self::InvalidLength
            }
        }
    }
}
