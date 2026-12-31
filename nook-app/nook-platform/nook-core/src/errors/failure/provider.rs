//! Why one storage provider request failed: which request, and what its
//! answer, or the lack of one, was.

use http::StatusCode;
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::report::{FailureMessage, MessageKey};

/// One failed provider request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderFailure {
    pub request: ProviderRequest,
    pub cause: ProviderFailureCause,
}

impl From<ProviderFailure> for FailureMessage {
    /// Name a rejected credential or an unverifiable Drive event without
    /// exposing any of the response body.
    fn from(failure: ProviderFailure) -> Self {
        match failure.cause {
            ProviderFailureCause::Answered(answer) => {
                failure.request.answer_message(answer.meaning)
            }
            ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape)
            | ProviderFailureCause::Protocol(
                ProtocolViolation::UnexpectedEvent | ProtocolViolation::EventContentDiverged,
            ) if failure.request == ProviderRequest::GoogleDrive(DriveRequest::EventRead) => {
                Self::Own(MessageKey::from(
                    keys::ProviderSetupKey::GoogleEventUnverified,
                ))
            }
            ProviderFailureCause::Signing(_)
            | ProviderFailureCause::Transport(_)
            | ProviderFailureCause::MalformedAnswer(_)
            | ProviderFailureCause::Protocol(_) => Self::Operation,
        }
    }
}

/// The provider and the request site that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify, derive_more::From)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ProviderRequest {
    GoogleDrive(DriveRequest),
    GitHub(GitHubRequest),
    ICloud(ICloudRequest),
    S3(S3Request),
}

impl ProviderRequest {
    fn answer_message(self, meaning: StatusMeaning) -> FailureMessage {
        match self {
            Self::GoogleDrive(_) => match meaning {
                StatusMeaning::Unauthorized => FailureMessage::Own(MessageKey::from(
                    keys::AuthStorageKey::GoogleDriveSignInExpired,
                )),
                StatusMeaning::Informational
                | StatusMeaning::UnexpectedSuccess
                | StatusMeaning::Redirection
                | StatusMeaning::Forbidden
                | StatusMeaning::NotFound
                | StatusMeaning::Conflict
                | StatusMeaning::PreconditionFailed
                | StatusMeaning::RateLimited
                | StatusMeaning::ClientError
                | StatusMeaning::ServerError
                | StatusMeaning::NonStandard => FailureMessage::Operation,
            },
            Self::GitHub(_) => match meaning {
                StatusMeaning::Unauthorized => {
                    FailureMessage::Own(MessageKey::from(keys::AuthStorageKey::GithubTokenRejected))
                }
                StatusMeaning::Informational
                | StatusMeaning::UnexpectedSuccess
                | StatusMeaning::Redirection
                | StatusMeaning::Forbidden
                | StatusMeaning::NotFound
                | StatusMeaning::Conflict
                | StatusMeaning::PreconditionFailed
                | StatusMeaning::RateLimited
                | StatusMeaning::ClientError
                | StatusMeaning::ServerError
                | StatusMeaning::NonStandard => FailureMessage::Operation,
            },
            // Every S3 `403` is this key's failure, whatever its body says:
            // a refused, unknown, or mis-signed key alike.
            Self::S3(_) => match meaning {
                StatusMeaning::Forbidden => {
                    FailureMessage::Own(MessageKey::from(keys::ErrorsKey::S3KeyAccessDenied))
                }
                StatusMeaning::Informational
                | StatusMeaning::UnexpectedSuccess
                | StatusMeaning::Redirection
                | StatusMeaning::Unauthorized
                | StatusMeaning::NotFound
                | StatusMeaning::Conflict
                | StatusMeaning::PreconditionFailed
                | StatusMeaning::RateLimited
                | StatusMeaning::ClientError
                | StatusMeaning::ServerError
                | StatusMeaning::NonStandard => FailureMessage::Operation,
            },
            Self::ICloud(_) => FailureMessage::Operation,
        }
    }
}

/// One Google Drive request site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum DriveRequest {
    About,
    AccountIdentity,
    VaultFolderList,
    VaultFolderCreate,
    PermissionList,
    PermissionCreate,
    PermissionDelete,
    NamespaceLookup,
    NamespaceCreate,
    NamespaceDelete,
    EventList,
    EventRead,
    EventCreate,
    ChangesStartToken,
    ChangesList,
}

/// One GitHub request site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum GitHubRequest {
    ClientSetup,
    AuthenticatedUser,
    RepositoryCheck,
    RepositoryCreate,
    DirectoryList,
    DefaultBranch,
    BlobRead,
    CommitRead,
    TreeCreate,
    CommitCreate,
    ReferenceUpdate,
    ReferenceRead,
    FileRead,
    FileWrite,
    FileDelete,
    TreeRead,
    CommitCompare,
}

