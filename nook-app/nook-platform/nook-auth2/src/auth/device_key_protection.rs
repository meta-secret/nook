#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Passkey PRF and generated device passphrase protection for browser age PQ device identities.
//!
//! Browser `navigator.credentials` calls stay in the presentation layer. This
//! module accepts the 32-byte PRF output and derives a deterministic age
//! identity from the passkey or decrypts a passkey-wrapped local identity.
//! A separate local-only operation seals fresh app keys under generated words.

use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, KeyInit, Payload, array::Array},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use bech32::{Bech32, Hrp};
use getrandom::fill;
use hkdf::Hkdf;
use nook_authenticator_domain::PasskeyDeviceProtectionMode;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    DeviceIdentitySecret, SigningSeedHex,
    auth::multi_device::AppKey,
    errors::{DeviceKeyProtectionError, DeviceKeyProtectionResult},
};

mod registration;
pub use registration::{
    AwaitingPasskeyAssertion, PasskeyRegistration, PasskeyRegistrationInput,
    PasskeyRegistrationOutcome,
};
mod unlock;
pub use unlock::{PasskeyIdentityUnlock, PasskeyRecoveryInput};
mod protected_identity;
pub use protected_identity::*;
mod webauthn_bytes;
pub use webauthn_bytes::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct DeviceKeyProtectionVersion(u32);

impl DeviceKeyProtectionVersion {
    pub const PASSKEY_DERIVED: Self = Self(3);
    pub const PASSKEY_WRAPPED_LOCAL: Self = Self(4);

    pub(crate) const fn to_be_bytes(self) -> [u8; size_of::<u32>()] {
        self.0.to_be_bytes()
    }
}

impl From<DeviceKeyProtectionVersion> for u32 {
    fn from(value: DeviceKeyProtectionVersion) -> Self {
        value.0
    }
}

impl fmt::Display for DeviceKeyProtectionVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl TryFrom<u32> for DeviceKeyProtectionVersion {
    type Error = crate::UnsupportedProtocolVersion;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            3 => Ok(Self::PASSKEY_DERIVED),
            4 => Ok(Self::PASSKEY_WRAPPED_LOCAL),
            _ => Err(crate::UnsupportedProtocolVersion::DeviceKeyProtection),
        }
    }
}

pub const PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION: DeviceKeyProtectionVersion =
    DeviceKeyProtectionVersion::PASSKEY_DERIVED;
pub const PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION: DeviceKeyProtectionVersion =
    DeviceKeyProtectionVersion::PASSKEY_WRAPPED_LOCAL;

const PRF_INPUT_LEN: usize = 32;
const PRF_OUTPUT_LEN: usize = 32;
const USER_HANDLE_MAX_LEN: usize = 64;
const CREDENTIAL_ID_MAX_LEN: usize = 1024;
const PASSKEY_WRAPPING_SALT_LEN: usize = 32;
const AES_KEY_LEN: usize = 32;
const AES_GCM_NONCE_LEN: usize = 12;
const DETERMINISTIC_PRF_INPUT_CONTEXT: &[u8] = b"nook/passkey-device-prf-input/v1";
const DETERMINISTIC_IDENTITY_HKDF_INFO: &[u8] = b"nook/passkey-derived-age-pq/v1";
/// The member's event signer, from the same PRF output as the app key.
const DETERMINISTIC_SIGNER_HKDF_INFO: &[u8] = b"nook/passkey-derived-ed25519-signer/v1";
const PASSKEY_WRAPPING_HKDF_INFO: &[u8] = b"nook/passkey-wrapped-local-age-pq/v1";
const PASSKEY_WRAPPED_AAD_CONTEXT: &[u8] = b"nook/device-identity-passkey-wrapped-local/v1";
const AGE_SECRET_KEY_PREFIX: &str = "age-secret-key-pq-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceKeyProtectionSetup {
    user_handle: WebAuthnUserHandle,
    prf_input: WebAuthnPrfInput,
}

impl DeviceKeyProtectionSetup {
    pub fn new(
        user_handle: WebAuthnUserHandle,
        prf_input: WebAuthnPrfInput,
    ) -> DeviceKeyProtectionResult<Self> {
        if user_handle.as_ref().len() != PRF_INPUT_LEN {
            return Err(DeviceKeyProtectionError::UserHandleInvalid);
        }
        Ok(Self {
            user_handle,
            prf_input,
        })
    }

    pub fn generate() -> DeviceKeyProtectionResult<Self> {
        let mut user_handle = [0u8; PRF_INPUT_LEN];
        fill(&mut user_handle)
            .map_err(|error| DeviceKeyProtectionError::RandomBytes(error.to_string()))?;
        Ok(Self {
            user_handle: user_handle.to_vec().try_into()?,
            prf_input: WebAuthnPrfInput::deterministic(),
        })
    }

    #[must_use]
    pub fn user_handle(&self) -> &WebAuthnUserHandle {
        &self.user_handle
    }

