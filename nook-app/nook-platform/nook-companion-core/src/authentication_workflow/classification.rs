//! Portable evidence selects a legal path. The browser snapshot is a projection
//! of that path, never an independently editable action/stage draft.

use super::enrollment::EnrollmentRecognition;
use super::{
    AuthenticationManualCheckpoint, AuthenticationPageObservation,
    AuthenticationPasskeyControlObservation, AuthenticationSavedLoginCapability,
    AuthenticationWorkflowAction, AuthenticationWorkflowEvidence, AuthenticationWorkflowMatch,
    AuthenticationWorkflowProgress, AuthenticationWorkflowSnapshot, AuthenticationWorkflowStage,
    AuthenticatorEnrollmentProgress,
};
use crate::{WebsitePasskeyEvidence, WebsitePasskeyProposal};

enum LoginAction {
    SavedLogin,
    SavedLoginWithPasskey,
    PasskeyOnly,
    CreatePasskey,
}

enum SignupAction {
    GeneratePassword,
    UsePasskey,
    CreatePasskey,
}

enum ChallengeAction {
    FillCode,
    MixedPasswordFields,
}

enum WorkflowPath {
    Login(LoginAction),
    Signup(SignupAction),
    PasswordChange,
    Challenge(ChallengeAction),
    Enrollment(AuthenticatorEnrollmentProgress),
    TakeOver(AuthenticationWorkflowProgress),
}

impl From<&WorkflowPath> for AuthenticationWorkflowProgress {
    fn from(path: &WorkflowPath) -> Self {
        match path {
            WorkflowPath::Login(_) => Self::LoginCredentials,
            WorkflowPath::Signup(_) => Self::SignupCredentials,
            WorkflowPath::PasswordChange => Self::PasswordChangeCredentials,
            WorkflowPath::Challenge(_) => Self::Challenge,
            WorkflowPath::Enrollment(step) => Self::Enrollment(*step),
            WorkflowPath::TakeOver(progress) => *progress,
        }
    }
}

impl From<&WorkflowPath> for AuthenticationWorkflowStage {
    fn from(path: &WorkflowPath) -> Self {
        match path {
            WorkflowPath::Login(_) | WorkflowPath::Signup(_) | WorkflowPath::PasswordChange => {
                Self::Credentials
            }
            WorkflowPath::Challenge(_) => Self::SecondFactor,
            WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Setup) => Self::Setup,
            WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Verification) => {
                Self::Verification
            }
            WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Recovery) => Self::Recovery,
            WorkflowPath::TakeOver(_) => Self::Manual,
        }
    }
}

impl From<&WorkflowPath> for AuthenticationWorkflowAction {
    fn from(path: &WorkflowPath) -> Self {
        match path {
            WorkflowPath::Login(LoginAction::SavedLogin) => Self::ContinueWithNook,
            WorkflowPath::Login(LoginAction::SavedLoginWithPasskey | LoginAction::PasskeyOnly)
            | WorkflowPath::Signup(SignupAction::UsePasskey) => Self::UsePasskey,
            WorkflowPath::Login(LoginAction::CreatePasskey)
            | WorkflowPath::Signup(SignupAction::CreatePasskey) => Self::CreatePasskey,
            WorkflowPath::Signup(SignupAction::GeneratePassword) | WorkflowPath::PasswordChange => {
                Self::GeneratePassword
            }
            WorkflowPath::Challenge(ChallengeAction::FillCode)
            | WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Verification) => {
                Self::FillTotp
            }
            WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Setup) => {
                Self::EnrollAuthenticator
            }
            WorkflowPath::Enrollment(AuthenticatorEnrollmentProgress::Recovery) => {
                Self::SaveBackupCodes
            }
            WorkflowPath::Challenge(ChallengeAction::MixedPasswordFields)
            | WorkflowPath::TakeOver(_) => Self::TakeOver,
        }
    }
}

impl From<WorkflowPath> for AuthenticationWorkflowSnapshot {
    fn from(path: WorkflowPath) -> Self {
        let progress = AuthenticationWorkflowProgress::from(&path);
        let action = AuthenticationWorkflowAction::from(&path);
        let stage = AuthenticationWorkflowStage::from(&path);
        let saved_login_capability = match path {
            WorkflowPath::Login(LoginAction::SavedLogin | LoginAction::SavedLoginWithPasskey) => {
                AuthenticationSavedLoginCapability::FillSavedLogin
            }
            WorkflowPath::Login(LoginAction::PasskeyOnly | LoginAction::CreatePasskey)
            | WorkflowPath::Signup(_)
            | WorkflowPath::PasswordChange
            | WorkflowPath::Challenge(_)
            | WorkflowPath::Enrollment(_)
            | WorkflowPath::TakeOver(_) => AuthenticationSavedLoginCapability::Unavailable,
        };
        Self {
            kind: progress.into(),
            stage,
            action,
            current_step: progress.current_step(),
            total_steps: progress.total_steps(),
            approval_requirement: action.approval_requirement(),
            saved_login_capability,
            observation_index: 0.into(),
        }
    }
}

