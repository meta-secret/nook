//! Preserve the precise reason an untrusted archive or source was rejected.
use std::{io, path::PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("{0}: missing type ID or version history")]
    MissingHistory(String),
    #[error("{0}: a version requires a change summary")]
    MissingSummary(String),
    #[error("{0}: version does not name its immediate predecessor")]
    WrongPredecessor(String),
    #[error("{0}: invalid previous descriptor SHA-256")]
    MalformedPredecessorDigest(String),
    #[error("{0}: a retired ID cannot acquire another version")]
    RevivedId(String),
    #[error("{0}: version must strictly increase by SemVer precedence")]
    NonIncreasingVersion(String),
    #[error("{0}: invalid introduction, change or retirement sequence")]
    InvalidChangeOrder(String),
    #[error("{0}: renamedFrom belongs on an addition with a different source ID")]
    InvalidRenameSource(String),
    #[error("{0}: renamedTo belongs on a retirement with a different target ID")]
    InvalidRenameTarget(String),
    #[error("{0}: compiled version differs from the latest declared revision")]
    VersionMismatch(String),
    #[error("{0}: revision digest differs from its complete archived descriptor")]
    RevisionDigestMismatch(String),
    #[error("{0}: invalid Rust type name or noncanonical format membership")]
    InvalidFormatMembership(String),
    #[error("{0}: a retired type needs a tombstone with a null wire descriptor")]
    InvalidTombstone(String),
    #[error("{0}: an active type requires its compiled wire descriptor")]
    MissingDescriptor(String),
    #[error("{0}: unsupported manifest version or no registered types")]
    EmptyRegistry(String),
    #[error("{0}: the proposed history rewrites its trusted prefix")]
    RewrittenPrefix(String),
    #[error("{0}: the proposed history omits a previous object")]
    OmittedObject(String),
    #[error("{0}: a new object must declare an addition")]
    MissingAddition(String),
    #[error("{0}: the declarations rewrite, omit or downgrade an archived revision")]
    RewrittenDeclaration(String),
    #[error("{0}: historical payload differs from its archived writer")]
    HistoricalPayloadMismatch(String),
    #[error("{0}: compiled owner's predecessor digest does not match archived revision")]
    PredecessorDigestMismatch(String),
    #[error("{0}: new intermediate version needs its digest on the successor's source declaration")]
    MissingAttestation(String),
    #[error("{0}: compiled shape or metadata changed without a new revision")]
    UnversionedChange(String),
    #[error("{0}: missing intermediate compiled descriptor; update the registry at each revision")]
    MissingIntermediate(String),
    #[error("{0}: duplicate ID in compiled registry")]
    DuplicateRegistration(String),
    #[error("{0}: type disappeared; declare an explicit retirement or rename")]
    DisappearedObject(String),
    #[error("{0}: unsupported schema or empty object list")]
    UnsupportedSchema(String),
    #[error("{0}: duplicate object ID")]
    DuplicateObject(String),
    #[error("{0}: empty history")]
    EmptyHistory(String),
    #[error("{0}: rename needs a matching retirement on its source")]
    UnmatchedRenameSource(String),
    #[error("{0}: retirement needs a matching added rename target")]
    UnmatchedRenameTarget(String),
    #[error("{0}: cyclic rename lineage")]
    RenameCycle(String),
    #[error("{0}: unknown or noncanonical fields in history")]
    NoncanonicalFields(String),
    #[error("{0}: stale or noncanonical; run update")]
    StaleSnapshot(String),
    #[error("cannot read trusted snapshot {}: {source}", .path.display())]
    ReadPrevious { path: PathBuf, source: io::Error },
    #[error("cannot read snapshot {}: {source}", .path.display())]
    ReadSnapshot { path: PathBuf, source: io::Error },
    #[error("cannot stage snapshot {}: {source}", .path.display())]
    Stage { path: PathBuf, source: io::Error },
    #[error("cannot publish snapshot {}: {source}", .path.display())]
    Publish { path: PathBuf, source: io::Error },
    #[error("cannot encode the registry: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
}