/// One iCloud (`CloudKit`) request site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ICloudRequest {
    AuthenticationCheck,
    ZoneLookup,
    RecordQuery,
    RecordLookup,
    RecordSave,
    RecordDelete,
    ChangesFetch,
}

/// One S3 request site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum S3Request {
    PlacementRead,
    PlacementWrite,
    ObjectRead,
    ObjectWrite,
    ObjectDelete,
    ObjectList,
    HeadPublish,
    HeadRead,
    SegmentRead,
    SegmentWrite,
    WakeProbe,
}

/// What a failed request got back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ProviderFailureCause {
    /// A local signing failure prevented a request from being sent.
    Signing(crate::S3SigningError),
    /// The provider answered with a status the request did not expect.
    Answered(ProviderAnswer),
    /// The request never got an answer.
    Transport(TransportFailure),
    /// A successful answer whose body is not what the request returns.
    MalformedAnswer(AnswerDefect),
    /// A well-formed answer that breaks the sync protocol.
    Protocol(ProtocolViolation),
}

/// One HTTP status a provider answered with, and what it means. Only
/// [`ProviderAnswer::from`] a status builds one, so its meaning always
/// matches its status, and a decoded answer whose meaning does not is
/// rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "ProviderAnswerWire", into = "ProviderAnswerWire")]
#[tsify(type = "{ status: number; meaning: StatusMeaning }")]
pub struct ProviderAnswer {
    status: StatusCode,
    meaning: StatusMeaning,
}

impl ProviderAnswer {
    #[must_use]
    pub const fn status(self) -> StatusCode {
        self.status
    }

    #[must_use]
    pub const fn meaning(self) -> StatusMeaning {
        self.meaning
    }
}

impl From<StatusCode> for ProviderAnswer {
    fn from(status: StatusCode) -> Self {
        Self {
            status,
            meaning: StatusMeaning::from(status),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProviderAnswerWire {
    status: u16,
    meaning: StatusMeaning,
}

impl From<ProviderAnswer> for ProviderAnswerWire {
    fn from(answer: ProviderAnswer) -> Self {
        Self {
            status: answer.status.as_u16(),
            meaning: answer.meaning,
        }
    }
}

/// Why a decoded provider answer was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderAnswerMismatch {
    /// The number is no HTTP status.
    #[error("provider answer status is not an HTTP status")]
    InvalidStatus,
    /// The meaning is not what the status means.
    #[error("provider answer meaning does not match its status")]
    MeaningMismatch,
}

impl TryFrom<ProviderAnswerWire> for ProviderAnswer {
    type Error = ProviderAnswerMismatch;

    fn try_from(wire: ProviderAnswerWire) -> Result<Self, Self::Error> {
        let answer = StatusCode::from_u16(wire.status)
            .map(Self::from)
            .map_err(|_| ProviderAnswerMismatch::InvalidStatus)?;
        if wire.meaning == answer.meaning {
            Ok(answer)
        } else {
            Err(ProviderAnswerMismatch::MeaningMismatch)
        }
    }
}

/// What an HTTP status a request did not expect means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum StatusMeaning {
    /// `1xx`.
    Informational,
    /// A `2xx` the request did not expect.
    UnexpectedSuccess,
    /// `3xx`.
    Redirection,
    /// `401`: the provider rejected the credentials.
    Unauthorized,
    /// `403`: the provider refused the operation.
    Forbidden,
    /// `404`: the provider has no such file, folder, or repository.
    NotFound,
    /// `409`.
    Conflict,
    /// `412`.
    PreconditionFailed,
    /// `429`: the provider throttled requests.
    RateLimited,
    /// Any other `4xx`.
    ClientError,
    /// `5xx`: the provider failed on its side.
    ServerError,
    /// A status above `599`.
    NonStandard,
}

/// The one status table: what each HTTP answer a provider gave means.
impl From<StatusCode> for StatusMeaning {
    fn from(status: StatusCode) -> Self {
        match status.as_u16() {
            100..=199 => Self::Informational,
            200..=299 => Self::UnexpectedSuccess,
            300..=399 => Self::Redirection,
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 => Self::NotFound,
            409 => Self::Conflict,
            412 => Self::PreconditionFailed,
            429 => Self::RateLimited,
            400..=499 => Self::ClientError,
            500..=599 => Self::ServerError,
            // `StatusCode` holds only 100 to 999.
            0..=99 | 600..=u16::MAX => Self::NonStandard,
        }
    }
}

/// Why a request never got an answer, one variant per transport error kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum TransportFailure {
    /// The request could not be built.
    Builder,
    /// No connection to the provider was made.
    Connect,
    /// The request timed out.
    Timeout,
    /// Sending the request failed.
    Request,
    /// The redirect policy stopped the request.
    Redirect,
    /// The response body could not be received.
    Body,
    /// The response body could not be decoded.
    Decode,
    /// The connection upgrade failed.
    Upgrade,
}

