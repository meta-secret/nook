//! Incremental secret mutation errors.

use nook_auth2::{SecretPayloadError, ValidationError, VaultCryptoError};
use thiserror::Error;

pub type SessionResult<T> = Result<T, SessionError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(SessionErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a vault session operation failed, without its identifiers.")]
pub enum SessionError {
    #[error("projection cache is empty")]
    EmptyProjectionCache,

    #[error("The projection cache belongs to another vault than the one this session reads.")]
    ProjectionCacheOfAnotherVault,

    #[error("Replacement id must differ from the item being replaced.")]
    ReplacementIdUnchanged,

    #[error("Secret {id} not found.")]
    SecretNotFound { id: crate::SecretId },

    #[error("Secret {id} already exists.")]
    SecretAlreadyExists { id: crate::SecretId },

    #[error("Secret search catalog serialization failed: {0}")]
    SearchCatalogSerialize(String),

    #[error("Secret search catalog is invalid: {0}")]
    SearchCatalogInvalid(String),

    #[error(transparent)]
    Validation(#[from] ValidationError),

    #[error(transparent)]
    SecretPayload(#[from] SecretPayloadError),

    #[error(transparent)]
    VaultCrypto(#[from] VaultCryptoError),
}
