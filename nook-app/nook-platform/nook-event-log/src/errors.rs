//! Signed vault event-log errors.

use crate::canonical::EventId;
use nook_auth2::{AuthKeyId, ValidationError};
use thiserror::Error;

use crate::event::VaultEventSchemaVersion;
use crate::identity_control::IdentityEventSchemaVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum EpochCheckpointIssue {
    #[error("checkpoint does not directly commit its key epoch")]
    UncommittedEpoch,
    #[error("checkpoint key epoch must equal its direct parent id")]
    EpochParentMismatch,
    #[error("checkpoint must be the event's sole operation")]
    MultipleOperations,
    #[error("checkpoint must have exactly one direct parent")]
    ParentCount,
    #[error("checkpoint parent must be one security rotation trigger")]
    ParentNotRotation,
    #[error("multiple concurrent epoch checkpoints remain")]
    ConcurrentCheckpoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum EpochCheckpointField {
    RotatedMetaRecords,
}

pub type EventResult<T> = Result<T, EventError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(EventErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why an event-log operation failed, without its identifiers.")]
pub enum EventError {
    #[error("invalid or incomplete Automerge manifest change")]
    InvalidManifestChange,

    #[error("unable to project the signed replacement history")]
    ConflictProjectionFailed,

    #[error("event manifest does not contain a complete admitted history")]
    IncompleteEventManifest,

    #[error("distinct secret versions reuse a secret id")]
    ConflictingSecretVersion,

    #[error("local event {event_id} was quarantined: {reason}")]
    LocalAppendQuarantined {
        event_id: EventId,
        reason: crate::EventQuarantineReason,
    },

    #[error(
        "vault {store_id} sits in more than one identity folder; sync stopped before choosing one"
    )]
    VaultFiledTwice { store_id: String },

    #[error(transparent)]
    Validation(#[from] ValidationError),

    #[error("event id must start with sha256u: (got {raw:?})")]
    EventIdMissingPrefix { raw: String },

    #[error("event id digest must be 43 base64url chars (got {hex:?})")]
    EventIdInvalidDigest { hex: String },

    #[error("failed to serialize JSON")]
    JsonSerialize(#[from] serde_json::Error),

    #[error("failed to serialize event body")]
    EventBodySerialize(#[source] serde_json::Error),

    #[error("failed to serialize event")]
    EventSerialize(String),

    #[error("failed to parse stored event: {0}")]
    ParseStoredEvent(String),

    #[error("failed to parse remote event: {0}")]
    ParseRemoteEvent(String),

    #[error("signature must start with ed25519: (got {raw:?})")]
    SignatureMissingPrefix { raw: String },

    #[error("invalid signature hex")]
    SignatureInvalidHex(#[from] hex::FromHexError),

    #[error("ed25519 signature must be 64 bytes")]
    SignatureWrongLength,

    #[error("event signature verification failed")]
    SignatureVerificationFailed,

    #[error("current event schema requires actor_signing_public_key")]
    MissingActorSigningPublicKey,

    #[error("actor signing public key must be 32 bytes")]
    ActorSigningPublicKeyWrongLength,

    #[error("invalid actor signing public key")]
    ActorSigningPublicKeyInvalid,

    #[error(
        "event actor_id {actor_id} does not match signing public key digest {signing_key_actor_id}"
    )]
    ActorSigningKeyMismatch {
        actor_id: String,
        signing_key_actor_id: String,
    },

    #[error("event actor {actor_id} was not authorized in causal history")]
    UnauthorizedActor { actor_id: AuthKeyId },

    #[error("unsupported event schema version {version}")]
    UnsupportedSchemaVersion { version: VaultEventSchemaVersion },

    #[error("current epoch checkpoint must include {field}")]
    MissingEpochCheckpointReplacement { field: EpochCheckpointField },

    #[error("invalid current epoch checkpoint: {reason}")]
    InvalidEpochCheckpointStructure { reason: EpochCheckpointIssue },

    #[error("event store_id does not match vault (expected {expected}, got {actual})")]
    EventStoreIdMismatch { expected: String, actual: String },

    #[error("non-genesis events must declare parents")]
    MissingEventParents,

    #[error("event graph contains multiple independent genesis roots")]
    MultipleGenesisRoots,

    #[error("remote event id mismatch at {event_id}")]
    RemoteEventIdMismatch { event_id: String },

    #[error("failed to generate signing seed: {0}")]
    SigningSeedGeneration(String),

    #[error("signing seed must be 32 bytes")]
    SigningSeedWrongLength,

    #[error("invalid auth key id: {0}")]
    AuthKeyId(String),

    #[error("event graph contains a cycle")]
    GraphCycle,

    #[error("failed to advance topological sort")]
    TopologicalSortStalled,

    #[error("missing event {event_id} during projection")]
    MissingEvent { event_id: String },

    #[error("event store_id mismatch during projection")]
    ProjectionStoreMismatch,

    #[error("projection changed across replays")]
    ProjectionReplayMismatch,

    #[error("outbox entry missing")]
    MissingOutboxEntry,

    #[error("genesis event bytes missing")]
    MissingGenesisBytes,

    #[error("unsupported identity event schema version {version}")]
    UnsupportedIdentitySchemaVersion { version: IdentityEventSchemaVersion },

    #[error("invalid identity control event: {0}")]
    IdentityControlInvalid(String),

    #[error("identity approval must wrap the DEK of vault {store_id}")]
    IdentityApprovalIncomplete { store_id: String },
}
