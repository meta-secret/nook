//! Password generation errors.

use crate::PasswordCharacterCount;
use thiserror::Error;

pub type PasswordResult<T> = Result<T, PasswordError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(PasswordErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why password generation failed.")]
pub enum PasswordError {
    #[error("Password length must be between {min} and {max}.")]
    LengthOutOfRange {
        min: PasswordCharacterCount,
        max: PasswordCharacterCount,
    },

    #[error("Select at least one character set.")]
    NoCharacterSet,

    #[error("Failed to generate random bytes: {0}")]
    RandomBytes(#[from] getrandom::Error),
}
