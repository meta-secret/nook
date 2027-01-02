//! Provider failures keep their safe Rust cause alongside the public operation.
//! The JavaScript projection contains only the established failure vocabulary.
use super::folder::{FolderFailure, FolderOperation, PickerFailure};
use super::store::ProviderStoreError;
use crate::NookError;
use crate::storage::BrowserStoreFailure;
use crate::storage::drive_events::DriveFileIdError;
use gloo_file::FileReadError;
use nook_auth2::Base64Failure;
use nook_core::{
    AnswerDefect, BrowserFailure, CloudCheckpointError, DrivePermissionUrlError, EngineFailure,
    EnginePrecondition, EventError, FormatFailure, ICloudViolation, InvalidGitObjectId,
    LocalStoreFailure, MissingVaultInspection, NookFailure, ProtocolViolation, ProviderAnswer,
    ProviderFailure, ProviderFailureCause, ProviderRequest, S3Request, S3RequestFailure,
    TransportFailure, ValidationError, VaultFailure,
};
use nook_core::{JsonInputError, NamespaceError};
use reqwest::Url;
use std::str::{FromStr, Utf8Error};

#[derive(Debug, thiserror::Error)]
pub enum ProviderOperationError {
    #[error("Provider request {request:?} failed: {:?}", ProviderFailureCause::from(.source))]
    Response {
        request: ProviderRequest,
        #[source]
        source: ResponseError,
    },
    #[error("Provider request {request:?} failed: Answered({answer:?})")]
    RejectedBody {
        request: ProviderRequest,
        answer: ProviderAnswer,
        #[source]
        source: ResponseError,
    },
    #[error("IndexedDB error: {0}")]
    Store(#[source] ProviderStoreError),
    #[error("{cleanup}")]
    Eviction {
        #[source]
        invalid: ProviderStoreError,
        cleanup: Box<NookError>,
    },
    #[error("Cloud inventory changed during publication.")]
    Inventory(#[source] InventoryError),
    #[error("Database error: Cloud history is incomplete or changed location.")]
    History(#[source] HistoryError),
    #[error("Database error: Could not protect cloud checkpoint.")]
    Checkpoint(#[source] CloudCheckpointError),
    #[error("S3 request HeadRead failed: S3 publisher manifest regressed")]
    PublisherPin(#[source] ValidationError),
    #[error("Serialization error: Stored sync providers are unreadable")]
    Snapshot(#[source] JsonInputError),
    #[error("Serialization error: Event YAML must be UTF-8: {0}")]
    DriveEvent(#[source] Utf8Error),
    #[error("Serialization error: Event YAML must be UTF-8")]
    CloudKitEvent(#[source] Utf8Error),
    #[error("Serialization error: {0}")]
    FolderEvent(#[source] Utf8Error),
    #[error("Serialization error: Local folder event encoding failed")]
    FolderContent(#[source] BrowserStoreFailure),
    #[error("Serialization error: Local folder file name encoding failed")]
    FolderName(#[source] BrowserStoreFailure),
    #[error("Engine precondition failed: StateInvariant")]
    Inspection(#[source] MissingVaultInspection),
    #[error("Database error: {operation}: JavaScript error")]
    Folder {
        operation: FolderOperation,
        #[source]
        source: FolderFailure,
    },
    #[error("Browser operation failed: {guidance:?}")]
    Picker {
        guidance: BrowserFailure,
        #[source]
        source: PickerFailure,
        automation_probe: Option<FolderFailure>,
    },
    #[error("Database error: Local folder file read failed: {0}")]
    FileRead(#[source] FolderReadError),
    #[error("Database error: Folder permission was not granted.")]
    Permission(#[source] strum::ParseError),
}

impl From<&ProviderOperationError> for NookFailure {
    fn from(error: &ProviderOperationError) -> Self {
        use ProviderOperationError as Operation;
        match error {
            Operation::Response { request, source } => Self::Provider(ProviderFailure {
                request: *request,
                cause: source.into(),
            }),
            Operation::RejectedBody {
                request, answer, ..
            } => Self::Provider(ProviderFailure {
                request: *request,
                cause: ProviderFailureCause::Answered(*answer),
            }),
            Operation::Store(_) | Operation::Eviction { .. } => {
                Self::LocalStore(LocalStoreFailure::Transaction)
            }
            Operation::Inventory(_) => Self::Vault(VaultFailure::CloudInventoryConflict),
            Operation::Picker { guidance, .. } => Self::Browser(*guidance),
            Operation::Folder { .. }
            | Operation::History(_)
            | Operation::Checkpoint(_)
            | Operation::Inspection(_)
            | Operation::FileRead(_)
            | Operation::Permission(_) => Self::Engine(EngineFailure::Precondition(
                EnginePrecondition::StateInvariant,
            )),
            Operation::PublisherPin(_) => Self::Provider(
                S3RequestFailure::ManifestRollback.provider_failure(S3Request::HeadRead),
            ),
            Operation::DriveEvent(_)
            | Operation::CloudKitEvent(_)
            | Operation::FolderEvent(_)
            | Operation::FolderContent(_)
            | Operation::FolderName(_)
            | Operation::Snapshot(_) => Self::Format(FormatFailure::Serialization),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ResponseError {
    #[error("Unreadable response body: {0:?}")]
    Unreadable(TransportFailure),
    #[error("Invalid response JSON")]
    Json(#[source] JsonInputError),
    #[error("Invalid response encoding")]
    Base64(#[source] Base64Failure),
    #[error("Response is not UTF-8")]
    Text(#[from] Utf8Error),
    #[error("Invalid repository URL")]
    Repository(#[source] <Url as FromStr>::Err),
    #[error("Invalid account")]
    Account(#[source] ValidationError),
    #[error("Invalid permission URL")]
    Permission(#[from] DrivePermissionUrlError),
    #[error("Invalid invitation metadata")]
    Invitation(#[source] serde_json::Error),
    #[error("Invalid share scope")]
    Share(#[source] serde_json::Error),
    #[error("Invalid checkpoint file")]
    Checkpoint(#[from] DriveFileIdError),
    #[error("Invalid event document")]
    Document(#[source] EventError),
    #[error("Invalid Drive upload attestation")]
    Attestation(#[source] EventError),
    #[error("Invalid CloudKit event identity")]
    Identity(#[source] EventError),
    #[error("Invalid CloudKit event namespace")]
    Namespace(#[from] NamespaceError),
    #[error("Event content diverged")]
    Diverged(#[source] EventError),
}

impl From<serde_json::Error> for ResponseError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.into())
    }
}

impl From<base64::DecodeError> for ResponseError {
    fn from(error: base64::DecodeError) -> Self {
        Self::Base64(error.into())
    }
}

impl From<&ResponseError> for ProviderFailureCause {
    fn from(error: &ResponseError) -> Self {
        match error {
            ResponseError::Unreadable(_) => Self::MalformedAnswer(AnswerDefect::Unreadable),
            ResponseError::Json(_) | ResponseError::Base64(_) | ResponseError::Document(_) => {
                Self::MalformedAnswer(AnswerDefect::UnexpectedShape)
            }
            ResponseError::Text(_) => Self::MalformedAnswer(AnswerDefect::NotUtf8),
            ResponseError::Repository(_) => Self::Protocol(ProtocolViolation::InvalidRepository),
            ResponseError::Account(_) => Self::Protocol(ProtocolViolation::InvalidAccount),
            ResponseError::Permission(source) => Self::Protocol(source.into()),
            ResponseError::Invitation(_) => Self::Protocol(ProtocolViolation::InvalidTarget),
            ResponseError::Share(_) => Self::Protocol(ProtocolViolation::ICloud(
                ICloudViolation::InvalidShareScope,
            )),
            ResponseError::Checkpoint(_) => Self::Protocol(ProtocolViolation::InvalidCheckpoint),
            ResponseError::Attestation(_) => Self::Protocol(ProtocolViolation::UnexpectedEvent),
            ResponseError::Identity(_) => {
                Self::Protocol(ProtocolViolation::ICloud(ICloudViolation::EventIdMismatch))
            }
            ResponseError::Namespace(_) => Self::Protocol(ProtocolViolation::ICloud(
                ICloudViolation::EventLocationMismatch,
            )),
            ResponseError::Diverged(_) => Self::Protocol(ProtocolViolation::EventContentDiverged),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("Invalid Git object endpoint")]
    Endpoint(#[source] InvalidGitObjectId),
    #[error("Invalid signed cloud event")]
    Event(#[source] EventError),
    #[error("Cloud history confirmation failed")]
    Confirmation(#[source] EventError),
    #[error("CloudKit checkpoint encoding failed")]
    Encoding(#[source] serde_json::Error),
}

impl From<InventoryError> for NookError {
    fn from(error: InventoryError) -> Self {
        Self::ProviderOperation(ProviderOperationError::Inventory(error))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("Invalid cloud revision")]
    Revision(#[source] ValidationError),
    #[error("Invalid history event")]
    Event(#[source] EventError),
    #[error("Invalid event digest")]
    Digest(#[source] Base64Failure),
    #[error("Cloud revision is not text")]
    RevisionType,
    #[error("Cloud history is not a byte array")]
    HistoryType,
}

impl From<HistoryError> for NookError {
    fn from(error: HistoryError) -> Self {
        Self::ProviderOperation(ProviderOperationError::History(error))
    }
}

/// Only an early abort is free of browser messages that can contain a local path.
#[derive(Debug, thiserror::Error)]
pub enum FolderReadError {
    #[non_exhaustive]
    #[error("FileReader aborted early")]
    Aborted(#[source] FileReadError),
    #[error("FileReader cannot find blob")]
    NotFound,
    #[error("FileReader cannot read contents of blob")]
    NotReadable,
    #[error("FileReader encountered a security exception")]
    Security,
}

impl From<FileReadError> for FolderReadError {
    fn from(error: FileReadError) -> Self {
        match error {
            FileReadError::AbortedEarly => Self::Aborted(error),
            FileReadError::NotFound(_) => Self::NotFound,
            FileReadError::NotReadable(_) => Self::NotReadable,
            FileReadError::Security(_) => Self::Security,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FileReadError, FolderReadError, ProviderOperationError};
    use std::error::Error;

    #[test]
    fn aborted_file_read_preserves_the_original_error() {
        let error = ProviderOperationError::FileRead(FileReadError::AbortedEarly.into());
        assert_eq!(
            error.to_string(),
            "Database error: Local folder file read failed: FileReader aborted early"
        );
        assert!(matches!(
            error
                .source()
                .and_then(Error::source)
                .and_then(|cause| cause.downcast_ref::<FileReadError>()),
            Some(FileReadError::AbortedEarly)
        ));
    }

    #[test]
    fn file_read_errors_discard_browser_messages_containing_paths() {
        let path = "/private/secret-folder/event";
        for (source, diagnostic) in [
            (
                FileReadError::NotFound(path.into()),
                "FileReader cannot find blob",
            ),
            (
                FileReadError::NotReadable(path.into()),
                "FileReader cannot read contents of blob",
            ),
            (
                FileReadError::Security(path.into()),
                "FileReader encountered a security exception",
            ),
        ] {
            let error = FolderReadError::from(source);
            assert_eq!(error.to_string(), diagnostic);
            assert!(!format!("{error:?}").contains(path));
            assert!(error.source().is_none());
        }
    }
}
