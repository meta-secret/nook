//! The message a failure shows and the record a host logs for it.
//!
//! A failure that names what to fix shows its own message: a refusal, a
//! rejected input, a sign-in or browser step, a provider draft gap, or a
//! provider answer whose status means a credential to renew. Any other
//! failure shows the message of the operation it stopped, and a flow shows
//! the message of the step that failed.

use std::borrow::Cow;
use std::fmt;

use nook_i18n::{CatalogApplication, SupportedAppLocale, TranslationKey, TranslationLookup};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tsify::Tsify;

use super::{InviteRefusal, NookFailure, Refusal};

/// A key the bundled catalog holds a message at.
#[derive(Clone, Debug, PartialEq, Eq, Tsify)]
#[tsify(type = "string")]
pub struct MessageKey(Cow<'static, str>);

impl MessageKey {
    /// The key of a built-in message.
    #[must_use]
    pub fn of(key: impl TranslationKey) -> Self {
        Self(Cow::Borrowed(key.as_str()))
    }

    /// Admit a key a host names, such as its operation's failure message.
    pub fn parse(key: &str) -> Result<Self, UnknownMessageKey> {
        match CatalogApplication::Full.lookup(SupportedAppLocale::English, key) {
            TranslationLookup::Found(_) => Ok(Self(Cow::Owned(key.to_owned()))),
            TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
                Err(UnknownMessageKey)
            }
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(key) = self;
        key
    }
}

impl Serialize for MessageKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for MessageKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        Self::parse(&key).map_err(D::Error::custom)
    }
}

/// The catalog holds no message at a key a host named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the translation catalog holds no message at this key")]
pub struct UnknownMessageKey;

/// Which message a failure shows.
pub(super) enum FailureMessage {
    /// Its own message names what to fix.
    Own(MessageKey),
    /// The message of the operation it stopped.
    Operation,
}

/// A failure, the message it shows, and the record a host logs: enum
/// variants, statuses, and catalog keys only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureReport {
    pub message_key: MessageKey,
    pub failure: NookFailure,
}

/// A host's request for the report of one failure of its operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureReportRequest {
    pub failure: NookFailure,
    /// The message of the operation the failure stopped.
    pub operation: MessageKey,
}

impl FailureReportRequest {
    #[must_use]
    pub fn report(self) -> FailureReport {
        self.failure.report(self.operation)
    }
}

/// Whether an invite can still be redeemed after a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum InviteContinuation {
    /// The invite expired or was used: only a new link helps.
    Ends,
    /// The same invite may be tried again.
    Retryable,
}

impl NookFailure {
    /// The message this failure shows, given the message of the operation
    /// it stopped, and the record a host logs.
    #[must_use]
    pub fn report(self, operation: MessageKey) -> FailureReport {
        let message_key = match self.message() {
            FailureMessage::Own(key) => key,
            FailureMessage::Operation => operation,
        };
        FailureReport {
            message_key,
            failure: self,
        }
    }

    fn message(&self) -> FailureMessage {
        match self {
            Self::Provider(failure) => failure.message(),
            Self::Refusal(refusal) => refusal.message(),
            Self::Validation(kind) => FailureMessage::Own(MessageKey::of(kind.translation_key())),
            Self::Engine(failure) => failure.message(),
            Self::Draft(gap) => FailureMessage::Own(MessageKey::of(gap.translation_key())),
            Self::Browser(failure) => failure.message(),
            Self::SignIn(failure) => failure.message(),
            Self::Flow(flow) => flow.source().message(),
            Self::LocalStore(_)
            | Self::Crypto(_)
            | Self::Format(_)
            | Self::Vault(_)
            | Self::Foreign(_) => FailureMessage::Operation,
        }
    }

