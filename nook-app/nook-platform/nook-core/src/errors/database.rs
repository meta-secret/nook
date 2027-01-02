//! In-memory vault database errors.

use super::SecretPayloadError;
use super::vault_format::VaultFormatError;
use nook_auth2::{ValidationError, VaultCryptoError};
use thiserror::Error;

pub type DatabaseResult<T> = Result<T, DatabaseError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(DatabaseErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a vault database operation failed, without its identifiers.")]
pub enum DatabaseError {
    #[error("Secret is missing required type metadata.")]
    MissingSecretType,

    #[error("{0}")]
    VaultFormat(#[from] VaultFormatError),

    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),

    #[error("{0}")]
    SecretPayload(#[from] SecretPayloadError),

    #[error("{0}")]
    Validation(#[from] ValidationError),
}
