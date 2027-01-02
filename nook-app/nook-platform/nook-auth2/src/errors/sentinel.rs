//! Causes of Sentinel transport, signature and share validation failures.

use super::{JsonInputError, ProtectionFieldError};
use ed25519_dalek::SignatureError;
use hex::FromHexError;
use std::{array::TryFromSliceError, io, num::TryFromIntError, str::Utf8Error};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CompressedPayloadError {
    #[error("Failed to write the compressed payload.")]
    Write(#[source] io::Error),
    #[error("Failed to finish the compressed payload.")]
    Finish(#[source] io::Error),
    #[error("Failed to inflate the compressed payload.")]
    Inflate(#[source] flate2::DecompressError),
    #[error("Invalid or oversized compressed stream.")]
    Framing,
    #[error("Invalid compressed JSON.")]
    Json(#[from] JsonInputError),
}

#[derive(Debug, Error)]
pub enum SentinelPayloadError {
    #[error("Invalid Sentinel payload contents.")]
    Invalid,
    #[error("Invalid Sentinel payload size.")]
    Size,
    #[error("Invalid Sentinel JSON.")]
    Json(#[from] JsonInputError),
    #[error("Invalid Sentinel payload encoding.")]
    Base64(#[source] ProtectionFieldError),
    #[error("Invalid Sentinel text.")]
    Text(#[source] Utf8Error),
    #[error("Failed to write the Sentinel payload.")]
    Write(#[source] io::Error),
    #[error("Failed to finish the Sentinel payload.")]
    Finish(#[source] io::Error),
    #[error("Failed to read the Sentinel payload.")]
    Read(#[source] io::Error),
    #[error("Failed to compress or decompress the Sentinel payload.")]
    Compression(#[source] CompressedPayloadError),
    #[error("Failed to serialize the Sentinel payload.")]
    Serialize(#[source] serde_json::Error),
}

#[derive(Debug, Error)]
pub enum SentinelShareError {
    #[error("Invalid Sentinel share.")]
    Invalid,
    #[error("Unknown share word.")]
    UnknownWord,
    #[error("Invalid share index.")]
    Index(#[source] TryFromIntError),
    #[error("Invalid recovered secret length.")]
    Length(#[source] TryFromSliceError),
    #[error("Failed to derive the secrets key.")]
    SecretsKey(#[source] hkdf::InvalidLength),
    #[error("Failed to derive the members key.")]
    MembersKey(#[source] hkdf::InvalidLength),
}

#[derive(Debug, Error)]
pub enum SentinelThresholdError {
    #[error("Invalid Sentinel threshold.")]
    Policy,
    #[error("Invalid participant count.")]
    Count(#[source] TryFromIntError),
}

#[derive(Debug, Error)]
pub enum SentinelHexError {
    #[non_exhaustive]
    #[error("Invalid hex length.")]
    Length(#[source] FromHexError),
    #[error("Invalid hex digit.")]
    InvalidDigit,
}

impl From<FromHexError> for SentinelHexError {
    fn from(error: FromHexError) -> Self {
        match error {
            FromHexError::InvalidHexCharacter { .. } => Self::InvalidDigit,
            FromHexError::OddLength | FromHexError::InvalidStringLength => Self::Length(error),
        }
    }
}

#[derive(Debug, Error)]
pub enum SentinelSignatureError {
    #[error("Unexpected Sentinel signer.")]
    Issuer,
    #[error("Invalid public key encoding.")]
    PublicKeyEncoding(#[source] SentinelHexError),
    #[error("Invalid signature encoding.")]
    SignatureEncoding(#[source] SentinelHexError),
    #[error("Invalid public key.")]
    PublicKey(#[source] SignatureError),
    #[error("Invalid signature.")]
    Verification(#[source] SignatureError),
}
