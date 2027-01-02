//! Symmetric vault encryption (age scrypt) errors.

use super::age_crypto::AgeCryptoError;
use super::{AgeEncryptionSetupError, AgeHeaderError, AgeReadError};
use std::{io, str::Utf8Error};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultDecryptionSetupError {
    #[error("{0}")]
    Armor(#[source] crate::ValidationError),
    #[error("{0}")]
    Header(#[from] AgeHeaderError),
}

pub type VaultCryptoResult<T> = Result<T, VaultCryptoError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(VaultCryptoErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Which vault encryption step failed, without its library message.")]
pub enum VaultCryptoError {
    #[error("Encryption setup error: {0}")]
    EncryptSetup(#[source] Box<AgeEncryptionSetupError>),

    #[error("Armor wrap error: {0}")]
    ArmorWrap(#[source] io::Error),

    #[error("Encryption error: {0}")]
    Encrypt(#[source] io::Error),

    #[error("Write error: {0}")]
    Write(#[source] io::Error),

    #[error("Finish error: {0}")]
    Finish(#[source] io::Error),

    #[error("Armor finish error: {0}")]
    ArmorFinish(#[source] io::Error),

    #[error("Invalid UTF-8 armor: {0}")]
    InvalidUtf8Armor(#[source] Utf8Error),

    #[error("Decryption setup error: {0}")]
    DecryptSetup(#[source] VaultDecryptionSetupError),

    #[error("Decryption error: {0}")]
    Decrypt(#[source] age::DecryptError),

    #[error("Read error: {0}")]
    Read(#[source] AgeReadError),

    #[error("{0}")]
    Age(#[from] AgeCryptoError),
}
