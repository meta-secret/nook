#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! The message a failure shows and the record a host logs for it.
//!
//! A failure that names what to fix shows its own message: a refusal, a
//! rejected input, a sign-in or browser step, a provider draft gap, or a
//! provider answer whose status means a credential to renew. Any other
//! failure shows the message of the operation it stopped, and a flow shows
//! the message of the step that failed.

use std::borrow::Cow;

use nook_i18n::{
    BundledLookupRequest, CatalogApplication, SupportedAppLocale, TranslationKey,
    TranslationLookup, keys,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use wasm_bindgen::prelude::wasm_bindgen;

use super::{
    FlowFailure, GitHubRequest, InviteJoinStep, InviteRefusal, NookFailure, ProviderFailure,
    ProviderFailureCause, ProviderRequest, Refusal, SignInFailure, StatusMeaning, VaultFailure,
};
use crate::EnrollmentErrorKind;

/// A key the bundled catalog holds a message at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct MessageKey(Cow<'static, str>);

impl MessageKey {
    /// The key of a built-in message.
    #[must_use]
    pub fn of(key: impl TranslationKey) -> Self {
        Self(Cow::Borrowed(key.as_str()))
    }

    #[cfg(test)]
    pub(super) fn assert_translated(&self) {
        let Self(key) = self;
        for locale in SupportedAppLocale::ALL {
            assert!(
                matches!(
                    CatalogApplication::Full.lookup(BundledLookupRequest { locale, key }),
                    TranslationLookup::Found(message) if !message.is_empty()
                ),
                "missing translation of {self:?} in {locale:?}"
            );
        }
    }
}

impl TryFrom<String> for MessageKey {
    type Error = UnknownMessageKey;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        match CatalogApplication::Full.lookup(BundledLookupRequest {
            locale: SupportedAppLocale::English,
            key: &key,
        }) {
            TranslationLookup::Found(_) => Ok(Self(Cow::Owned(key))),
            TranslationLookup::Missing | TranslationLookup::InvalidCatalog => {
                Err(UnknownMessageKey)
            }
        }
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
    /// The operation's original message, retained when a more specific message is shown.
    pub operation: MessageKey,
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

/// Whether unlocking requires a Sentinel share ceremony.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultRecoveryErrorKind {
    Other,
    SentinelCeremonyRequired,
}

/// What the failure establishes about a repository lookup.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubRepositoryOutcome {
    NotFound,
    Other,
}

impl NookFailure {
    /// Follow only the failed operation, never a secondary rollback failure.
    pub(super) fn primary_cause(&self) -> &Self {
        let mut cause = self;
        while let Self::Flow(flow) = cause {
            cause = flow.source();
        }
        cause
    }

    #[must_use]
    pub fn recovery_kind(&self) -> VaultRecoveryErrorKind {
        if let Self::Refusal(Refusal::SentinelCeremonyRequired) = self.primary_cause() {
            VaultRecoveryErrorKind::SentinelCeremonyRequired
        } else {
            VaultRecoveryErrorKind::Other
        }
    }

    /// A missing file does not establish that its repository is missing.
    #[must_use]
    pub fn github_repository(&self) -> GitHubRepositoryOutcome {
        if let Self::Provider(ProviderFailure {
            request: ProviderRequest::GitHub(GitHubRequest::RepositoryCheck),
            cause: ProviderFailureCause::Answered(answer),
        }) = self.primary_cause()
            && let StatusMeaning::NotFound = StatusMeaning::from(*answer)
        {
            GitHubRepositoryOutcome::NotFound
        } else {
            GitHubRepositoryOutcome::Other
        }
    }

    /// The message this failure shows, given the message of the operation
    /// it stopped, and the record a host logs.
    #[must_use]
    pub fn report(self, operation: MessageKey) -> FailureReport {
        let message_key = match self.message() {
            FailureMessage::Own(key) => key,
            FailureMessage::Operation => operation.clone(),
        };
        FailureReport {
            operation,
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
            Self::Flow(FlowFailure::InviteJoin(join)) => match join.source.invite_message() {
                own @ FailureMessage::Own(_) => own,
                FailureMessage::Operation => FailureMessage::Own(join.step.operation()),
            },
            Self::Flow(FlowFailure::ProviderSync(sync)) => sync.source.message(),
            Self::Vault(VaultFailure::Enrollment(reason)) => FailureMessage::from(*reason),
            Self::LocalStore(_)
            | Self::Crypto(_)
            | Self::Format(_)
            | Self::Vault(_)
            | Self::Foreign(_) => FailureMessage::Operation,
        }
    }

