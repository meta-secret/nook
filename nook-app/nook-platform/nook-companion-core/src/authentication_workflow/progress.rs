//! Workflow progress owns its stable numeric presentation encoding.
use super::{
    AuthenticationWorkflowAction, AuthenticationWorkflowCurrentStep, AuthenticationWorkflowKind,
    AuthenticationWorkflowSnapshot, AuthenticationWorkflowStage, AuthenticationWorkflowTotalSteps,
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
        Self(match progress {
            AuthenticationWorkflowProgress::LoginCredentials
            | AuthenticationWorkflowProgress::Manual => 1,
            AuthenticationWorkflowProgress::SignupCredentials
            | AuthenticationWorkflowProgress::PasswordChangeCredentials
            | AuthenticationWorkflowProgress::Challenge
            | AuthenticationWorkflowProgress::Enrollment(AuthenticatorEnrollmentProgress::Setup) => {
                2
            }
            AuthenticationWorkflowProgress::Enrollment(
                AuthenticatorEnrollmentProgress::Verification,
            ) => 3,
            AuthenticationWorkflowProgress::Enrollment(
                AuthenticatorEnrollmentProgress::Recovery,
            ) => 4,
        })
    }
}

impl From<AuthenticationWorkflowProgress> for AuthenticationWorkflowTotalSteps {
    fn from(progress: AuthenticationWorkflowProgress) -> Self {
        Self(match progress {
            AuthenticationWorkflowProgress::LoginCredentials
            | AuthenticationWorkflowProgress::Challenge => 3,
            AuthenticationWorkflowProgress::SignupCredentials
            | AuthenticationWorkflowProgress::Enrollment(_) => 5,
            AuthenticationWorkflowProgress::PasswordChangeCredentials => 4,
            AuthenticationWorkflowProgress::Manual => 1,
        })
    }
}

// Admission requires workflow context: several different activities encode 2/5.
impl TryFrom<AuthenticationWorkflowSnapshot> for AuthenticationWorkflowProgress {
    type Error = InvalidWorkflowProgress;

    fn try_from(snapshot: AuthenticationWorkflowSnapshot) -> Result<Self, Self::Error> {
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
                        AuthenticationWorkflowCurrentStep(2) => {
                            AuthenticatorEnrollmentProgress::Setup
                        }
                        AuthenticationWorkflowCurrentStep(3) => {
                            AuthenticatorEnrollmentProgress::Verification
                        }
                        AuthenticationWorkflowCurrentStep(4) => {
                            AuthenticatorEnrollmentProgress::Recovery
                        }
                        _ => return Err(InvalidWorkflowProgress),
                    },
                    _ => return Err(InvalidWorkflowProgress),
                };
                Self::Enrollment(enrollment)
            }
        };
        (snapshot.current_step == AuthenticationWorkflowCurrentStep::from(progress)
            && snapshot.total_steps == AuthenticationWorkflowTotalSteps::from(progress))
        .then_some(progress)
        .ok_or(InvalidWorkflowProgress)
    }
}

#[derive(Clone, Copy)]
pub(super) struct AuthenticationWorkflowSnapshotDraft {
    pub kind: AuthenticationWorkflowKind,
    pub stage: AuthenticationWorkflowStage,
    pub action: AuthenticationWorkflowAction,
    pub progress: AuthenticationWorkflowProgress,
}
