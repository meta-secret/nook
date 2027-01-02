//! Preserve record admission failures without exposing row keys or record contents.

use crate::{
    DeviceAccessProfileDecodeError, EventError, EventErrorKind, JsonInputError,
    KeyringControlError, MultiDeviceError, MultiDeviceErrorKind, ValidationError, VaultFormatError,
};
use std::str::Utf8Error;
use thiserror::Error;

/// Migration diagnostics must omit row keys, event bytes and user-supplied text.
#[derive(Debug, Error)]
pub enum VaultGenerationMigrationError {
    #[error("The source and target have no unique, complete adjacent migration path")]
    InvalidPath,
    #[error("The source generation is missing an object store")]
    MissingStore,
    #[error("The source generation contains duplicate object keys")]
    DuplicateKey,
    #[error("Sync pending edits in the previous release before upgrading")]
    PendingOutbox,
    #[error("A stored record cannot be opened by this release")]
    InvalidRecord,
    #[error("A stored record cannot be opened by this release")]
    Record(#[from] VaultGenerationRecordError),
    #[error("The observed generation differs from the expected image")]
    ImageMismatch,
}

#[derive(Debug, Error)]
pub enum VaultGenerationRecordError {
    #[error("Invalid device access profile")]
    DeviceAccess(#[source] DeviceAccessProfileDecodeError),
    #[error("Invalid stored JSON")]
    Json(#[source] JsonInputError),
    #[error("Cannot serialize stored JSON")]
    Serialize(#[source] serde_json::Error),
    #[error("Invalid stored key or encrypted envelope")]
    Validation(#[source] ValidationError),
    #[error("Invalid stored projection")]
    Projection(#[source] VaultFormatError),
    #[error("Invalid stored keyring")]
    Keyring(#[source] MultiDeviceError),
    #[error("Invalid stored keyring ownership")]
    Ownership(MultiDeviceErrorKind),
    #[error("Invalid stored event")]
    Event(#[source] EventError),
    #[error("Invalid stored event identity")]
    EventIdentity(EventErrorKind),
    #[error("Invalid event text")]
    EventText(#[source] Utf8Error),
}

impl From<serde_json::Error> for VaultGenerationRecordError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.into())
    }
}

impl From<MultiDeviceError> for VaultGenerationRecordError {
    fn from(error: MultiDeviceError) -> Self {
        match error {
            MultiDeviceError::DuplicateAppKeyOwnership { .. }
            | MultiDeviceError::DuplicateVaultOwnership { .. } => Self::Ownership((&error).into()),
            other => Self::Keyring(other),
        }
    }
}

impl From<EventError> for VaultGenerationRecordError {
    fn from(error: EventError) -> Self {
        match error {
            EventError::ActorSigningKeyMismatch { .. }
            | EventError::EventStoreIdMismatch { .. }
            | EventError::KeyringControlInvalid(
                KeyringControlError::AppIdMismatch(_) | KeyringControlError::KeyringMismatch { .. },
            ) => Self::EventIdentity((&error).into()),
            other => Self::Event(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        JsonInputError, VaultGenerationMigrationError, VaultGenerationRecordError,
        VaultGenerationValue,
    };
    use std::error::Error;

    #[test]
    fn malformed_outbox_preserves_the_safe_parser_chain() -> anyhow::Result<()> {
        let value = VaultGenerationValue::Text("[private-token".to_owned());
        let Err(error) = value.validate_outbox_index() else {
            anyhow::bail!("invalid outbox was admitted");
        };
        assert!(matches!(error, VaultGenerationMigrationError::Record(_)));
        let record = error
            .source()
            .and_then(|source| source.downcast_ref::<VaultGenerationRecordError>());
        let json = record
            .and_then(Error::source)
            .and_then(|source| source.downcast_ref::<JsonInputError>());
        let parser = json
            .and_then(Error::source)
            .and_then(|source| source.downcast_ref::<serde_json::Error>());
        assert!(parser.is_some_and(serde_json::Error::is_syntax));
        assert!(!format!("{error:?} {error}").contains("private-token"));
        Ok(())
    }
}
