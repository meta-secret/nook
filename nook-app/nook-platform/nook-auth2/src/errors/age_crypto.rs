//! Shared age crate encryption/decryption errors (age PQ and scrypt).

use super::{AgeHeaderError, AgeReadError};
use std::{io, str::Utf8Error};
use thiserror::Error;

/// Keep age's potentially large recipient-label sets out of enclosing error
/// values. Boxing this owner preserves the library error as its source.
#[derive(Debug, Error)]
#[error("{0}")]
pub struct AgeEncryptionSetupError(#[source] pub(crate) age::EncryptError);

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(AgeCryptoErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Which age operation failed, without its library message.")]
pub enum AgeCryptoError {
    #[error("Age encryption setup error: {0}")]
    EncryptSetup(#[source] Box<AgeEncryptionSetupError>),

    #[error("Age armor wrap error: {0}")]
    ArmorWrap(#[source] io::Error),

    #[error("Age encryption error: {0}")]
    Encrypt(#[source] io::Error),

    #[error("Age write error: {0}")]
    Write(#[source] io::Error),

    #[error("Age finish error: {0}")]
    Finish(#[source] io::Error),

    #[error("Age armor finish error: {0}")]
    ArmorFinish(#[source] io::Error),

    #[error("Invalid UTF-8 age armor: {0}")]
    InvalidUtf8Armor(#[source] Utf8Error),

    #[error("Age decryption setup error: {0}")]
    DecryptSetup(#[source] AgeHeaderError),

    #[error("Age decryption error: {0}")]
    Decrypt(#[source] age::DecryptError),

    #[error("Age read error: {0}")]
    Read(#[source] AgeReadError),

    #[error("Envelope encryption setup error: {0}")]
    EnvelopeEncryptSetup(#[source] Box<AgeEncryptionSetupError>),

    #[error("Envelope armor wrap error: {0}")]
    EnvelopeArmorWrap(#[source] io::Error),

    #[error("Envelope encryption error: {0}")]
    EnvelopeEncrypt(#[source] io::Error),

    #[error("Envelope write error: {0}")]
    EnvelopeWrite(#[source] io::Error),

    #[error("Envelope finish error: {0}")]
    EnvelopeFinish(#[source] io::Error),

    #[error("Envelope armor finish error: {0}")]
    EnvelopeArmorFinish(#[source] io::Error),

    #[error("Envelope armor is not UTF-8: {0}")]
    EnvelopeInvalidUtf8(#[source] Utf8Error),

    #[error("Envelope decryption setup error: {0}")]
    EnvelopeDecryptSetup(#[source] AgeHeaderError),

    #[error("Envelope decryption error (wrong password?): {0}")]
    EnvelopeDecrypt(#[source] age::DecryptError),

    #[error("Envelope read error: {0}")]
    EnvelopeRead(#[source] AgeReadError),
}

#[cfg(test)]
mod tests {
    use super::{AgeCryptoError, AgeCryptoErrorKind, AgeEncryptionSetupError};
    use age::{EncryptError, Encryptor};
    use std::{error::Error, iter};

    #[test]
    fn encryption_setup_retains_the_age_failure() -> anyhow::Result<()> {
        let Err(error) = Encryptor::with_recipients(iter::empty())
            .map_err(AgeEncryptionSetupError)
            .map_err(Box::new)
            .map_err(AgeCryptoError::EncryptSetup)
        else {
            anyhow::bail!("age accepted an empty recipient list");
        };
        assert_eq!(
            AgeCryptoErrorKind::from(&error),
            AgeCryptoErrorKind::EncryptSetup
        );
        assert!(matches!(
            error
                .source()
                .and_then(Error::source)
                .and_then(|cause| cause.downcast_ref::<EncryptError>()),
            Some(EncryptError::MissingRecipients)
        ));
        Ok(())
    }
}
