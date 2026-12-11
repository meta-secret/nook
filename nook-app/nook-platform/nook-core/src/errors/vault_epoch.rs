//! Key-epoch rotation errors.

use nook_auth2::{MultiDeviceError, SecretPayloadError, ValidationError, VaultCryptoError};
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

    #[error("Secret {key} missing type metadata.")]
    MissingSecretType { key: String },

    #[error(transparent)]
    MultiDevice(#[from] MultiDeviceError),

    #[error(transparent)]
    VaultCrypto(#[from] VaultCryptoError),

    #[error(transparent)]
    SecretPayload(#[from] SecretPayloadError),

    #[error(transparent)]
    Validation(#[from] ValidationError),
}
