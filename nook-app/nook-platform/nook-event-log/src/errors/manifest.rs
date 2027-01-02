//! Manifest and replacement-document failures keep safe library causes.
//! Automerge diagnostics that embed document contents stop at this boundary.

use super::{Base64EncodingError, HexEncodingError};
use automerge::{AutomergeError, ParseChangeHashError, PatchLogMismatch};
use nook_auth2::ValidationError;
use std::{fmt, num::TryFromIntError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DocumentError {
    #[non_exhaustive]
    #[error("document operation failed")]
    Operation(#[source] Box<AutomergeError>),
    #[error("missing change dependency")]
    MissingDependency,
    #[error("duplicate actor sequence")]
    DuplicateSequence,
    #[error("duplicate author")]
    DuplicateAuthor,
    #[error("duplicate actor")]
    DuplicateActor,
    #[error("invalid actor identifier")]
    ActorId,
    #[error("invalid change hash bytes")]
    ChangeHash,
    #[error("invalid hash")]
    InvalidHash,
    #[error("invalid object identifier")]
    ObjectId,
    #[error("invalid object identifier format")]
    ObjectIdFormat,
    #[error("invalid cursor")]
    Cursor,
    #[error("invalid value type")]
    ValueType,
    #[error("invalid document")]
    Load,
    #[error("invalid change")]
    LoadChange,
    #[error("missing document hash")]
    MissingHash,
    #[error("unable to hydrate document")]
    Hydration,
    #[error("document encoding failed")]
    Encoding,
    #[error("invalid document bundle")]
    Unbundle,
}

impl From<AutomergeError> for DocumentError {
    fn from(error: AutomergeError) -> Self {
        match error {
            AutomergeError::ChangeGraph(_) => Self::MissingDependency,
            AutomergeError::DuplicateSeqNumber(..) => Self::DuplicateSequence,
            AutomergeError::DuplicateAuthor(..) => Self::DuplicateAuthor,
            AutomergeError::DuplicateActorId(_) => Self::DuplicateActor,
            AutomergeError::InvalidActorId(_) => Self::ActorId,
            AutomergeError::InvalidChangeHashBytes(_) => Self::ChangeHash,
            AutomergeError::InvalidHash(_) => Self::InvalidHash,
            AutomergeError::InvalidObjId(_) => Self::ObjectId,
            AutomergeError::InvalidObjIdFormat(_) => Self::ObjectIdFormat,
            AutomergeError::InvalidCursor(_) => Self::Cursor,
            AutomergeError::InvalidValueType { .. } => Self::ValueType,
            AutomergeError::Load(_) => Self::Load,
            AutomergeError::LoadChangeError(_) => Self::LoadChange,
            AutomergeError::MissingHash(_) => Self::MissingHash,
            AutomergeError::HydrateError(_) => Self::Hydration,
            AutomergeError::EncodingError(_) => Self::Encoding,
            AutomergeError::Unbundle(_) => Self::Unbundle,
            AutomergeError::Deflate(_)
            | AutomergeError::Fail
            | AutomergeError::InvalidActorIndex(_)
            | AutomergeError::InvalidCharacter(_)
            | AutomergeError::InvalidIndex(_)
            | AutomergeError::InvalidOp(_)
            | AutomergeError::InvalidSeq(_)
            | AutomergeError::InvalidCursorOp
            | AutomergeError::InvalidCursorFormat
            | AutomergeError::MissingCounter
            | AutomergeError::MissingDeps
            | AutomergeError::NonChangeCompressed
            | AutomergeError::NotAnObject
            | AutomergeError::PatchLogMismatch(_) => Self::Operation(Box::new(error)),
        }
    }
}

#[derive(Debug, Error)]
pub enum ConflictProjectionError {
    #[error("unable to start the replacement transaction")]
    Transaction(#[source] PatchLogMismatch),
    #[error("unable to update the replacement register")]
    Write(#[source] DocumentError),
    #[error("unable to read the replacement register")]
    Read(#[source] DocumentError),
    #[error("a replacement did not produce a change")]
    MissingChange,
    #[error("the register refers to an unknown version")]
    UnknownVersion,
}

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("invalid manifest digest")]
    Digest(#[source] ValidationError),
    #[error("noncanonical manifest digest")]
    DigestSpelling,
    #[error("invalid manifest change hash")]
    ChangeHashEncoding(#[source] HexEncodingError),
    #[non_exhaustive]
    #[error("invalid manifest change hash length")]
    ChangeHashLength(#[source] ParseChangeHashError),
    #[error("unable to encode manifest identity")]
    Format(#[source] fmt::Error),
    #[error("manifest count out of range")]
    Count(#[source] TryFromIntError),
    #[error("unable to read the document")]
    Read(#[source] DocumentError),
    #[error("unable to apply manifest changes")]
    Apply(#[source] DocumentError),
    #[error("unable to load a manifest checkpoint")]
    Load(#[source] DocumentError),
    #[error("invalid checkpoint encoding")]
    Encoding(#[source] Base64EncodingError),
    #[error("manifest sequence out of range")]
    Sequence,
    #[error("incorrect manifest placement")]
    Placement,
    #[error("invalid change dependencies or actor claims")]
    Change,
    #[error("inconsistent document heads")]
    Heads,
    #[error("noncanonical manifest event key")]
    EventKey,
    #[error("no admitted inventory")]
    Uninitialized,
    #[error("inventory does not match the confirmed target")]
    Confirmation,
    #[error("inventory exceeds the maximum change count")]
    ChangeLimit,
    #[error("partition exceeds the maximum actor count")]
    ActorLimit,
    #[error("invalid checkpoint scope or size")]
    Checkpoint,
    #[error("duplicate partition")]
    DuplicatePartition,
    #[error("invalid partition size")]
    PartitionSize,
    #[error("invalid partition checksum or document length")]
    PartitionChecksum,
    #[error("inconsistent partition statistics")]
    Statistics,
    #[error("invalid partition history")]
    History,
    #[error("invalid partition entry")]
    Entry,
    #[error("inconsistent partition actors")]
    Actors,
}

impl From<ParseChangeHashError> for ManifestError {
    fn from(error: ParseChangeHashError) -> Self {
        match error {
            ParseChangeHashError::HexDecode(cause) => Self::ChangeHashEncoding(cause.into()),
            ParseChangeHashError::IncorrectLength { .. } => Self::ChangeHashLength(error),
        }
    }
}
