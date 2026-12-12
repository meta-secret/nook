//! Passkey-PRF device-key wrapping errors.

use crate::DeviceKeyProtectionVersion;
use thiserror::Error;

pub type DeviceKeyProtectionResult<T> = Result<T, DeviceKeyProtectionError>;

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

    #[error("PIN must contain at least 6 characters.")]
    PinTooShort,

    #[error("Unsupported device-key protection version: {0}.")]
    UnsupportedVersion(DeviceKeyProtectionVersion),

    #[error("Unsupported device-key protection parameters.")]
    UnsupportedParameters,

    #[error("Invalid device-key protection field: {0}.")]
    InvalidField(&'static str),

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

    #[error("Failed to serialize the protected device identity.")]
    Serialize(#[source] serde_json::Error),

    #[error("Failed to parse the protected device identity.")]
    Parse(#[source] serde_json::Error),
}
