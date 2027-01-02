//! Typed errors for the vault stack.

mod database;
mod failure;
mod session;
mod vault_epoch;
mod vault_format;
mod vault_sync;

pub use crate::secrets::secret_payload::{
    SecretPayloadError, SecretPayloadErrorKind, SecretPayloadResult, SeedPhraseError,
};
pub use database::{DatabaseError, DatabaseErrorKind, DatabaseResult};
pub(crate) use failure::RejectedS3Status;
pub use failure::{
    AnswerDefect, AppProtectionFailure, BrowserFailure, CryptoFailure, DriveRequest, EngineFailure,
    EnginePrecondition, FailureReport, FailureReportRequest, FlowFailure, ForeignErrorClass,
    ForeignThrow, FormatFailure, GitHubRequest, ICloudRequest, InviteContinuation, InviteGrant,
    InviteJoinFailure, InviteJoinStep, InviteRefusal, LocalStoreFailure, MessageKey, NookFailure,
    PasskeyRefusal, ProtocolViolation, ProtonPassImportRefusal, ProviderAnswer,
    ProviderAnswerMismatch, ProviderFailure, ProviderFailureCause, ProviderJoinStep,
    ProviderRequest, ProviderSwitchBack, ProviderSyncFailure, ProviderSyncOrigin, Refusal,
    S3Request, SignInFailure, StatusMeaning, TokenSource, TransportFailure, UnknownMessageKey,
    VaultFailure,
};
pub use failure::{GitHubRepositoryOutcome, ICloudViolation, VaultRecoveryErrorKind};
pub use failure::{PasskeyAction, PasskeyDisposition, PasskeyFailureReport, PasskeyFailureRequest};
pub use nook_auth2::{
    AgeCryptoError, AgeCryptoErrorKind, DeviceKeyProtectionError, DeviceKeyProtectionErrorKind,
    DeviceKeyProtectionField, EncodedDeviceKeyProtectionField, EnrollmentError,
    EnrollmentErrorKind, EnrollmentField, MultiDeviceError, MultiDeviceErrorKind,
    MultiDeviceResult, PasswordError, PasswordErrorKind, PasswordResult, RecoveryPassphraseError,
    RecoveryPassphraseErrorKind, ValidationError, ValidationKind, ValidationResult,
    VaultCryptoError, VaultCryptoErrorKind,
};
pub use nook_auth2::{
    DeviceIdentityError, DeviceKeyDecryptionError, DeviceKeyDerivationError, DeviceKeyRandomError,
    EnrollmentRandomError, JsonFailure, JsonInputError, ProtectionFieldError, SigningSeedError,
    SymmetricKeyError,
};
pub use nook_event_log::{EventError, EventErrorKind, EventResult, KeyringControlError};
pub use session::{
    SearchCatalogError, SearchCatalogSerializationError, SessionError, SessionErrorKind,
    SessionResult,
};
pub use vault_epoch::{VaultEpochError, VaultEpochErrorKind, VaultEpochResult};
pub use vault_format::{
    VaultFormatError, VaultFormatErrorKind, VaultFormatResult, VaultRecordError,
    VaultRecordFailure, VaultRecordValidationError, VaultYamlError,
};
pub use vault_sync::{VaultSyncError, VaultSyncErrorKind};

use thiserror::Error;

pub type VaultResult<T> = Result<T, VaultError>;

/// Authenticated history can fail before the device's membership is established.
#[derive(Debug, Error)]
pub enum VaultHistoryError {
    #[error("Invalid device identity: {0}")]
    Roster(#[source] EventError),
    #[error("Invalid device identity: {0}")]
    Order(#[source] EventError),
    #[error("Invalid device identity: Missing event {0} in graph.")]
    MissingEvent(crate::EventId),
    #[error(
        "Invalid device identity: Vault reconciliation requires a complete, consistent signed history."
    )]
    SignedHistory(#[source] EventError),
    #[error("Invalid member id.")]
    SigningActor(#[source] EventError),
}

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("{0}")]
    History(#[from] VaultHistoryError),

    #[error("{0}")]
    Event(#[from] EventError),

    #[error("{0}")]
    Enrollment(#[from] EnrollmentError),

    #[error("{0}")]
    Validation(#[from] ValidationError),

    #[error("{0}")]
    ProviderValidation(#[from] crate::ProviderValidationError),

    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),

    #[error("{0}")]
    VaultFormat(#[from] VaultFormatError),

    #[error("{0}")]
    SecretPayload(#[from] SecretPayloadError),

    #[error("{0}")]
    Password(#[from] PasswordError),

    #[error("{0}")]
    MultiDevice(#[from] MultiDeviceError),

    #[error("{0}")]
    Database(#[from] DatabaseError),

    #[error("{0}")]
    Session(#[from] SessionError),

    #[error("{0}")]
    VaultSync(#[from] VaultSyncError),

    #[error("{0}")]
    VaultEpoch(#[from] VaultEpochError),

    #[error("{0}")]
    Age(#[from] AgeCryptoError),

    #[error("{0}")]
    RecoveryPassphrase(#[from] RecoveryPassphraseError),
}