/// What is wrong with a successful answer's body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum AnswerDefect {
    /// The body could not be read.
    Unreadable,
    /// The body is not UTF-8 text.
    NotUtf8,
    /// The body is not the shape the request returns.
    UnexpectedShape,
}

/// A `CloudKit` response that violates the requested operation's contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ICloudViolation {
    ChangeTokenExpired,
    ZoneNotFound,
    AccessDenied,
    RequestRefused,
    CursorDidNotAdvance,
    ZoneMismatch,
    EventLocationMismatch,
    EventIdMismatch,
    RecordNameMismatch,
    InvalidShareScope,
}

/// A well-formed answer that breaks the sync protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    content = "detail",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ProtocolViolation {
    ICloud(ICloudViolation),
    ICloudResponse {
        answer: ProviderAnswer,
        violation: ICloudViolation,
    },
    TransferBudgetExceeded,
    BranchUpdateRefused,
    InvalidTarget,
    AmbiguousNamespace,
    MissingNamespace,
    IncompleteListing,
    InvalidContinuation,
    InvalidCheckpoint,
    MissingEvent,
    UnexpectedEvent,
    DuplicateId,
    InvalidAccount,
    InvalidPermission,
    InvalidRepository,
    /// A publisher manifest changed concurrently.
    ManifestConflict,
    /// A publisher manifest regressed.
    ManifestRollback,
    /// A manifest operation did not finish in time.
    ManifestHeadTimeout,
    /// Different bytes sit at an event's content address: corruption.
    EventContentDiverged,
    /// A write found an event's key taken, but reading it found nothing.
    EventConflictUnresolved,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_status_table_names_what_each_answer_means() -> anyhow::Result<()> {
        for (status, meaning) in [
            (100, StatusMeaning::Informational),
            (204, StatusMeaning::UnexpectedSuccess),
            (304, StatusMeaning::Redirection),
            (400, StatusMeaning::ClientError),
            (401, StatusMeaning::Unauthorized),
            (403, StatusMeaning::Forbidden),
            (404, StatusMeaning::NotFound),
            (409, StatusMeaning::Conflict),
            (412, StatusMeaning::PreconditionFailed),
            (418, StatusMeaning::ClientError),
            (429, StatusMeaning::RateLimited),
            (500, StatusMeaning::ServerError),
            (503, StatusMeaning::ServerError),
            (599, StatusMeaning::ServerError),
            (600, StatusMeaning::NonStandard),
            (999, StatusMeaning::NonStandard),
        ] {
            let answer = ProviderAnswer::from(StatusCode::from_u16(status)?);
            assert_eq!(answer.meaning(), meaning, "{status}");
            assert_eq!(answer.status().as_u16(), status);
        }
        Ok(())
    }

    #[test]
    fn a_decoded_answer_keeps_its_status_and_rejects_another_meaning() -> anyhow::Result<()> {
        let answer = ProviderAnswer::from(StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            serde_json::from_value::<ProviderAnswer>(serde_json::to_value(answer)?)?,
            answer
        );
        assert_eq!(
            serde_json::to_value(answer)?,
            serde_json::json!({"status": 429, "meaning": "rateLimited"})
        );
        for rejected in [
            serde_json::json!({"status": 401, "meaning": "forbidden"}),
            serde_json::json!({"status": 42, "meaning": "nonStandard"}),
            serde_json::json!({"status": 401, "meaning": "unauthorized", "body": "x"}),
        ] {
            assert!(
                serde_json::from_value::<ProviderAnswer>(rejected.clone()).is_err(),
                "{rejected}"
            );
        }
        Ok(())
    }
    #[test]
    fn an_unsigned_request_keeps_the_signing_failure_instead_of_a_transport_error()
    -> anyhow::Result<()> {
        use crate::{
            ProviderFailure, ProviderFailureCause, ProviderRequest, S3Request, S3SigningError,
        };
        for reason in [
            S3SigningError::RequestTimeOutOfRange,
            S3SigningError::Unsignable,
        ] {
            let failure = ProviderFailure {
                request: ProviderRequest::S3(S3Request::ObjectRead),
                cause: ProviderFailureCause::Signing(reason),
            };
            let encoded = serde_json::to_string(&failure)?;
            assert_eq!(serde_json::from_str::<ProviderFailure>(&encoded)?, failure);
        }
        Ok(())
    }
}
