//! Workflow progress owns its stable numeric presentation encoding.
use super::{
    AuthenticationWorkflowCurrentStep, AuthenticationWorkflowKind, AuthenticationWorkflowSnapshot,
    AuthenticationWorkflowStage, AuthenticationWorkflowTotalSteps,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticatorEnrollmentProgress {
    Setup,
    Verification,
    Recovery,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticationWorkflowProgress {
    LoginCredentials,
    SignupCredentials,
    PasswordChangeCredentials,
    Challenge,
    Enrollment(AuthenticatorEnrollmentProgress),
    Manual,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid authentication workflow progress")]
pub struct InvalidWorkflowProgress;

impl From<AuthenticationWorkflowProgress> for AuthenticationWorkflowCurrentStep {
    fn from(progress: AuthenticationWorkflowProgress) -> Self {
        use AuthenticationWorkflowProgress::{
            Challenge, Enrollment, LoginCredentials, Manual, PasswordChangeCredentials,
            SignupCredentials,
        };
        match progress {
            LoginCredentials | Manual => Self::FIRST,
            SignupCredentials
            | PasswordChangeCredentials
            | Challenge
            | Enrollment(AuthenticatorEnrollmentProgress::Setup) => Self::SECOND,
            Enrollment(AuthenticatorEnrollmentProgress::Verification) => Self::THIRD,
            Enrollment(AuthenticatorEnrollmentProgress::Recovery) => Self::FOURTH,
        }
    }
}

impl From<AuthenticationWorkflowProgress> for AuthenticationWorkflowTotalSteps {
    fn from(progress: AuthenticationWorkflowProgress) -> Self {
        use AuthenticationWorkflowProgress::{
            Challenge, Enrollment, LoginCredentials, Manual, PasswordChangeCredentials,
            SignupCredentials,
        };
        match progress {
            LoginCredentials | Challenge => Self::THREE,
            SignupCredentials | Enrollment(_) => Self::FIVE,
            PasswordChangeCredentials => Self::FOUR,
            Manual => Self::ONE,
        }
    }
}

// Workflow context distinguishes activities sharing the same step and total.
impl TryFrom<AuthenticationWorkflowSnapshot> for AuthenticationWorkflowProgress {
    type Error = InvalidWorkflowProgress;

    fn try_from(snapshot: AuthenticationWorkflowSnapshot) -> Result<Self, Self::Error> {
        use AuthenticationWorkflowCurrentStep as Step;
        use AuthenticationWorkflowKind as Kind;
        use AuthenticationWorkflowStage as Stage;
        let progress = match (snapshot.kind, snapshot.stage, snapshot.current_step) {
            (Kind::Login, _, _) => Self::LoginCredentials,
            (Kind::Signup, _, _) => Self::SignupCredentials,
            (Kind::PasswordChange, _, _) => Self::PasswordChangeCredentials,
            (Kind::TotpChallenge, _, _) => Self::Challenge,
            (Kind::Manual, _, _) => Self::Manual,
            (Kind::TotpEnrollment, Stage::Setup | Stage::Manual, Step::SECOND) => {
                Self::Enrollment(AuthenticatorEnrollmentProgress::Setup)
            }
            (Kind::TotpEnrollment, Stage::Verification | Stage::Manual, Step::THIRD) => {
                Self::Enrollment(AuthenticatorEnrollmentProgress::Verification)
            }
            (Kind::TotpEnrollment, Stage::Recovery | Stage::Manual, Step::FOURTH) => {
                Self::Enrollment(AuthenticatorEnrollmentProgress::Recovery)
            }
            (
                Kind::TotpEnrollment,
                Stage::Credentials
                | Stage::SecondFactor
                | Stage::Setup
                | Stage::Verification
                | Stage::Recovery
                | Stage::Manual,
                _,
            ) => return Err(InvalidWorkflowProgress),
        };
        (snapshot.current_step == Step::from(progress)
            && snapshot.total_steps == AuthenticationWorkflowTotalSteps::from(progress))
        .then_some(progress)
        .ok_or(InvalidWorkflowProgress)
    }
}

impl From<AuthenticationWorkflowProgress> for AuthenticationWorkflowKind {
    fn from(progress: AuthenticationWorkflowProgress) -> Self {
        use AuthenticationWorkflowProgress::{
            Challenge, Enrollment, LoginCredentials, Manual, PasswordChangeCredentials,
            SignupCredentials,
        };
        match progress {
            LoginCredentials => Self::Login,
            SignupCredentials => Self::Signup,
            PasswordChangeCredentials => Self::PasswordChange,
            Challenge => Self::TotpChallenge,
            Enrollment(_) => Self::TotpEnrollment,
            Manual => Self::Manual,
        }
    }
}
