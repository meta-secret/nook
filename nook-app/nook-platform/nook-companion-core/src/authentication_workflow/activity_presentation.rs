#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Portable activity presentation; these values do not authorize actions.
use super::{AuthenticationWorkflowKind, AuthenticationWorkflowProgress};
use crate::{
    AuthenticationFieldCount, AuthenticationWorkflowCurrentStep, AuthenticationWorkflowTotalSteps,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, Copy, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationDisplayProgress {
    pub current_step: AuthenticationWorkflowCurrentStep,
    pub total_steps: AuthenticationWorkflowTotalSteps,
}
impl From<AuthenticationWorkflowProgress> for AuthenticationDisplayProgress {
    fn from(progress: AuthenticationWorkflowProgress) -> Self {
        Self {
            current_step: progress.into(),
            total_steps: progress.into(),
        }
    }
}
#[wasm_bindgen]
#[derive(Debug, Clone, Copy)]
pub enum AuthenticationWorkflowActivity {
    ReadyLogin,
    FillingLogin,
    VerifyingLogin,
    FillingAuthenticator,
    SaveOffer,
}
impl From<AuthenticationWorkflowActivity> for AuthenticationDisplayProgress {
    fn from(activity: AuthenticationWorkflowActivity) -> Self {
        Self {
            current_step: match activity {
                AuthenticationWorkflowActivity::ReadyLogin => 1,
                AuthenticationWorkflowActivity::FillingLogin
                | AuthenticationWorkflowActivity::FillingAuthenticator => 2,
                AuthenticationWorkflowActivity::VerifyingLogin => 3,
                AuthenticationWorkflowActivity::SaveOffer => 4,
            }
            .into(),
            total_steps: match activity {
                AuthenticationWorkflowActivity::SaveOffer => {
                    AuthenticationWorkflowProgress::PasswordChangeCredentials.into()
                }
                AuthenticationWorkflowActivity::ReadyLogin
                | AuthenticationWorkflowActivity::FillingLogin
                | AuthenticationWorkflowActivity::FillingAuthenticator
                | AuthenticationWorkflowActivity::VerifyingLogin => {
                    AuthenticationWorkflowProgress::LoginCredentials.into()
                }
            },
        }
    }
}
#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasswordWorkflowActivityEvidence {
    pub current_password_field_count: AuthenticationFieldCount,
    pub new_password_field_count: AuthenticationFieldCount,
}
#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasswordWorkflowActivityPresentation {
    pub kind: AuthenticationWorkflowKind,
    pub generation_progress: AuthenticationDisplayProgress,
}
/// One classification owns both title and progress; they cannot disagree.
enum PasswordActivityWorkflow {
    Login,
    Signup,
    PasswordChange,
}
impl From<PasswordWorkflowActivityEvidence> for PasswordActivityWorkflow {
    fn from(evidence: PasswordWorkflowActivityEvidence) -> Self {
        if evidence.new_password_field_count.is_nonzero() {
            if evidence.current_password_field_count.is_nonzero() {
                Self::PasswordChange
            } else {
                Self::Signup
            }
        } else {
            Self::Login
        }
    }
}
impl From<PasswordActivityWorkflow> for PasswordWorkflowActivityPresentation {
    fn from(workflow: PasswordActivityWorkflow) -> Self {
        let (kind, progress) = match workflow {
            PasswordActivityWorkflow::Login => (
                AuthenticationWorkflowKind::Login,
                AuthenticationWorkflowProgress::LoginCredentials,
            ),
            PasswordActivityWorkflow::Signup => (
                AuthenticationWorkflowKind::Signup,
                AuthenticationWorkflowProgress::SignupCredentials,
            ),
            PasswordActivityWorkflow::PasswordChange => (
                AuthenticationWorkflowKind::PasswordChange,
                AuthenticationWorkflowProgress::PasswordChangeCredentials,
            ),
        };
        Self {
            kind,
            generation_progress: progress.into(),
        }
    }
}
impl From<PasswordWorkflowActivityEvidence> for PasswordWorkflowActivityPresentation {
    fn from(evidence: PasswordWorkflowActivityEvidence) -> Self {
        PasswordActivityWorkflow::from(evidence).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_field_evidence_keeps_kind_and_progress_coherent() {
        for current in [0, 1, 2] {
            for new in [0, 1, 2] {
                let presentation =
                    PasswordWorkflowActivityPresentation::from(PasswordWorkflowActivityEvidence {
                        current_password_field_count: current.into(),
                        new_password_field_count: new.into(),
                    });
                let (kind, progress) = match (current, new) {
                    (_, 0) => (
                        AuthenticationWorkflowKind::Login,
                        AuthenticationWorkflowProgress::LoginCredentials,
                    ),
                    (0, _) => (
                        AuthenticationWorkflowKind::Signup,
                        AuthenticationWorkflowProgress::SignupCredentials,
                    ),
                    _ => (
                        AuthenticationWorkflowKind::PasswordChange,
                        AuthenticationWorkflowProgress::PasswordChangeCredentials,
                    ),
                };
                assert_eq!(presentation.kind, kind);
                assert_eq!(
                    presentation.generation_progress.current_step,
                    AuthenticationWorkflowCurrentStep::from(progress)
                );
                assert_eq!(
                    presentation.generation_progress.total_steps,
                    AuthenticationWorkflowTotalSteps::from(progress)
                );
            }
        }
    }
}
