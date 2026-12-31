//! One typed failure model for every operation the vault engine and its
//! hosts run.
//!
//! A [`NookFailure`] says exactly why an operation failed with enum variants,
//! HTTP statuses, and catalog keys only. It never holds a token, an email, a
//! file id, a repository name, a path, a response body, or display text, so
//! a host may log all of it. Rust picks the message a failure shows through
//! [`NookFailure::report`]; hosts never classify a failure by its text.
//!
//! Every type here crosses the WASM boundary with one serde convention:
//! enums carrying data are adjacently tagged (`kind`, `detail`), unit enums
//! are plain strings, and fields are camelCase.

mod browser;
mod derivation;
mod flow;
mod local;
mod passkey;
mod provider;
mod refusal;
mod report;

pub use browser::{BrowserFailure, ForeignErrorClass, ForeignThrow, SignInFailure};
pub use flow::{
    FlowFailure, InviteGrant, InviteJoinFailure, InviteJoinStep, ProviderJoinStep,
    ProviderSwitchBack, ProviderSyncFailure, ProviderSyncOrigin, TokenSource,
};
pub use local::{
    AppProtectionFailure, CryptoFailure, EngineFailure, EnginePrecondition, FormatFailure,
    LocalStoreFailure, VaultFailure,
};
pub use passkey::{PasskeyAction, PasskeyDisposition, PasskeyFailureReport, PasskeyFailureRequest};
pub use provider::ICloudViolation;
pub(crate) use provider::RejectedS3Status;
pub use provider::{
    AnswerDefect, DriveRequest, GitHubRequest, ICloudRequest, ProtocolViolation, ProviderAnswer,
    ProviderAnswerMismatch, ProviderFailure, ProviderFailureCause, ProviderRequest, S3Request,
    StatusMeaning, TransportFailure,
};
pub use refusal::{InviteRefusal, PasskeyRefusal, ProtonPassImportRefusal, Refusal};
pub use report::{
    FailureReport, FailureReportRequest, GitHubRepositoryOutcome, InviteContinuation, MessageKey,
    UnknownMessageKey, VaultRecoveryErrorKind,
};

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::{ProviderDraftGap, ValidationKind};

/// Why one operation failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum NookFailure {
    /// A storage provider request failed.
    Provider(ProviderFailure),
    /// The operation was refused for a reason the person can act on.
    Refusal(Refusal),
    /// An input was rejected; its catalog message names what to fix.
    Validation(ValidationKind),
    /// The browser's local database failed.
    LocalStore(LocalStoreFailure),
    /// Encrypting, decrypting, or protecting key material failed.
    Crypto(CryptoFailure),
    /// A value could not be encoded or decoded.
    Format(FormatFailure),
    /// A vault, keyring, or event-log rule stopped the operation.
    Vault(VaultFailure),
    /// The vault engine itself could not run the operation.
    Engine(EngineFailure),
    /// A provider draft lacks what it needs to connect.
    Draft(ProviderDraftGap),
    /// A browser-side step the app runs itself failed.
    Browser(BrowserFailure),
    /// A provider sign-in did not complete.
    SignIn(SignInFailure),
    /// A step of a multi-step flow failed; the flow keeps the step's failure.
    Flow(FlowFailure),
    /// Something the app does not own threw.
    Foreign(ForeignThrow),
}
