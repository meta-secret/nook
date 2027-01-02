//! Event-log errors become vault failures.

use super::super::{NookFailure, VaultFailure};
use crate::{EventError, EventErrorKind};

impl From<&EventError> for NookFailure {
    fn from(error: &EventError) -> Self {
        match error {
            EventError::Validation(inner) => Self::from(inner),
            EventError::InvalidManifestChange(_)
            | EventError::ConflictProjectionFailed(_)
            | EventError::IncompleteEventManifest
            | EventError::ConflictingSecretVersion
            | EventError::LocalAppendQuarantined { .. }
            | EventError::VaultFiledTwice { .. }
            | EventError::EventIdMissingPrefix
            | EventError::EventIdInvalidDigest { .. }
            | EventError::JsonSerialize(_)
            | EventError::EventBodySerialize(_)
            | EventError::EventSerialize(_)
            | EventError::ParseStoredEvent(_)
            | EventError::ParseRemoteEvent(_)
            | EventError::SignatureMissingPrefix
            | EventError::SignatureInvalidHex(_)
            | EventError::SignatureWrongLength(_)
            | EventError::SignatureVerificationFailed(_)
            | EventError::MissingActorSigningPublicKey
            | EventError::ActorSigningPublicKeyWrongLength(_)
            | EventError::ActorSigningPublicKeyInvalid(_)
            | EventError::ActorSigningKeyMismatch { .. }
            | EventError::UnauthorizedActor { .. }
            | EventError::UnsupportedSchemaVersion { .. }
            | EventError::InvalidEpochCheckpointStructure { .. }
            | EventError::EventStoreIdMismatch { .. }
            | EventError::MissingEventParents
            | EventError::MultipleGenesisRoots
            | EventError::RemoteEventIdMismatch { .. }
            | EventError::SigningSeedGeneration(_)
            | EventError::SigningSeedWrongLength
            | EventError::AuthKeyId(_)
            | EventError::GraphCycle(_)
            | EventError::TopologicalSortStalled(_)
            | EventError::MissingEvent { .. }
            | EventError::ProjectionStoreMismatch
            | EventError::ProjectionReplayMismatch
            | EventError::MissingOutboxEntry
            | EventError::MissingGenesisBytes
            | EventError::UnsupportedKeyringSchemaVersion { .. }
            | EventError::KeyringControlInvalid(_)
            | EventError::KeyringApprovalIncomplete { .. } => {
                Self::Vault(VaultFailure::Event(EventErrorKind::from(error)))
            }
        }
    }
}