    /// Whether the invite a failed join redeemed can be tried again.
    #[must_use]
    pub fn invite_continuation(&self) -> InviteContinuation {
        match self {
            Self::Refusal(Refusal::Invite(refusal)) => refusal.continuation(),
            Self::Flow(flow) => flow.source().invite_continuation(),
            Self::Refusal(
                Refusal::VaultFolderHoldsAnotherVault
                | Refusal::SentinelCeremonyRequired
                | Refusal::DeviceProtectionAuthorizationRequired
                | Refusal::PasswordImport(_)
                | Refusal::ProtonPassImport(_)
                | Refusal::Passkey(_),
            )
            | Self::Provider(_)
            | Self::Validation(_)
            | Self::LocalStore(_)
            | Self::Crypto(_)
            | Self::Format(_)
            | Self::Vault(_)
            | Self::Engine(_)
            | Self::Draft(_)
            | Self::Browser(_)
            | Self::SignIn(_)
            | Self::Foreign(_) => InviteContinuation::Retryable,
        }
    }
}

impl InviteRefusal {
    const fn continuation(self) -> InviteContinuation {
        match self {
            Self::Expired | Self::AlreadyUsed => InviteContinuation::Ends,
            Self::KeyringNotVisible
            | Self::NotPublished
            | Self::NotAccepted
            | Self::InstallationRemoved
            | Self::KeyInUse => InviteContinuation::Retryable,
        }
    }
}

