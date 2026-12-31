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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InvalidWorkflowProgress;

impl AuthenticationWorkflowProgress {
    #[must_use]
    pub const fn current_step(self) -> AuthenticationWorkflowCurrentStep {
        use AuthenticationWorkflowCurrentStep as Step;
        match self {
            Self::LoginCredentials | Self::Manual => Step::FIRST,
            Self::SignupCredentials
            | Self::PasswordChangeCredentials
            | Self::Challenge
            | Self::Enrollment(AuthenticatorEnrollmentProgress::Setup) => Step::SECOND,
            Self::Enrollment(AuthenticatorEnrollmentProgress::Verification) => Step::THIRD,
            Self::Enrollment(AuthenticatorEnrollmentProgress::Recovery) => Step::FOURTH,
        }
    }
    #[must_use]
    pub const fn total_steps(self) -> AuthenticationWorkflowTotalSteps {
        use AuthenticationWorkflowTotalSteps as Total;
        match self {
            Self::LoginCredentials | Self::Challenge => Total::THREE,
            Self::SignupCredentials | Self::Enrollment(_) => Total::FIVE,
            Self::PasswordChangeCredentials => Total::FOUR,
            Self::Manual => Total::ONE,
        }
    }
    // Admission requires workflow context: several different activities encode 2/5.
    pub(super) const fn admit(
        snapshot: AuthenticationWorkflowSnapshot,
    ) -> Result<Self, InvalidWorkflowProgress> {
        let progress = match snapshot.kind {
            AuthenticationWorkflowKind::Login => Self::LoginCredentials,
            AuthenticationWorkflowKind::Signup => Self::SignupCredentials,
            AuthenticationWorkflowKind::PasswordChange => Self::PasswordChangeCredentials,
            AuthenticationWorkflowKind::TotpChallenge => Self::Challenge,
            AuthenticationWorkflowKind::Manual => Self::Manual,
            AuthenticationWorkflowKind::TotpEnrollment => {
                let enrollment = match snapshot.stage {
                    AuthenticationWorkflowStage::Setup => AuthenticatorEnrollmentProgress::Setup,
                    AuthenticationWorkflowStage::Verification => {
                        AuthenticatorEnrollmentProgress::Verification
                    }
                    AuthenticationWorkflowStage::Recovery => {
                        AuthenticatorEnrollmentProgress::Recovery
                    }
                    AuthenticationWorkflowStage::Manual => match snapshot.current_step {
                        AuthenticationWorkflowCurrentStep::SECOND => {
                            AuthenticatorEnrollmentProgress::Setup
                        }
                        AuthenticationWorkflowCurrentStep::THIRD => {
                            AuthenticatorEnrollmentProgress::Verification
                        }
                        AuthenticationWorkflowCurrentStep::FOURTH => {
                            AuthenticatorEnrollmentProgress::Recovery
                        }
                        _ => return Err(InvalidWorkflowProgress),
                    },
                    AuthenticationWorkflowStage::Credentials
                    | AuthenticationWorkflowStage::SecondFactor => {
                        return Err(InvalidWorkflowProgress);
                    }
                };
                Self::Enrollment(enrollment)
            }
        };
        match snapshot {
            observed if observed.has_progress(progress) => Ok(progress),
            _ => Err(InvalidWorkflowProgress),
        }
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
