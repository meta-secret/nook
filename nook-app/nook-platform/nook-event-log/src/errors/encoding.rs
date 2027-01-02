//! Input-bearing codecs expose only safe failure facts.
use base64::DecodeError;
use ed25519_dalek::SignatureError;
use hex::FromHexError;
use std::array::TryFromSliceError;
use std::str::Utf8Error;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ActorKeyError {
    #[error("signer does not match the event actor")]
    SignerMismatch,
    #[error("could not decode the signing public key")]
    Decode(#[source] SignatureError),
}

#[derive(Debug, Error)]
pub enum HexEncodingError {
    #[error("invalid hexadecimal character")]
    InvalidCharacter,
    #[non_exhaustive]
    #[error("invalid hexadecimal length")]
    Length(#[source] FromHexError),
}

impl From<FromHexError> for HexEncodingError {
    fn from(error: FromHexError) -> Self {
        match error {
            FromHexError::InvalidHexCharacter { .. } => Self::InvalidCharacter,
            FromHexError::InvalidStringLength | FromHexError::OddLength => Self::Length(error),
        }
    }
}

#[derive(Debug, Error)]
pub enum Base64EncodingError {
    #[error("invalid base64 character")]
    InvalidCharacter,
    #[error("noncanonical base64 trailing bits")]
    TrailingBits,
    #[non_exhaustive]
    #[error("invalid base64 length or padding")]
    Structure(#[source] DecodeError),
}

impl From<DecodeError> for Base64EncodingError {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::InvalidByte(..) => Self::InvalidCharacter,
            DecodeError::InvalidLastSymbol { .. } => Self::TrailingBits,
            DecodeError::InvalidLength(_) | DecodeError::InvalidPadding => Self::Structure(error),
        }
    }
}

#[derive(Debug, Error)]
pub enum EventDigestError {
    #[error("incorrect encoded digest length")]
    EncodedLength,
    #[error("incorrect decoded digest length")]
    DecodedLength(#[source] TryFromSliceError),
    #[error("invalid digest encoding")]
    Encoding(#[from] Base64EncodingError),
}

#[derive(Debug, Error)]
pub enum EventStorageError {
    #[error("YAML parse failed at line {}, column {}", .0.line(), .0.column())]
    YamlAt(serde_yaml::Location),
    #[error("YAML parse failed")]
    Yaml,
    #[error("keyring event bytes are not UTF-8: {0}")]
    KeyringText(#[source] Utf8Error),
    #[error("event storage bytes are not UTF-8: {0}")]
    VaultText(#[source] Utf8Error),
    #[error("expected a text version and a data mapping")]
    VersionEnvelope,
    #[error("expected a signed body mapping")]
    SignedBody,
    #[error("invalid evidence state")]
    EvidenceState,
    #[error("missing keyring signature")]
    MissingSignature,
    #[error("expected a single keyring event revision")]
    Revision,
    #[error("stored event address mismatch")]
    AddressMismatch,
}
