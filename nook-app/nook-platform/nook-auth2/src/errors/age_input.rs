//! Only retain age reader errors that cannot report a rejected armor byte.
use super::ProtectionFieldError;
use age::DecryptError;
use age::armor::ArmoredReadError;
use std::io;
use std::str::Utf8Error;
use thiserror::Error;

enum ArmorFailure {
    Encoding(ProtectionFieldError),
    Other,
}
impl From<&io::Error> for ArmorFailure {
    fn from(error: &io::Error) -> Self {
        match error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<ArmoredReadError>())
        {
            Some(ArmoredReadError::Base64(error)) => Self::Encoding(error.clone().into()),
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Error)]
pub enum AgeReadError {
    #[error("{0}")]
    #[non_exhaustive]
    Stream(#[source] io::Error),
    #[error("Invalid age armor encoding.")]
    Encoding(#[source] ProtectionFieldError),
    #[error("{0}")]
    Text(#[from] Utf8Error),
}

impl From<io::Error> for AgeReadError {
    fn from(error: io::Error) -> Self {
        if let ArmorFailure::Encoding(reason) = ArmorFailure::from(&error) {
            return Self::Encoding(reason);
        }
        Self::Stream(error)
    }
}

#[derive(Debug, Error)]
pub enum AgeHeaderError {
    #[error("{0}")]
    #[non_exhaustive]
    Header(#[source] DecryptError),
    #[error("Invalid age armor encoding.")]
    Encoding(#[source] ProtectionFieldError),
}

impl From<DecryptError> for AgeHeaderError {
    fn from(error: DecryptError) -> Self {
        if let DecryptError::Io(cause) = &error
            && let ArmorFailure::Encoding(reason) = ArmorFailure::from(cause)
        {
            return Self::Encoding(reason);
        }
        Self::Header(error)
    }
}
