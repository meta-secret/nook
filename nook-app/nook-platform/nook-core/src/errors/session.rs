//! Incremental secret mutation errors.

use super::{EventError, JsonInputError, SecretPayloadError, SymmetricKeyError};
use crate::{OutOfRangeBucket, SecretSearchCatalogBucket};
use nook_auth2::{ValidationError, VaultCryptoError};
use nook_i18n::keys;
use std::num::TryFromIntError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SearchCatalogSerializationError {
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    BucketVersion(#[from] TryFromIntError),
    #[error("hint body")]
    HintBody(#[source] serde_json::Error),
    #[error("signed hint")]
    SignedHint(#[source] serde_json::Error),
}

#[derive(Debug, Error)]
pub enum SearchCatalogError {
    #[error("{}", keys::ErrorsKey::ValidationSymmetricKeyInvalid)]
    IntegrityKey(#[source] SymmetricKeyError),
    #[error("{}", OutOfRangeBucket::from(.0))]
    BucketOutOfRange(SecretSearchCatalogBucket),
    #[error("invalid bucket data")]
    BucketData(#[source] JsonInputError),
    #[error("unsupported search catalog bucket version")]
    ZeroVersion(#[source] TryFromIntError),
    #[error("unsupported search catalog bucket version")]
    UnsupportedVersion,
    #[error("catalog bucket header does not match its storage key")]
    BucketHeaderMismatch,
    #[error("catalog entry does not belong to its encrypted bucket")]
    EntryBucketMismatch,
    #[error("catalog contains a duplicate secret id")]
    DuplicateId,
    #[error("encrypted hint rejected")]
    InvalidHint,
    #[error("encrypted hint rejected")]
    HintData(#[source] JsonInputError),
    #[error("encrypted hint rejected")]
    Publication(#[source] EventError),
}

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
    SearchCatalogSerialize(#[from] SearchCatalogSerializationError),

    #[error("Secret search catalog is invalid: {0}")]
    SearchCatalogInvalid(#[from] SearchCatalogError),

    #[error("{0}")]
    Validation(#[from] ValidationError),

    #[error("{0}")]
    SecretPayload(#[from] SecretPayloadError),

    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),
}
