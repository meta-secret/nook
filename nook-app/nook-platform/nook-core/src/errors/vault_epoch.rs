//! Key-epoch rotation errors.

use super::SecretPayloadError;
use nook_auth2::{MultiDeviceError, ValidationError, VaultCryptoError};
use thiserror::Error;

pub type VaultEpochResult<T> = Result<T, VaultEpochError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(VaultEpochErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a vault key epoch operation failed, without its identifiers.")]
pub enum VaultEpochError {
    #[error("failed to serialize member records")]
    MemberRecordsSerialize(#[source] serde_json::Error),

    #[error("Secret missing type metadata.")]
    MissingSecretType,

    #[error("{0}")]
    MultiDevice(#[from] MultiDeviceError),

    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),

    #[error("{0}")]
    SecretPayload(#[from] SecretPayloadError),

    #[error("{0}")]
    Validation(#[from] ValidationError),
}
