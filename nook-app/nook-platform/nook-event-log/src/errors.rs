//! Signed vault event-log errors.

use std::fmt;

use crate::canonical::EventId;
use nook_auth2::{AuthKeyId, StoreId, ValidationError};
use thiserror::Error;

use crate::event::VaultEventSchemaVersion;
use crate::keyring_control::KeyringEventSchemaVersion;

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

pub type EventResult<T> = Result<T, EventError>;

#[derive(Error, strum::EnumDiscriminants)]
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
        "vault {store_id} sits in more than one keyring folder; sync stopped before choosing one"
    )]
    VaultFiledTwice { store_id: String },

    #[error(transparent)]
    Validation(#[from] ValidationError),

    #[error("event id must start with sha256u:")]
    EventIdMissingPrefix { raw: String },

    #[error("event id digest must be 43 base64url chars")]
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

    #[error("signature must start with ed25519:")]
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

    #[error("invalid current epoch checkpoint: {reason}")]
    InvalidEpochCheckpointStructure { reason: EpochCheckpointIssue },

    #[error("event store_id does not match vault (expected {expected}, got {actual})")]
    EventStoreIdMismatch { expected: String, actual: String },

    #[error("non-genesis events must declare parents")]
    MissingEventParents,

    #[error("event graph contains multiple independent genesis roots")]
    MultipleGenesisRoots,

    #[error("remote event id mismatch at {event_id}")]
    RemoteEventIdMismatch { event_id: EventId },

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
    MissingEvent { event_id: EventId },

    #[error("event store_id mismatch during projection")]
    ProjectionStoreMismatch,

    #[error("projection changed across replays")]
    ProjectionReplayMismatch,

    #[error("outbox entry missing")]
    MissingOutboxEntry,

    #[error("genesis event bytes missing")]
    MissingGenesisBytes,

    #[error("unsupported keyring event schema version {version}")]
    #[strum_discriminants(serde(rename = "unsupportedIdentitySchemaVersion"))]
    UnsupportedKeyringSchemaVersion { version: KeyringEventSchemaVersion },

    #[error("invalid keyring control event: {0}")]
    #[strum_discriminants(serde(rename = "identityControlInvalid"))]
    KeyringControlInvalid(String),

    #[error("keyring approval must wrap the DEK of vault {store_id}")]
    #[strum_discriminants(serde(rename = "identityApprovalIncomplete"))]
    KeyringApprovalIncomplete { store_id: StoreId },
}

impl fmt::Debug for EventError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Raw inputs remain available to callers matching the typed error.
        // Nested diagnostics must not render untrusted field contents.
        fmt::Debug::fmt(&EventErrorKind::from(self), formatter)
    }
}

impl From<serde_yaml::Error> for EventError {
    // Serde errors may quote an entire untrusted YAML scalar. Keep its
    // location so the offending record can be diagnosed without its content.
    fn from(error: serde_yaml::Error) -> Self {
        let message = match error.location() {
            Some(location) => format!(
                "YAML parse failed at line {}, column {}",
                location.line(),
                location.column()
            ),
            None => "YAML parse failed".to_owned(),
        };
        Self::ParseStoredEvent(message)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Ed25519Signature, EventId, EventStorageBytes, KeyringEvent, VaultEvent};

    #[test]
    fn keyring_errors_keep_the_public_wire_codes() -> serde_json::Result<()> {
        use super::EventErrorKind;
        for (kind, code) in [
            (
                EventErrorKind::UnsupportedKeyringSchemaVersion,
                "unsupportedIdentitySchemaVersion",
            ),
            (
                EventErrorKind::KeyringControlInvalid,
                "identityControlInvalid",
            ),
            (
                EventErrorKind::KeyringApprovalIncomplete,
                "identityApprovalIncomplete",
            ),
        ] {
            assert_eq!(serde_json::to_string(&kind)?, format!(r#""{code}""#));
        }
        Ok(())
    }

    #[test]
    fn stored_yaml_rejections_keep_only_the_location() -> anyhow::Result<()> {
        let Err(rejected) = serde_yaml::from_str::<u64>("private-test-marker") else {
            anyhow::bail!("an integer field admitted a text marker");
        };
        let Some(location) = rejected.location() else {
            anyhow::bail!("a scalar type mismatch must have a source position");
        };
        let super::EventError::ParseStoredEvent(message) = super::EventError::from(rejected) else {
            anyhow::bail!("a YAML error lost its storage category");
        };
        assert_eq!(
            message,
            format!(
                "YAML parse failed at line {}, column {}",
                location.line(),
                location.column()
            )
        );
        Ok(())
    }

    #[test]
    fn rejected_input_is_absent_from_user_and_debug_diagnostics() -> anyhow::Result<()> {
        let marker = "private-input-marker";
        let bytes = EventStorageBytes::from(marker.as_bytes().to_vec());
        for rejected in [
            EventId::parse(marker).map(drop),
            Ed25519Signature::try_from(marker.to_owned()).map(drop),
            KeyringEvent::parse_storage_bytes(&bytes).map(drop),
            VaultEvent::parse_event_storage_bytes(&bytes).map(drop),
            VaultEvent::parse_remote_event_storage_bytes(&bytes).map(drop),
        ] {
            let Err(error) = rejected else {
                anyhow::bail!("invalid record was accepted");
            };
            assert!(!error.to_string().contains(marker));
            assert!(!format!("{error:?}").contains(marker));
        }
        Ok(())
    }
}