impl fmt::Display for MessageKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use http::StatusCode;
    use nook_i18n::keys;
    use strum::IntoEnumIterator;

    use super::*;
    use crate::{
        BrowserFailure, DriveRequest, EngineFailure, EnginePrecondition, FlowFailure,
        ForeignErrorClass, ForeignThrow, GitHubRequest, ICloudRequest, InviteGrant,
        InviteJoinFailure, InviteJoinStep, LocalStoreFailure, ProviderAnswer, ProviderDraftGap,
        ProviderFailure, ProviderFailureCause, ProviderJoinStep, ProviderRequest,
        ProviderSwitchBack, ProviderSyncFailure, ProviderSyncOrigin, S3Request, SignInFailure,
        StorageMode, TokenSource, TransportFailure, ValidationKind,
    };

    fn answered(request: ProviderRequest, status: StatusCode) -> NookFailure {
        NookFailure::Provider(ProviderFailure {
            request,
            cause: ProviderFailureCause::Answered(ProviderAnswer::from(status)),
        })
    }

    /// Every string a JSON value holds, at any depth.
    fn json_strings(value: &serde_json::Value) -> Vec<String> {
        match value {
            serde_json::Value::String(text) => vec![text.clone()],
            serde_json::Value::Array(items) => items.iter().flat_map(json_strings).collect(),
            serde_json::Value::Object(fields) => fields.values().flat_map(json_strings).collect(),
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
                Vec::new()
            }
        }
    }
    /// An invite redeemed with a saved Drive token that Drive rejected.
    fn saved_drive_token_rejected() -> NookFailure {
        NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
            grant: InviteGrant::SharedSignIn {
                provider: StorageMode::GoogleDrive,
                token: TokenSource::SavedProvider,
            },
            step: InviteJoinStep::Provider(ProviderJoinStep::TokenValidation),
            switch_back: ProviderSwitchBack::Restored,
            source: Box::new(answered(
                ProviderRequest::GoogleDrive(DriveRequest::About),
                StatusCode::UNAUTHORIZED,
            )),
        }))
    }

    #[test]
    fn a_provider_answer_names_the_credential_to_renew() {
        let operation = MessageKey::of(keys::ProviderSetupKey::S3ListFailed);
        let own = |key: &str| key.to_owned();
        for (failure, shown) in [
            (
                answered(
                    ProviderRequest::GoogleDrive(DriveRequest::EventList),
                    StatusCode::UNAUTHORIZED,
                ),
                own(keys::AuthStorageKey::GoogleDriveSignInExpired.as_str()),
            ),
            (
                answered(
                    ProviderRequest::GitHub(GitHubRequest::FileRead),
                    StatusCode::UNAUTHORIZED,
                ),
                own(keys::AuthStorageKey::GithubTokenRejected.as_str()),
            ),
            (
                answered(
                    ProviderRequest::S3(S3Request::ObjectWrite),
                    StatusCode::FORBIDDEN,
                ),
                own(keys::ErrorsKey::S3KeyAccessDenied.as_str()),
            ),
            // The same statuses elsewhere say nothing a person can fix.
            (
                answered(
                    ProviderRequest::GoogleDrive(DriveRequest::EventList),
                    StatusCode::FORBIDDEN,
                ),
                own(operation.as_str()),
            ),
            (
                answered(
                    ProviderRequest::GitHub(GitHubRequest::RepositoryCheck),
                    StatusCode::NOT_FOUND,
                ),
                own(operation.as_str()),
            ),
            (
                answered(
                    ProviderRequest::S3(S3Request::ObjectRead),
                    StatusCode::UNAUTHORIZED,
                ),
                own(operation.as_str()),
            ),
            (
                answered(
                    ProviderRequest::ICloud(ICloudRequest::RecordSave),
                    StatusCode::UNAUTHORIZED,
                ),
                own(operation.as_str()),
            ),
            (
                NookFailure::Provider(ProviderFailure {
                    request: ProviderRequest::GoogleDrive(DriveRequest::About),
                    cause: ProviderFailureCause::Transport(TransportFailure::Connect),
                }),
                own(operation.as_str()),
            ),
        ] {
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.message_key.as_str(), shown, "{failure:?}");
            assert_eq!(report.failure, failure);
        }
    }

    #[test]
    fn refusals_inputs_and_host_steps_show_what_to_fix() {
        let operation = MessageKey::of(keys::ProviderSetupKey::S3ListFailed);
        let own = |key: &str| key.to_owned();
        for (failure, shown) in [
            (
                NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse)),
                own(keys::ErrorsKey::IdentityJoinPasskeyInUse.as_str()),
            ),
            (
                NookFailure::Refusal(Refusal::Invite(InviteRefusal::Expired)),
                own(keys::JoinKey::InviteExpired.as_str()),
            ),
            (
                NookFailure::Refusal(Refusal::VaultFolderHoldsAnotherVault),
                own(keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str()),
            ),
            (
                NookFailure::Refusal(Refusal::DeviceProtectionAuthorizationRequired),
                own(keys::ErrorsKey::DeviceProtectionAuthorizationRequired.as_str()),
            ),
            (
                NookFailure::Validation(ValidationKind::GithubPatEmpty),
                own(keys::ErrorsKey::ValidationGithubPatEmpty.as_str()),
            ),
            (
                NookFailure::Draft(ProviderDraftGap::S3Key),
                own(keys::ErrorsKey::ValidationS3AccessKeyIdRequired.as_str()),
            ),
            (
                NookFailure::Browser(BrowserFailure::GenerationChanged),
                own(keys::ErrorsKey::ValidationLocalDataChangedInAnotherTab.as_str()),
            ),
            (
                NookFailure::SignIn(SignInFailure::GoogleScopeDenied),
                own(keys::ProviderSetupKey::GoogleScopeDenied.as_str()),
            ),
            (
                NookFailure::Engine(EngineFailure::Trapped),
                own(keys::ErrorsKey::EngineUnavailable.as_str()),
            ),
            (
                NookFailure::Engine(EngineFailure::Busy),
                own(operation.as_str()),
            ),
            (
                NookFailure::LocalStore(LocalStoreFailure::Write),
                own(operation.as_str()),
            ),
            (
                NookFailure::Foreign(ForeignThrow {
                    class: ForeignErrorClass::TypeError,
                }),
                own(operation.as_str()),
            ),
        ] {
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.message_key.as_str(), shown, "{failure:?}");
            assert_eq!(report.failure, failure);
        }
    }

    /// The message each engine failure shows, one arm per variant.
    fn engine_message(failure: EngineFailure, operation: &MessageKey) -> MessageKey {
        match failure {
            EngineFailure::Trapped => MessageKey::of(keys::ErrorsKey::EngineUnavailable),
            EngineFailure::Precondition(EnginePrecondition::ManagerUninitialized) => {
                MessageKey::of(keys::ErrorsKey::ManagerUninitialized)
            }
            EngineFailure::Busy
            | EngineFailure::Input
            | EngineFailure::Output
            | EngineFailure::FailureUndecodable
            | EngineFailure::Precondition(
                EnginePrecondition::VaultStoreUninitialized
                | EnginePrecondition::VaultEventLogRequired
                | EnginePrecondition::JoinRequestNotFound
                | EnginePrecondition::ProtectedIdentityMissing
                | EnginePrecondition::NotKeyringMember
                | EnginePrecondition::IdentityLogMissing
                | EnginePrecondition::RecoveryApprovalRejected,
            ) => operation.clone(),
        }
    }

    #[test]
    fn only_a_trapped_or_unstarted_engine_shows_its_own_message() {
        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
        let unit_failures = [
            EngineFailure::Busy,
            EngineFailure::Trapped,
            EngineFailure::Input,
            EngineFailure::Output,
            EngineFailure::FailureUndecodable,
        ];
        for failure in unit_failures
            .into_iter()
            .chain(EnginePrecondition::iter().map(EngineFailure::Precondition))
        {
            assert_eq!(
                NookFailure::Engine(failure)
                    .report(operation.clone())
                    .message_key,
                engine_message(failure, &operation),
                "{failure:?}"
            );
        }
    }

    #[test]
    fn a_flow_shows_the_message_of_the_step_that_failed() {
        let operation = MessageKey::of(keys::JoinKey::InviteNotAccepted);
        let report = saved_drive_token_rejected().report(operation.clone());
        assert_eq!(
            report.message_key,
            MessageKey::of(keys::AuthStorageKey::GoogleDriveSignInExpired)
        );

        // A sync flow over a failure without its own message shows the
        // operation's, and a failed switch-back never replaces the source.
        let sync = NookFailure::Flow(FlowFailure::ProviderSync(ProviderSyncFailure {
            provider: StorageMode::S3,
            origin: ProviderSyncOrigin::Periodic,
            source: Box::new(NookFailure::LocalStore(LocalStoreFailure::Commit)),
        }));
        assert_eq!(sync.report(operation.clone()).message_key, operation);
        let switch_back_failed = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
            grant: InviteGrant::ProviderKey {
                provider: StorageMode::Github,
            },
            step: InviteJoinStep::InvitationBinding,
            switch_back: ProviderSwitchBack::Failed(Box::new(NookFailure::LocalStore(
                LocalStoreFailure::Write,
            ))),
            source: Box::new(NookFailure::Refusal(Refusal::Invite(
                InviteRefusal::KeyInUse,
            ))),
        }));
        assert_eq!(
            switch_back_failed.report(operation).message_key,
            MessageKey::of(keys::ErrorsKey::IdentityJoinPasskeyInUse)
        );
    }

    #[test]
    fn only_an_expired_or_used_invite_ends_the_invite() {
        for (refusal, continuation) in [
            (InviteRefusal::Expired, InviteContinuation::Ends),
            (InviteRefusal::AlreadyUsed, InviteContinuation::Ends),
            (
                InviteRefusal::KeyringNotVisible,
                InviteContinuation::Retryable,
            ),
            (InviteRefusal::NotPublished, InviteContinuation::Retryable),
            (InviteRefusal::NotAccepted, InviteContinuation::Retryable),
            (
                InviteRefusal::InstallationRemoved,
                InviteContinuation::Retryable,
            ),
            (InviteRefusal::KeyInUse, InviteContinuation::Retryable),
        ] {
            let refused = NookFailure::Refusal(Refusal::Invite(refusal));
            assert_eq!(refused.invite_continuation(), continuation, "{refusal:?}");
            let joined = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
                grant: InviteGrant::Undecided,
                step: InviteJoinStep::InviteFollow,
                switch_back: ProviderSwitchBack::NotRequired,
                source: Box::new(refused),
            }));
            assert_eq!(joined.invite_continuation(), continuation, "{refusal:?}");
        }
        assert_eq!(
            saved_drive_token_rejected().invite_continuation(),
            InviteContinuation::Retryable
        );
    }

    #[test]
    fn a_failure_round_trips_through_its_wire_form() -> anyhow::Result<()> {
        for failure in [
            saved_drive_token_rejected(),
            NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
                grant: InviteGrant::Undecided,
                step: InviteJoinStep::PayloadDecryption,
                switch_back: ProviderSwitchBack::Failed(Box::new(NookFailure::Engine(
                    EngineFailure::Busy,
                ))),
                source: Box::new(NookFailure::Validation(ValidationKind::S3BucketInvalid)),
            })),
            NookFailure::Refusal(Refusal::PasswordImport(
                crate::PasswordManagerImportError::CostTooHigh,
            )),
            NookFailure::Engine(EngineFailure::Precondition(
                crate::EnginePrecondition::ManagerUninitialized,
            )),
            NookFailure::Draft(ProviderDraftGap::OAuthSignIn),
            NookFailure::Foreign(ForeignThrow {
                class: ForeignErrorClass::NonError,
            }),
        ] {
            let wire = serde_json::to_string(&failure)?;
            assert_eq!(
                serde_json::from_str::<NookFailure>(&wire)?,
                failure,
                "{wire}"
            );
        }
        Ok(())
    }

    #[test]
    fn the_invite_log_record_holds_only_variants_statuses_and_keys() -> anyhow::Result<()> {
        let report =
            saved_drive_token_rejected().report(MessageKey::of(keys::JoinKey::InviteNotAccepted));
        let logged = serde_json::to_value(&report)?;
        assert_eq!(
            logged,
            serde_json::json!({
                "messageKey": keys::AuthStorageKey::GoogleDriveSignInExpired.as_str(),
                "failure": {
                    "kind": "flow",
                    "detail": {
                        "kind": "inviteJoin",
                        "detail": {
                            "grant": {
                                "kind": "sharedSignIn",
                                "detail": {"provider": "googleDrive", "token": "savedProvider"},
                            },
                            "step": {"kind": "provider", "detail": "tokenValidation"},
                            "switchBack": {"kind": "restored"},
                            "source": {
                                "kind": "provider",
                                "detail": {
                                    "request": {"kind": "googleDrive", "detail": "about"},
                                    "cause": {
                                        "kind": "answered",
                                        "detail": {"status": 401, "meaning": "unauthorized"},
                                    },
                                },
                            },
                        },
                    },
                },
            })
        );

        // Every string in the record is the message key or a variant name.
        let message_key = report.message_key.as_str();
        for text in json_strings(&logged) {
            assert!(
                text == message_key || text.chars().all(|letter| letter.is_ascii_alphanumeric()),
                "free string in the log record: {text}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_host_names_only_operation_messages_the_catalog_holds() -> anyhow::Result<()> {
        assert_eq!(
            MessageKey::parse(keys::JoinKey::InviteNotAccepted.as_str()),
            Ok(MessageKey::of(keys::JoinKey::InviteNotAccepted))
        );
        for unknown in ["", "join", "join.no_such_message", "Drive error: 401"] {
            assert_eq!(
                MessageKey::parse(unknown),
                Err(UnknownMessageKey),
                "{unknown}"
            );
        }
        let request: FailureReportRequest = serde_json::from_value(serde_json::json!({
            "failure": {"kind": "engine", "detail": {"kind": "busy"}},
            "operation": keys::AuthStorageKey::SyncFailed.as_str(),
        }))?;
        assert_eq!(
            request.report().message_key,
            MessageKey::of(keys::AuthStorageKey::SyncFailed)
        );
        assert!(
            serde_json::from_value::<FailureReportRequest>(serde_json::json!({
                "failure": {"kind": "engine", "detail": {"kind": "busy"}},
                "operation": "operation.unknown",
            }))
            .is_err()
        );
        Ok(())
    }
}
