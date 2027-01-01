//! Passkey-PRF device-key wrapping errors.

use crate::DeviceKeyProtectionVersion;
use thiserror::Error;

pub type DeviceKeyProtectionResult<T> = Result<T, DeviceKeyProtectionError>;

/// Fields in a stored protection record whose contents require base64url decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "camelCase")]
pub enum EncodedDeviceKeyProtectionField {
    CredentialId,
    UserHandle,
    PrfInput,
    HkdfSalt,
    Salt,
    Nonce,
    Ciphertext,
}

/// Only the name of the rejected field can enter a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "camelCase")]
pub enum DeviceKeyProtectionField {
    Protection,
    DevicePassphrase,
    #[strum(transparent)]
    Encoded(EncodedDeviceKeyProtectionField),
}

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(DeviceKeyProtectionErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why device-key protection failed, without its inputs.")]
pub enum DeviceKeyProtectionError {
    #[error("Passkey credential id is required.")]
    CredentialIdEmpty,

    #[error("Passkey credential id is too large.")]
    CredentialIdTooLarge,

    #[error("Passkey user handle must contain between 1 and 64 bytes.")]
    UserHandleInvalid,

    #[error("Passkey PRF input must contain exactly 32 bytes.")]
    PrfInputInvalid,

    #[error("Passkey PRF output must contain exactly 32 bytes.")]
    PrfOutputInvalid,

    #[error("Unsupported device-key protection version: {0}.")]
    UnsupportedVersion(DeviceKeyProtectionVersion),

    #[error("Invalid device-key protection field: {0}.")]
    InvalidField(DeviceKeyProtectionField),

    #[error("Failed to generate device-key protection random bytes: {0}")]
    RandomBytes(String),

    #[error("Failed to derive the device-key wrapping key.")]
    KeyDerivation,

    #[error("Failed to encrypt the device identity.")]
    Encrypt,

    #[error("Device-key authorization did not decrypt the device identity.")]
    Decrypt,

    #[error("Protected device identity does not match the stored device id.")]
    DeviceIdentityMismatch,

    #[error("Decrypted device identity is invalid.")]
    InvalidDeviceIdentity,
}