    #[must_use]
    pub fn prf_input(&self) -> &WebAuthnPrfInput {
        &self.prf_input
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyAssertionRequest {
    credential_id: WebAuthnCredentialId,
    prf_input: WebAuthnPrfInput,
}

impl PasskeyAssertionRequest {
    #[must_use]
    pub fn new(credential_id: WebAuthnCredentialId, prf_input: WebAuthnPrfInput) -> Self {
        Self {
            credential_id,
            prf_input,
        }
    }

    #[must_use]
    pub fn credential_id(&self) -> &WebAuthnCredentialId {
        &self.credential_id
    }

    #[must_use]
    pub fn prf_input(&self) -> &WebAuthnPrfInput {
        &self.prf_input
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRecoveryRequest {
    prf_input: WebAuthnPrfInput,
}

impl PasskeyRecoveryRequest {
    #[must_use]
    pub fn prf_input(&self) -> &WebAuthnPrfInput {
        &self.prf_input
    }
}

/// The event signer a passkey-protected member signs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasskeyMemberSigner {
    /// Derived from the passkey's PRF output beside the app key, under its
    /// own label, so the passkey re-derives the signer wherever it
    /// re-derives the app key.
    Derived(SigningSeedHex),
    /// The passkey wraps a random app key, so the signer stays this
    /// installation's own: one signer per app key keeps a revoked
    /// installation's signatures revoked.
    Installation,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PasskeyDeviceIdentityMaterial {
    device_id: crate::AppId,
    identity_secret: DeviceIdentitySecret,
    record: WrappedDeviceIdentity,
    signer: PasskeyMemberSigner,
}

impl fmt::Debug for PasskeyDeviceIdentityMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeyDeviceIdentityMaterial")
            .field("device_id", &self.device_id)
            .field("identity_secret", &"<redacted>")
            .field("record", &self.record)
            .field("signer", &self.signer)
            .finish()
    }
}

impl PasskeyDeviceIdentityMaterial {
    #[must_use]
    pub fn device_id(&self) -> &crate::AppId {
        &self.device_id
    }

    #[must_use]
    pub fn identity_secret(&self) -> &DeviceIdentitySecret {
        &self.identity_secret
    }

    #[must_use]
    pub fn record(&self) -> &WrappedDeviceIdentity {
        &self.record
    }

    #[must_use]
    pub fn signer(&self) -> &PasskeyMemberSigner {
        &self.signer
    }
}

impl From<PasskeyDeviceIdentityMaterial> for DeviceIdentitySecret {
    fn from(material: PasskeyDeviceIdentityMaterial) -> Self {
        material.identity_secret
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasskeyRegistrationPrfOutput {
    Unavailable,
    Available(WebAuthnPrfOutput),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_uses_random_user_handle_and_deterministic_prf_input() -> anyhow::Result<()> {
        let setup = DeviceKeyProtectionSetup::generate()?;
        let other = DeviceKeyProtectionSetup::generate()?;
        assert_eq!(setup.user_handle().as_ref().len(), 32);
        assert_eq!(setup.prf_input().as_ref().len(), 32);
        assert_ne!(setup.user_handle(), other.user_handle());
        assert_eq!(setup.prf_input(), &WebAuthnPrfInput::deterministic());
        assert_eq!(setup.prf_input(), other.prf_input());
        Ok(())
    }

    #[test]
    fn setup_rejects_material_outside_the_rust_owned_contract() -> anyhow::Result<()> {
        let setup = DeviceKeyProtectionSetup::new(
            WebAuthnUserHandle::try_from(vec![7u8; 32])?,
            WebAuthnPrfInput::try_from(vec![7u8; 32])?,
        )?;
        assert_eq!(setup.user_handle().as_ref(), &[7u8; 32]);
        assert_eq!(setup.prf_input().as_ref(), &[7u8; 32]);
        assert!(matches!(
            WebAuthnCredentialId::try_from(Vec::new()),
            Err(DeviceKeyProtectionError::CredentialIdEmpty)
        ));
        assert!(matches!(
            WebAuthnUserHandle::try_from(Vec::new()),
            Err(DeviceKeyProtectionError::UserHandleInvalid)
        ));
        assert!(matches!(
            WebAuthnUserHandle::try_from(vec![8u8; 65]),
            Err(DeviceKeyProtectionError::UserHandleInvalid)
        ));
        assert!(matches!(
            WebAuthnPrfInput::try_from(vec![8u8; 31]),
            Err(DeviceKeyProtectionError::PrfInputInvalid)
        ));
        let oversized = WebAuthnUserHandle::try_from(vec![8u8; 33])?;
        assert!(
            DeviceKeyProtectionSetup::new(oversized, WebAuthnPrfInput::deterministic()).is_err()
        );
        Ok(())
    }

    #[test]
    fn device_key_protection_version_validates_serde_input() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::from_str::<DeviceKeyProtectionVersion>("3")?,
            DeviceKeyProtectionVersion::PASSKEY_DERIVED
        );
        assert_eq!(
            serde_json::from_str::<DeviceKeyProtectionVersion>("4")?,
            DeviceKeyProtectionVersion::PASSKEY_WRAPPED_LOCAL
        );
        assert!(serde_json::from_str::<DeviceKeyProtectionVersion>("1").is_err());
        assert!(serde_json::from_str::<DeviceKeyProtectionVersion>("2").is_err());
        assert_eq!(
            DeviceKeyProtectionVersion::try_from(2),
            Err(crate::UnsupportedProtocolVersion::DeviceKeyProtection)
        );
        assert!(serde_json::from_str::<DeviceKeyProtectionVersion>("4294967296").is_err());
        Ok(())
    }
}