    fn invite_message(&self) -> FailureMessage {
        if let Self::SignIn(SignInFailure::GoogleCancelled) = self.primary_cause() {
            FailureMessage::Own(MessageKey::of(keys::JoinKey::GoogleCancelled))
        } else if let Self::SignIn(SignInFailure::GooglePopupBlocked) = self.primary_cause() {
            FailureMessage::Own(MessageKey::of(keys::JoinKey::GooglePopupBlocked))
        } else {
            self.message()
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

impl InviteJoinStep {
    /// An invite step supplies guidance when its cause has no message of its own.
    fn operation(self) -> MessageKey {
        match self {
            Self::PayloadDecryption => MessageKey::of(keys::ReceiverKey::OpenFailed),
            Self::ProviderSave | Self::OtherProvidersSave => {
                MessageKey::of(keys::ReceiverKey::SaveFailed)
            }
            Self::InviteFollow
            | Self::ProviderPlan
            | Self::ProviderGrant
            | Self::DeviceIdentity
            | Self::InvitationBinding
            | Self::ProviderCall
            | Self::Provider(_) => MessageKey::of(keys::ProviderIdentitiesKey::FinishJoinFailed),
        }
    }
}

impl From<EnrollmentErrorKind> for FailureMessage {
    fn from(reason: EnrollmentErrorKind) -> Self {
        use EnrollmentErrorKind as Reason;
        match reason {
            Reason::DecryptPasswordRequired | Reason::EncryptPasswordRequired => {
                Self::Own(MessageKey::of(keys::ErrorsKey::InvitePassphraseRequired))
            }
            Reason::WrongPassword => Self::Own(MessageKey::of(keys::ReceiverKey::UnlockFailed)),
            Reason::InvalidCode
            | Reason::UnsupportedEncryptionParameters
            | Reason::MissingKdfParameters
            | Reason::MissingEntryId
            | Reason::InvalidEntryLabel
            | Reason::MissingField
            | Reason::MissingProviderDetails
            | Reason::MalformedGithubProvider
            | Reason::MalformedOauthFileProvider
            | Reason::MalformedS3Provider
            | Reason::MalformedSharedProviderGrant
            | Reason::UnsupportedProviderType
            | Reason::Json => Self::Own(MessageKey::of(keys::ReceiverKey::Unavailable)),
            Reason::EntryIdRequired | Reason::RandomBytes | Reason::Serialize => Self::Operation,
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

    impl ProviderRequest {
        fn answered(self, status: StatusCode) -> NookFailure {
            NookFailure::Provider(ProviderFailure {
                request: self,
                cause: ProviderFailureCause::Answered(ProviderAnswer::from(status)),
            })
        }
    }

    impl NookFailure {
        /// An invite redeemed with a saved Drive token that Drive rejected.
        fn saved_drive_token_rejected() -> NookFailure {
            NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
                grant: InviteGrant::SharedSignIn {
                    provider: StorageMode::GoogleDrive,
                    token: TokenSource::SavedProvider,
                },
                step: InviteJoinStep::Provider(ProviderJoinStep::TokenValidation),
                switch_back: ProviderSwitchBack::Restored,
                source: Box::new(
                    ProviderRequest::GoogleDrive(DriveRequest::About)
                        .answered(StatusCode::UNAUTHORIZED),
                ),
            }))
        }
    }

    #[test]
    fn only_the_failing_step_can_request_a_sentinel_ceremony() {
        let ceremony = NookFailure::from(&crate::MultiDeviceError::SentinelCeremonyRequired);
        let failure = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
            grant: InviteGrant::ProviderKey {
                provider: StorageMode::S3,
            },
            step: InviteJoinStep::InvitationBinding,
            switch_back: ProviderSwitchBack::Failed(Box::new(ceremony.clone())),
            source: Box::new(NookFailure::Refusal(Refusal::Invite(
                InviteRefusal::KeyInUse,
            ))),
        }));
        assert_eq!(failure.recovery_kind(), VaultRecoveryErrorKind::Other);
        let sync = NookFailure::Flow(FlowFailure::ProviderSync(ProviderSyncFailure {
            provider: StorageMode::S3,
            origin: ProviderSyncOrigin::Connect,
            source: Box::new(ceremony),
        }));
        assert_eq!(
            sync.recovery_kind(),
            VaultRecoveryErrorKind::SentinelCeremonyRequired
        );
    }

    #[test]
    fn only_a_github_repository_check_can_report_the_repository_missing() {
        let missing = GitHubRepositoryOutcome::NotFound;
        let other = GitHubRepositoryOutcome::Other;
        let check = ProviderRequest::GitHub(GitHubRequest::RepositoryCheck);
        let file = ProviderRequest::GitHub(GitHubRequest::FileRead);
        let sync = NookFailure::Flow(FlowFailure::ProviderSync(ProviderSyncFailure {
            provider: StorageMode::Github,
            origin: ProviderSyncOrigin::Requested,
            source: Box::new(check.answered(StatusCode::NOT_FOUND)),
        }));
        assert_eq!(sync.github_repository(), missing);
        assert_eq!(
            file.answered(StatusCode::NOT_FOUND).github_repository(),
            other
        );
        assert_eq!(
            check.answered(StatusCode::FORBIDDEN).github_repository(),
            other
        );
        assert_eq!(
            NookFailure::saved_drive_token_rejected().github_repository(),
            other
        );
    }

    #[test]
    fn drive_event_verification_failures_keep_the_cause_and_name_the_backup() {
        use crate::{AnswerDefect, ProtocolViolation};
        let operation = MessageKey::of(keys::ProviderSetupKey::GoogleVaultsListFailed);
        let read = ProviderRequest::GoogleDrive(DriveRequest::EventRead);
        for cause in [
            ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
            ProviderFailureCause::Protocol(ProtocolViolation::UnexpectedEvent),
            ProviderFailureCause::Protocol(ProtocolViolation::EventContentDiverged),
        ] {
            let failure = NookFailure::Provider(ProviderFailure {
                request: read,
                cause,
            });
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.failure, failure);
            assert_eq!(
                report.message_key,
                MessageKey::of(keys::ProviderSetupKey::GoogleEventUnverified)
            );
            let list = NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::EventList),
                cause,
            });
            assert_eq!(list.report(operation.clone()).message_key, operation);
        }
        assert_eq!(
            read.answered(StatusCode::UNAUTHORIZED)
                .report(operation)
                .message_key,
            MessageKey::of(keys::AuthStorageKey::GoogleDriveSignInExpired)
        );
    }

    #[test]
    fn a_provider_answer_names_the_credential_to_renew() {
        let operation = MessageKey::of(keys::ProviderSetupKey::S3ListFailed);
        for (failure, shown) in [
            (
                ProviderRequest::GoogleDrive(DriveRequest::EventList)
                    .answered(StatusCode::UNAUTHORIZED),
                MessageKey::of(keys::AuthStorageKey::GoogleDriveSignInExpired),
            ),
            (
                ProviderRequest::GitHub(GitHubRequest::FileRead).answered(StatusCode::UNAUTHORIZED),
                MessageKey::of(keys::AuthStorageKey::GithubTokenRejected),
            ),
            (
                ProviderRequest::S3(S3Request::ObjectWrite).answered(StatusCode::FORBIDDEN),
                MessageKey::of(keys::ErrorsKey::S3KeyAccessDenied),
            ),
            // The same statuses elsewhere say nothing a person can fix.
            (
                ProviderRequest::GoogleDrive(DriveRequest::EventList)
                    .answered(StatusCode::FORBIDDEN),
                operation.clone(),
            ),
            (
                ProviderRequest::GitHub(GitHubRequest::RepositoryCheck)
                    .answered(StatusCode::NOT_FOUND),
                operation.clone(),
            ),
            (
                ProviderRequest::S3(S3Request::ObjectRead).answered(StatusCode::UNAUTHORIZED),
                operation.clone(),
            ),
            (
                ProviderRequest::ICloud(ICloudRequest::RecordSave)
                    .answered(StatusCode::UNAUTHORIZED),
                operation.clone(),
            ),
            (
                NookFailure::Provider(ProviderFailure {
                    request: ProviderRequest::GoogleDrive(DriveRequest::About),
                    cause: ProviderFailureCause::Transport(TransportFailure::Connect),
                }),
                operation.clone(),
            ),
        ] {
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.message_key, shown, "{failure:?}");
            assert_eq!(report.failure, failure);
        }
    }

    #[test]
    fn refusals_inputs_and_host_steps_show_what_to_fix() {
        let operation = MessageKey::of(keys::ProviderSetupKey::S3ListFailed);
        for (failure, shown) in [
            (
                NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse)),
                MessageKey::of(keys::ErrorsKey::IdentityJoinPasskeyInUse),
            ),
            (
                NookFailure::Refusal(Refusal::Invite(InviteRefusal::Expired)),
                MessageKey::of(keys::JoinKey::InviteExpired),
            ),
            (
                NookFailure::Refusal(Refusal::VaultFolderHoldsAnotherVault),
                MessageKey::of(keys::AuthStorageKey::VaultFolderHoldsAnotherVault),
            ),
            (
                NookFailure::Refusal(Refusal::DeviceProtectionAuthorizationRequired),
                MessageKey::of(keys::ErrorsKey::DeviceProtectionAuthorizationRequired),
            ),
            (
                NookFailure::Validation(ValidationKind::GithubPatEmpty),
                MessageKey::of(keys::ErrorsKey::ValidationGithubPatEmpty),
            ),
            (
                NookFailure::Draft(ProviderDraftGap::S3Key),
                MessageKey::of(keys::ErrorsKey::ValidationS3AccessKeyIdRequired),
            ),
            (
                NookFailure::Browser(BrowserFailure::GenerationChanged),
                MessageKey::of(keys::ErrorsKey::ValidationLocalDataChangedInAnotherTab),
            ),
            (
                NookFailure::SignIn(SignInFailure::GoogleScopeDenied),
                MessageKey::of(keys::ProviderSetupKey::GoogleScopeDenied),
            ),
            (
                NookFailure::Engine(EngineFailure::Trapped),
                MessageKey::of(keys::ErrorsKey::EngineUnavailable),
            ),
            (NookFailure::Engine(EngineFailure::Busy), operation.clone()),
            (
                NookFailure::LocalStore(LocalStoreFailure::Write),
                operation.clone(),
            ),
            (
                NookFailure::Foreign(ForeignThrow {
                    class: ForeignErrorClass::TypeError,
                }),
                operation.clone(),
            ),
        ] {
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.message_key, shown, "{failure:?}");
            assert_eq!(report.failure, failure);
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
                if let EngineFailure::Trapped = failure {
                    MessageKey::of(keys::ErrorsKey::EngineUnavailable)
                } else if let EngineFailure::Precondition(
                    EnginePrecondition::ManagerUninitialized,
                ) = failure
                {
                    MessageKey::of(keys::ErrorsKey::ManagerUninitialized)
                } else {
                    operation.clone()
                },
                "{failure:?}"
            );
        }
    }

    #[test]
    fn invite_decryption_and_authorization_keep_actionable_messages() {
        use crate::EnrollmentError;

        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
        for (step, cause, key) in [
            (
                InviteJoinStep::PayloadDecryption,
                NookFailure::from(&EnrollmentError::WrongPassword),
                MessageKey::of(keys::ReceiverKey::UnlockFailed),
            ),
            (
                InviteJoinStep::PayloadDecryption,
                NookFailure::from(&EnrollmentError::DecryptPasswordRequired),
                MessageKey::of(keys::ErrorsKey::InvitePassphraseRequired),
            ),
            (
                InviteJoinStep::PayloadDecryption,
                NookFailure::from(&EnrollmentError::InvalidCode),
                MessageKey::of(keys::ReceiverKey::Unavailable),
            ),
            (
                InviteJoinStep::ProviderGrant,
                NookFailure::SignIn(SignInFailure::GoogleCancelled),
                MessageKey::of(keys::JoinKey::GoogleCancelled),
            ),
            (
                InviteJoinStep::ProviderGrant,
                NookFailure::SignIn(SignInFailure::GooglePopupBlocked),
                MessageKey::of(keys::JoinKey::GooglePopupBlocked),
            ),
        ] {
            let failure = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
                grant: InviteGrant::Undecided,
                step,
                switch_back: ProviderSwitchBack::NotRequired,
                source: Box::new(cause),
            }));
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.failure, failure);
            assert_eq!(report.operation, operation);
            assert_eq!(report.message_key, key);
        }
        let sign_in = NookFailure::SignIn(SignInFailure::GoogleCancelled);
        assert_eq!(
            sign_in.report(operation).message_key,
            MessageKey::of(keys::ErrorsKey::GoogleSignInRequired)
        );
    }

    #[test]
    fn an_invite_step_explains_a_failure_without_its_own_message() {
        let operation = MessageKey::of(keys::ProviderIdentitiesKey::JoinFailed);
        let finish_failed = MessageKey::of(keys::ProviderIdentitiesKey::FinishJoinFailed);
        let save_failed = MessageKey::of(keys::ReceiverKey::SaveFailed);
        for (step, shown) in [
            (
                InviteJoinStep::PayloadDecryption,
                MessageKey::of(keys::ReceiverKey::OpenFailed),
            ),
            (InviteJoinStep::ProviderSave, save_failed.clone()),
            (InviteJoinStep::OtherProvidersSave, save_failed),
            (
                InviteJoinStep::InviteFollow,
                MessageKey::of(keys::ProviderIdentitiesKey::FinishJoinFailed),
            ),
            (InviteJoinStep::ProviderPlan, finish_failed.clone()),
            (InviteJoinStep::ProviderGrant, finish_failed.clone()),
            (InviteJoinStep::ProviderCall, finish_failed.clone()),
            (InviteJoinStep::DeviceIdentity, finish_failed.clone()),
            (InviteJoinStep::InvitationBinding, finish_failed.clone()),
            (
                InviteJoinStep::Provider(ProviderJoinStep::JoinConfirmation),
                finish_failed,
            ),
        ] {
            let failure = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
                grant: InviteGrant::Undecided,
                step,
                switch_back: ProviderSwitchBack::NotRequired,
                source: Box::new(NookFailure::Engine(EngineFailure::Busy)),
            }));
            let report = failure.report(operation.clone());
            assert_eq!(report.operation, operation);
            assert_eq!(report.message_key, shown, "{step:?}");
        }
    }

    #[test]
    fn malformed_failures_are_not_admitted_as_safe_log_records() {
        for malformed in [
            serde_json::json!({"kind":"engine", "detail":{"kind":"busy"}, "token":"x"}),
            serde_json::json!({"kind":"engine", "detail":{"kind":"busy", "url":"x"}}),
            serde_json::json!({"kind":"refusal", "detail":{"kind":"invite","detail":"keyInUse","id":"x"}}),
        ] {
            assert!(serde_json::from_value::<NookFailure>(malformed).is_err());
        }
    }

    #[test]
    fn a_flow_shows_the_message_of_the_step_that_failed() {
        let operation = MessageKey::of(keys::JoinKey::InviteNotAccepted);
        let report = NookFailure::saved_drive_token_rejected().report(operation.clone());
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
            NookFailure::saved_drive_token_rejected().invite_continuation(),
            InviteContinuation::Retryable
        );
    }

    #[test]
    fn a_failure_round_trips_through_its_wire_form() -> anyhow::Result<()> {
        for failure in [
            NookFailure::saved_drive_token_rejected(),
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
        let report = NookFailure::saved_drive_token_rejected()
            .report(MessageKey::of(keys::JoinKey::InviteNotAccepted));
        let logged = serde_json::to_value(&report)?;
        assert_eq!(
            logged,
            serde_json::json!({
                "operation": keys::JoinKey::InviteNotAccepted.as_str(),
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

        assert_eq!(serde_json::from_value::<FailureReport>(logged)?, report);
        Ok(())
    }

    #[test]
    fn a_host_names_only_operation_messages_the_catalog_holds() -> anyhow::Result<()> {
        assert_eq!(
            MessageKey::try_from("join.invite_not_accepted".to_owned()),
            Ok(MessageKey::of(keys::JoinKey::InviteNotAccepted))
        );
        for unknown in ["", "join", "join.no_such_message", "Drive error: 401"] {
            assert_eq!(
                MessageKey::try_from(unknown.to_owned()),
                Err(UnknownMessageKey),
                "{unknown}"
            );
        }
        let request = FailureReportRequest {
            failure: NookFailure::Engine(EngineFailure::Busy),
            operation: MessageKey::of(keys::AuthStorageKey::SyncFailed),
        };
        let request: FailureReportRequest = serde_json::from_value(serde_json::to_value(request)?)?;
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
