//! Recovery sealing preserves library causes without retaining malformed keys.
use super::{
    AgeEncryptionSetupError, AgeHeaderError, AgeReadError, DeviceIdentityError, JsonInputError,
};
use std::{io, str::Utf8Error};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RecoverySealError {
    #[error("{0}")]
    Serialize(#[source] serde_json::Error),
    #[error("{0}")]
    EncryptSetup(#[source] Box<AgeEncryptionSetupError>),
    #[error("{0}")]
    Write(#[source] io::Error),
    #[error("{0}")]
    Text(#[source] Utf8Error),
    #[error("{0}")]
    Header(#[source] AgeHeaderError),
    #[error("{0}")]
    Decrypt(#[source] age::DecryptError),
    #[error("{0}")]
    Read(#[source] AgeReadError),
    #[error("invalid recovery key payload")]
    Payload(#[source] JsonInputError),
    #[error("Invalid device identity: {0}")]
    Identity(#[source] DeviceIdentityError),
    #[error("the sealed keys are not this recovery passphrase's")]
    MemberMismatch,
}
