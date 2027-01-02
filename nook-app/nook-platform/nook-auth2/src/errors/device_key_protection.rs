//! Passkey-PRF device-key wrapping errors.

use crate::{DeviceKeyProtectionVersion, RecoveryPassphraseError};
use bech32::primitives::hrp::Error as HrpError;
use scrypt::errors::{InvalidOutputLen, InvalidParams};
use std::array::TryFromSliceError;
use std::str::Utf8Error;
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

/// Only the name of the rejected field enters the public diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DeviceKeyProtectionField {
    #[error("protection")]
    Protection,
    #[error("devicePassphrase")]
    DevicePassphrase,
    #[error("{0}")]
    Encoded(
        EncodedDeviceKeyProtectionField,
        #[source] ProtectionFieldError,
    ),
}

/// Base64 errors can contain the rejected byte, symbol or offset.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtectionFieldError {
    #[error("Invalid base64url byte.")]
    InvalidByte,
    #[error("Invalid base64url length.")]
    #[non_exhaustive]
    InvalidLength(#[source] base64::DecodeError),
    #[error("Invalid base64url length.")]
    #[non_exhaustive]
    SliceLength(#[source] base64::DecodeSliceError),
    #[error("Invalid final base64url symbol.")]
    InvalidLastSymbol,
    #[error("Invalid base64url padding.")]
    #[non_exhaustive]
    InvalidPadding(#[source] base64::DecodeError),
    #[error("Invalid base64url padding.")]
    #[non_exhaustive]
    SlicePadding(#[source] base64::DecodeSliceError),
    #[error("Decoded field is too short.")]
    TooShort,
    #[error("Decoded field is too long.")]
    #[non_exhaustive]
    TooLong(#[source] base64::DecodeSliceError),
}

impl From<base64::DecodeError> for ProtectionFieldError {
    fn from(error: base64::DecodeError) -> Self {
        match error {
            base64::DecodeError::InvalidByte(..) => Self::InvalidByte,
            base64::DecodeError::InvalidLength(_) => Self::InvalidLength(error),
            base64::DecodeError::InvalidLastSymbol { .. } => Self::InvalidLastSymbol,
            base64::DecodeError::InvalidPadding => Self::InvalidPadding(error),
        }
    }
}

impl From<base64::DecodeSliceError> for ProtectionFieldError {
    fn from(error: base64::DecodeSliceError) -> Self {
        match error {
            base64::DecodeSliceError::DecodeError(base64::DecodeError::InvalidLength(_)) => {
                Self::SliceLength(error)
            }
            base64::DecodeSliceError::DecodeError(base64::DecodeError::InvalidPadding) => {
                Self::SlicePadding(error)
            }
            base64::DecodeSliceError::DecodeError(error) => error.into(),
            base64::DecodeSliceError::OutputSliceTooSmall => Self::TooLong(error),
        }
    }
}

#[derive(Debug, Error)]
pub enum DeviceKeyRandomError {
    #[error("{0}")]
    Bytes(#[source] getrandom::Error),
    #[error("word generation")]
    Words(#[source] getrandom::Error),
}

#[derive(Debug, Error)]
pub enum DeviceKeyDerivationError {
    #[error("Failed to expand the device key.")]
    Hkdf(#[from] hkdf::InvalidLength),
    #[error("Invalid device passphrase scrypt parameters.")]
    ScryptParameters(#[from] InvalidParams),
    #[error("Invalid device passphrase scrypt key length.")]
    ScryptOutput(#[from] InvalidOutputLen),
}

#[derive(Debug, Error)]
pub enum DeviceKeyDecryptionError {
    #[error("Device identity authentication failed.")]
    Authentication(#[source] aes_gcm::Error),
    #[error("Device passphrase input is too long.")]
    TooLong,
    #[error("Invalid device passphrase words.")]
    Words(#[source] RecoveryPassphraseError),
    /// Only input-free parser failures may remain in the source chain.
    #[non_exhaustive]
    #[error("Invalid device passphrase word count.")]
    WordCount(#[source] RecoveryPassphraseError),
    #[error("Device passphrase confirmation failed.")]
    Mismatch,
}

#[derive(Debug, Error)]
pub enum DeviceIdentityError {
    #[error("Invalid device identity text.")]
    Utf8(#[from] Utf8Error),
    /// Only the fixed age identity prefix is parsed here.
    #[non_exhaustive]
    #[error("Invalid device identity prefix.")]
    Prefix(#[source] HrpError),
    #[error("Failed to encode the device identity.")]
    Encoding(#[from] bech32::EncodeError),
    #[error("Invalid age PQ identity.")]
    InvalidAgeIdentity,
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
    PrfOutputInvalid(#[from] TryFromSliceError),

    #[error("Unsupported device-key protection version: {0}.")]
    UnsupportedVersion(DeviceKeyProtectionVersion),

    #[error("Invalid device-key protection field: {0}.")]
    InvalidField(#[from] DeviceKeyProtectionField),

    #[error("Failed to generate device-key protection random bytes: {0}")]
    RandomBytes(#[from] DeviceKeyRandomError),

    #[error("Failed to derive the device-key wrapping key.")]
    KeyDerivation(#[from] DeviceKeyDerivationError),

    #[error("Failed to encrypt the device identity.")]
    Encrypt(#[source] aes_gcm::Error),

    #[error("Device-key authorization did not decrypt the device identity.")]
    Decrypt(#[from] DeviceKeyDecryptionError),

    #[error("Protected device identity does not match the stored device id.")]
    DeviceIdentityMismatch,

    #[error("Decrypted device identity is invalid.")]
    InvalidDeviceIdentity(#[from] DeviceIdentityError),
}