impl AuthenticationWorkflowEvidence {
    fn progress(&self) -> AuthenticationWorkflowProgress {
        use AuthenticationWorkflowProgress::{
            Challenge, Enrollment, LoginCredentials, Manual, PasswordChangeCredentials,
            SignupCredentials,
        };
        if let EnrollmentRecognition::Detected(step) = EnrollmentRecognition::from(self) {
            return Enrollment(step);
        }
        match self {
            page if page.new_password_field_count.is_nonzero()
                && page.current_password_field_count.is_nonzero() =>
            {
                PasswordChangeCredentials
            }
            page if page.new_password_field_count.is_nonzero() => SignupCredentials,
            page if page.one_time_code_field_count.is_nonzero() => Challenge,
            page if page.generic_password_field_count.is_multiple()
                || (page.current_password_field_count.is_nonzero()
                    && page.generic_password_field_count.is_nonzero()) =>
            {
                Manual
            }
            page if page.password_field_count().is_nonzero()
                || page.username_field_count.is_nonzero()
                || matches!(
                    page.passkey_control_present,
                    AuthenticationPasskeyControlObservation::Present
                )
                || page.matching_passkey_account_count.is_nonzero() =>
            {
                LoginCredentials
            }
            _ => Manual,
        }
    }

    fn passkey_proposal(&self, progress: AuthenticationWorkflowProgress) -> WebsitePasskeyProposal {
        let passkey_control_present = match progress {
            AuthenticationWorkflowProgress::LoginCredentials
                if self.username_field_count.is_nonzero()
                    || self.password_field_count().is_nonzero() =>
            {
                AuthenticationPasskeyControlObservation::Absent
            }
            AuthenticationWorkflowProgress::LoginCredentials
            | AuthenticationWorkflowProgress::SignupCredentials
            | AuthenticationWorkflowProgress::PasswordChangeCredentials
            | AuthenticationWorkflowProgress::Challenge
            | AuthenticationWorkflowProgress::Enrollment(_)
            | AuthenticationWorkflowProgress::Manual => self.passkey_control_present,
        };
        WebsitePasskeyProposal::propose_website_passkey(WebsitePasskeyEvidence {
            workflow_kind: progress.into(),
            manual_checkpoint_present: self.manual_checkpoint_present,
            passkey_control_present,
            matching_passkey_account_count: self.matching_passkey_account_count,
        })
    }

    fn choose_path(self) -> WorkflowPath {
        use AuthenticationWorkflowProgress::{
            Challenge, Enrollment, LoginCredentials, Manual, PasswordChangeCredentials,
            SignupCredentials,
        };
        let progress = self.progress();
        if let AuthenticationManualCheckpoint::Present = self.manual_checkpoint_present {
            return WorkflowPath::TakeOver(progress);
        }
        match progress {
            LoginCredentials => WorkflowPath::Login(match self.passkey_proposal(progress) {
                WebsitePasskeyProposal::None => LoginAction::SavedLogin,
                WebsitePasskeyProposal::UsePasskey { .. }
                    if self.username_field_count.is_nonzero()
                        || self.password_field_count().is_nonzero() =>
                {
                    LoginAction::SavedLoginWithPasskey
                }
                WebsitePasskeyProposal::UsePasskey { .. } => LoginAction::PasskeyOnly,
                WebsitePasskeyProposal::CreatePasskey => LoginAction::CreatePasskey,
            }),
            SignupCredentials => WorkflowPath::Signup(match self.passkey_proposal(progress) {
                WebsitePasskeyProposal::None => SignupAction::GeneratePassword,
                WebsitePasskeyProposal::UsePasskey { .. } => SignupAction::UsePasskey,
                WebsitePasskeyProposal::CreatePasskey => SignupAction::CreatePasskey,
            }),
            PasswordChangeCredentials => WorkflowPath::PasswordChange,
            Challenge if self.password_field_count().is_zero() => {
                WorkflowPath::Challenge(ChallengeAction::FillCode)
            }
            Challenge => WorkflowPath::Challenge(ChallengeAction::MixedPasswordFields),
            Enrollment(step) => WorkflowPath::Enrollment(step),
            Manual => WorkflowPath::TakeOver(Manual),
        }
    }

    #[must_use]
    pub(super) fn classify_authentication_workflow(self) -> AuthenticationWorkflowMatch {
        match self {
            page if page.has_authentication_fields() => {
                AuthenticationWorkflowMatch::Matched(page.choose_path().into())
            }
            _ => AuthenticationWorkflowMatch::NoMatch,
        }
    }
}

impl AuthenticationPageObservation {
    #[must_use]
    pub fn classify_authentication_workflow(self) -> AuthenticationWorkflowMatch {
        AuthenticationWorkflowEvidence::from(self).classify_authentication_workflow()
    }
}
