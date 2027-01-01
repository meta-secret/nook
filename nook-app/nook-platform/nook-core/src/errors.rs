//! Typed errors for the vault stack.

mod database;
mod failure;
mod session;
mod vault_epoch;
mod vault_format;
mod vault_sync;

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
    RecoveryPassphraseErrorKind, SecretPayloadError, SecretPayloadErrorKind, SecretPayloadResult,
    ValidationError, ValidationKind, ValidationResult, VaultCryptoError, VaultCryptoErrorKind,
};
pub use nook_auth2::{
    DeviceIdentityError, DeviceKeyDecryptionError, DeviceKeyDerivationError, DeviceKeyRandomError,
    EnrollmentRandomError, ProtectionFieldError, SigningSeedError, SymmetricKeyError,
};
pub use nook_event_log::{EventError, EventErrorKind, EventResult};
pub use session::{SessionError, SessionErrorKind, SessionResult};
pub use vault_epoch::{VaultEpochError, VaultEpochErrorKind, VaultEpochResult};
pub use vault_format::{VaultFormatError, VaultFormatErrorKind, VaultFormatResult};
pub use vault_sync::{VaultSyncError, VaultSyncErrorKind};

use thiserror::Error;

pub type VaultResult<T> = Result<T, VaultError>;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error(transparent)]
    Event(#[from] EventError),

    #[error(transparent)]
    Enrollment(#[from] EnrollmentError),

    #[error(transparent)]
    Validation(#[from] ValidationError),

    #[error(transparent)]
    VaultCrypto(#[from] VaultCryptoError),

    #[error(transparent)]
    VaultFormat(#[from] VaultFormatError),

    #[error(transparent)]
    SecretPayload(#[from] SecretPayloadError),

    #[error(transparent)]
    Password(#[from] PasswordError),

    #[error(transparent)]
    MultiDevice(#[from] MultiDeviceError),

    #[error(transparent)]
    Database(#[from] DatabaseError),

    #[error(transparent)]
    Session(#[from] SessionError),

    #[error(transparent)]
    VaultSync(#[from] VaultSyncError),

    #[error(transparent)]
    VaultEpoch(#[from] VaultEpochError),

    #[error(transparent)]
    Age(#[from] AgeCryptoError),

    #[error(transparent)]
    RecoveryPassphrase(#[from] RecoveryPassphraseError),
}
