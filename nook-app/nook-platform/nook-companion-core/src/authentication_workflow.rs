//! Portable authentication-workflow classification for browser companions.
//!
//! Browser adapters report only structural, non-secret observations. This
//! module owns the product decision about which workflow is present, where the
//! user is in it, and which action Nook may offer next.

use crate::WebsitePasskeyEvidence;
mod candidate_selection;
mod classification;
mod enrollment;
mod observation_binding;
mod observation_facts;
mod observation_validation;
mod snapshot_contract;
mod transport;
mod vocabulary;
pub use transport::*;

pub use candidate_selection::{
    AuthenticationFormObservationPriority, InvalidAuthenticationFormPriority,
};

pub use observation_binding::{
    AuthenticationObservationBindingError, AuthenticationObservationBindingToken,
};
pub use observation_facts::{
    AuthenticationAuthenticatorObservationFacts, AuthenticationAuthenticatorSetupBatch,
    AuthenticationAuthenticatorSetupBatchError, AuthenticationAuthenticatorSetupCopy,
    AuthenticationAuthenticatorSetupCopyError, AuthenticationAuthenticatorSetupEvidence,
    AuthenticationAuthenticatorSetupObservation, AuthenticationBackupCodesObservation,
    AuthenticationCeremonyContextObservation, AuthenticationCeremonyObservationFacts,
    AuthenticationCredentialSubmissionFacts, AuthenticationCredentialSubmissionObservation,
    AuthenticationDetailedAdvanceControlObservation,
    AuthenticationDetailedPasskeyControlCandidateObservation,
    AuthenticationDetailedPasskeyControlObservation, AuthenticationDisclosureControlDecision,
    AuthenticationDisclosureObservationSchemaVersion, AuthenticationFieldObservationFacts,
    AuthenticationImplicitSubmitActuationObservation, AuthenticationPageObservationFacts,
    AuthenticationPageObservationFactsBatch, AuthenticationPasskeyAccountAvailability,
    AuthenticationPasskeyControlObservation, AuthenticationQrMediaObservation,
    CurrentAuthenticationDisclosureControlRequest,
    VersionedAuthenticationDisclosureControlObservation,
};
pub use observation_validation::{
    MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT, MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS,
};
pub use vocabulary::{
    AuthenticationPilotPresentationCapability, AuthenticationSavedLoginCapability,
    AuthenticationWorkflowAction, AuthenticationWorkflowKind, AuthenticationWorkflowStage,
    AuthenticationWorkflowTagError,
};

use crate::{
    AuthenticationFieldCount, AuthenticationPasskeyAccountCount, AuthenticationWorkflowCurrentStep,
    AuthenticationWorkflowObservationIndex, AuthenticationWorkflowTotalSteps,
    website_passkey_proposal::WebsitePasskeyProposal,
};

use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationManualCheckpoint {
    #[default]
    Absent,
    Present,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationEnrollmentEvidence {
    #[default]
    Absent,
    AuthenticatorSetup,
    BackupCodes,
    AuthenticatorSetupAndBackupCodes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationAdvanceControlEvidence {
    #[default]
    Absent,
    /// The browser owns a form that supports submission without a control element.
    ImplicitSubmission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationOneTimeCodeProgressionEvidence {
    #[default]
    AdvanceControlRequired,
    AutoSubmitObserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AuthenticationPasskeyEvidence {
    #[default]
    Absent,
    Control,
    VaultAccounts {
        account_count: AuthenticationPasskeyAccountCount,
    },
    ControlAndVaultAccounts {
        account_count: AuthenticationPasskeyAccountCount,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationApprovalRequirement {
    ExplicitUserApproval,
    TakeoverRequired,
}

impl From<AuthenticationWorkflowAction> for AuthenticationApprovalRequirement {
    fn from(action: AuthenticationWorkflowAction) -> Self {
        match action {
            AuthenticationWorkflowAction::TakeOver => Self::TakeoverRequired,
            AuthenticationWorkflowAction::ContinueWithNook
            | AuthenticationWorkflowAction::GeneratePassword
            | AuthenticationWorkflowAction::FillTotp
            | AuthenticationWorkflowAction::EnrollAuthenticator
            | AuthenticationWorkflowAction::UsePasskey
            | AuthenticationWorkflowAction::CreatePasskey
            | AuthenticationWorkflowAction::SaveBackupCodes => Self::ExplicitUserApproval,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct AuthenticationPageObservation {
    pub username_field_count: AuthenticationFieldCount,
    pub current_password_field_count: AuthenticationFieldCount,
    pub new_password_field_count: AuthenticationFieldCount,
    pub generic_password_field_count: AuthenticationFieldCount,
    pub one_time_code_field_count: AuthenticationFieldCount,
    /// CAPTCHA, legal acceptance, email verification, or similar human gate.
    pub manual_checkpoint_present: bool,
    /// Visible authenticator QR / otpauth setup material on the page.
    pub authenticator_setup_hint: bool,
    /// Visible recovery / backup-code material on the page.
    pub backup_codes_hint: bool,
    /// Page exposes a passkey / `WebAuthn` control the user can activate.
    pub passkey_control_present: bool,
    /// Unlocked vault match count for the requesting RP (0 when locked).
    pub matching_passkey_account_count: AuthenticationPasskeyAccountCount,
}

impl AuthenticationPageObservation {
    #[must_use]
    pub const fn password_field_count(self) -> AuthenticationFieldCount {
        self.current_password_field_count
            .saturating_add(self.new_password_field_count)
            .saturating_add(self.generic_password_field_count)
    }

    #[must_use]
    pub const fn has_authentication_fields(self) -> bool {
        self.username_field_count.is_nonzero()
            || self.password_field_count().is_nonzero()
            || self.one_time_code_field_count.is_nonzero()
            || self.authenticator_setup_hint
            || self.backup_codes_hint
            || self.passkey_control_present
            || self.matching_passkey_account_count.is_nonzero()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationWorkflowSnapshot {
    pub kind: AuthenticationWorkflowKind,
    pub stage: AuthenticationWorkflowStage,
    pub action: AuthenticationWorkflowAction,
    pub current_step: AuthenticationWorkflowCurrentStep,
    pub total_steps: AuthenticationWorkflowTotalSteps,
    pub approval_requirement: AuthenticationApprovalRequirement,
    pub saved_login_capability: AuthenticationSavedLoginCapability,
    pub observation_index: AuthenticationWorkflowObservationIndex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "snapshot", rename_all = "kebab-case")]
pub enum AuthenticationWorkflowMatch {
    NoMatch,
    Rejected,
    Matched(AuthenticationWorkflowSnapshot),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationPageObservations {
    pub observations: Vec<AuthenticationPageObservation>,
}

impl TryFrom<AuthenticationWorkflowMatch> for AuthenticationWorkflowSnapshot {
    type Error = AuthenticationWorkflowSnapshotError;

    fn try_from(workflow: AuthenticationWorkflowMatch) -> Result<Self, Self::Error> {
        match workflow {
            AuthenticationWorkflowMatch::NoMatch => {
                Err(AuthenticationWorkflowSnapshotError::NotDetected)
            }
            AuthenticationWorkflowMatch::Rejected => {
                Err(AuthenticationWorkflowSnapshotError::Rejected)
            }
            AuthenticationWorkflowMatch::Matched(snapshot) => Ok(snapshot),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthenticationWorkflowSnapshotError {
    #[error("authentication workflow was not detected")]
    NotDetected,
    #[error("authentication workflow observations were rejected")]
    Rejected,
}

impl From<AuthenticationWorkflowSnapshotDraft> for AuthenticationWorkflowSnapshot {
    fn from(draft: AuthenticationWorkflowSnapshotDraft) -> Self {
        Self {
            kind: draft.kind,
            stage: draft.stage,
            action: draft.action,
            current_step: draft.progress.into(),
            total_steps: draft.progress.into(),
            approval_requirement: draft.action.into(),
            saved_login_capability: AuthenticationSavedLoginCapability::Unavailable,
            observation_index: AuthenticationWorkflowObservationIndex(0),
        }
    }
}

impl AuthenticationWorkflowSnapshot {
    const fn with_saved_login_capability(mut self) -> Self {
        if matches!(self.kind, AuthenticationWorkflowKind::Login)
            && matches!(self.stage, AuthenticationWorkflowStage::Credentials)
        {
            self.saved_login_capability = AuthenticationSavedLoginCapability::FillSavedLogin;
        }
        self
    }

    /// Apply an eligible passkey proposal without displacing an available password login.
    fn with_passkey_proposal(mut self, observation: AuthenticationWorkflowEvidence) -> Self {
        let passkey_control_present = if matches!(
            self.saved_login_capability,
            AuthenticationSavedLoginCapability::FillSavedLogin
        ) {
            AuthenticationPasskeyControlObservation::Absent
        } else {
            observation.passkey_control_present
        };
        let action = match WebsitePasskeyProposal::propose_website_passkey(WebsitePasskeyEvidence {
            workflow_kind: self.kind,
            manual_checkpoint_present: observation.manual_checkpoint_present,
            passkey_control_present,
            matching_passkey_account_count: observation.matching_passkey_account_count,
        }) {
            WebsitePasskeyProposal::None => return self,
            WebsitePasskeyProposal::UsePasskey { .. } => AuthenticationWorkflowAction::UsePasskey,
            WebsitePasskeyProposal::CreatePasskey => AuthenticationWorkflowAction::CreatePasskey,
        };
        self.action = action;
        self.approval_requirement = action.into();
        self
    }

    #[must_use]
    pub fn approval_requirement_matches_action(self) -> bool {
        self.approval_requirement == AuthenticationApprovalRequirement::from(self.action)
    }

    #[must_use]
    pub fn saved_login_capability(self) -> AuthenticationSavedLoginCapability {
        if self.matches_classifier_contract() {
            self.saved_login_capability
        } else {
            AuthenticationSavedLoginCapability::Unavailable
        }
    }
    #[must_use]
    pub fn requires_login_match_availability(self) -> bool {
        self.saved_login_capability() == AuthenticationSavedLoginCapability::FillSavedLogin
    }

    #[must_use]
    pub fn pilot_presentation_capability(self) -> AuthenticationPilotPresentationCapability {
        if !self.matches_classifier_contract()
            || !matches!(
                self.approval_requirement,
                AuthenticationApprovalRequirement::ExplicitUserApproval
            )
        {
            return AuthenticationPilotPresentationCapability::Hidden;
        }
        match self.action {
            AuthenticationWorkflowAction::ContinueWithNook
            | AuthenticationWorkflowAction::GeneratePassword
            | AuthenticationWorkflowAction::FillTotp
            | AuthenticationWorkflowAction::EnrollAuthenticator
            | AuthenticationWorkflowAction::SaveBackupCodes
            | AuthenticationWorkflowAction::UsePasskey
            | AuthenticationWorkflowAction::CreatePasskey => {
                AuthenticationPilotPresentationCapability::ProposeAction
            }
            AuthenticationWorkflowAction::TakeOver => {
                AuthenticationPilotPresentationCapability::Hidden
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn observation() -> AuthenticationPageObservation {
        AuthenticationPageObservation::default()
    }
    #[test]
    fn workflow_roundtrips_generated_numeric_enums() -> anyhow::Result<()> {
        let workflow = AuthenticationWorkflowMatch::Matched(AuthenticationWorkflowSnapshot::from(
            AuthenticationWorkflowSnapshotDraft {
                kind: AuthenticationWorkflowKind::Login,
                stage: AuthenticationWorkflowStage::Credentials,
                action: AuthenticationWorkflowAction::ContinueWithNook,
                progress: AuthenticationWorkflowProgress::LoginCredentials,
            },
        ));
        let serialized = serde_json::to_string(&workflow)?;
        let roundtrip: AuthenticationWorkflowMatch = serde_json::from_str(&serialized)?;
        assert_eq!(roundtrip, workflow);
        Ok(())
    }

    #[test]
    fn saved_login_match_availability_includes_continue_workflows() {
        let continue_with_saved_login = AuthenticationWorkflowSnapshot {
            kind: AuthenticationWorkflowKind::Login,
            stage: AuthenticationWorkflowStage::Credentials,
            action: AuthenticationWorkflowAction::ContinueWithNook,
            current_step: 1.into(),
            total_steps: 3.into(),
            approval_requirement: AuthenticationApprovalRequirement::ExplicitUserApproval,
            saved_login_capability: AuthenticationSavedLoginCapability::FillSavedLogin,
            observation_index: 0.into(),
        };

        assert!(continue_with_saved_login.requires_login_match_availability());
        assert!(
            AuthenticationWorkflowSnapshot {
                action: AuthenticationWorkflowAction::UsePasskey,
                ..continue_with_saved_login
            }
            .requires_login_match_availability()
        );
        assert!(
            AuthenticationWorkflowSnapshot {
                action: AuthenticationWorkflowAction::CreatePasskey,
                ..continue_with_saved_login
            }
            .requires_login_match_availability()
        );
        assert!(
            !AuthenticationWorkflowSnapshot {
                stage: AuthenticationWorkflowStage::Recovery,
                ..continue_with_saved_login
            }
            .requires_login_match_availability()
        );
    }

    #[test]
    fn ignores_pages_without_authentication_fields() {
        assert_eq!(
            AuthenticationWorkflowMatch::from(observation()),
            AuthenticationWorkflowMatch::NoMatch
        );
    }
    #[test]
    fn classifies_single_and_multi_page_logins() -> anyhow::Result<()> {
        let username_only = AuthenticationPageObservation {
            username_field_count: 1.into(),
            ..observation()
        };
        let login = AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(
            username_only,
        ))?;
        assert_eq!(login.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(login.action, AuthenticationWorkflowAction::ContinueWithNook);
        assert_eq!(
            (u8::from(login.current_step), u8::from(login.total_steps)),
            (1, 3)
        );
        assert_eq!(
            login.approval_requirement,
            AuthenticationApprovalRequirement::ExplicitUserApproval
        );
        let password_login = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            ..observation()
        };
        assert_eq!(
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(
                password_login
            ))?,
            AuthenticationWorkflowSnapshot::from(AuthenticationWorkflowSnapshotDraft {
                kind: AuthenticationWorkflowKind::Login,
                stage: AuthenticationWorkflowStage::Credentials,
                action: AuthenticationWorkflowAction::ContinueWithNook,
                progress: AuthenticationWorkflowProgress::LoginCredentials
            })
            .with_saved_login_capability()
        );
        Ok(())
    }
    #[test]
    fn distinguishes_signup_from_password_change() -> anyhow::Result<()> {
        let signup = AuthenticationPageObservation {
            username_field_count: 1.into(),
            new_password_field_count: 2.into(),
            ..observation()
        };
        let signup =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(signup))?;
        assert_eq!(signup.kind, AuthenticationWorkflowKind::Signup);
        assert_eq!(
            signup.action,
            AuthenticationWorkflowAction::GeneratePassword
        );
        assert_eq!(
            (u8::from(signup.current_step), u8::from(signup.total_steps)),
            (2, 5)
        );
        let password_change = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            new_password_field_count: 2.into(),
            ..observation()
        };
        let password_change = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(password_change),
        )?;
        assert_eq!(
            password_change.kind,
            AuthenticationWorkflowKind::PasswordChange
        );
        assert_eq!(
            password_change.action,
            AuthenticationWorkflowAction::GeneratePassword
        );
        assert_eq!(
            (
                u8::from(password_change.current_step),
                u8::from(password_change.total_steps)
            ),
            (2, 4)
        );
        Ok(())
    }
    #[test]
    fn signup_with_manual_checkpoint_yields_to_takeover() -> anyhow::Result<()> {
        let signup = AuthenticationPageObservation {
            username_field_count: 1.into(),
            new_password_field_count: 1.into(),
            manual_checkpoint_present: true,
            ..observation()
        };
        let snapshot =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(signup))?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Signup);
        assert_eq!(snapshot.stage, AuthenticationWorkflowStage::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        assert_eq!(
            snapshot.approval_requirement,
            AuthenticationApprovalRequirement::TakeoverRequired
        );
        Ok(())
    }
    #[test]
    fn classifies_authenticator_setup_and_verify_enrollment() -> anyhow::Result<()> {
        let setup = AuthenticationPageObservation {
            authenticator_setup_hint: true,
            ..observation()
        };
        let setup =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(setup))?;
        assert_eq!(setup.kind, AuthenticationWorkflowKind::TotpEnrollment);
        assert_eq!(setup.stage, AuthenticationWorkflowStage::Setup);
        assert_eq!(
            setup.action,
            AuthenticationWorkflowAction::EnrollAuthenticator
        );
        let verify = AuthenticationPageObservation {
            authenticator_setup_hint: true,
            one_time_code_field_count: 1.into(),
            ..observation()
        };
        let verify =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(verify))?;
        assert_eq!(verify.kind, AuthenticationWorkflowKind::TotpEnrollment);
        assert_eq!(verify.stage, AuthenticationWorkflowStage::Verification);
        assert_eq!(verify.action, AuthenticationWorkflowAction::FillTotp);
        let recovery = AuthenticationPageObservation {
            authenticator_setup_hint: true,
            backup_codes_hint: true,
            ..observation()
        };
        let recovery =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(recovery))?;
        assert_eq!(recovery.stage, AuthenticationWorkflowStage::Recovery);
        assert_eq!(
            recovery.action,
            AuthenticationWorkflowAction::SaveBackupCodes
        );
        Ok(())
    }
    #[test]
    fn enrollment_checkpoints_fail_closed_at_the_observed_step() -> anyhow::Result<()> {
        for (observation, expected_step) in [
            (
                AuthenticationPageObservation {
                    authenticator_setup_hint: true,
                    manual_checkpoint_present: true,
                    ..observation()
                },
                2,
            ),
            (
                AuthenticationPageObservation {
                    authenticator_setup_hint: true,
                    one_time_code_field_count: 1.into(),
                    manual_checkpoint_present: true,
                    ..observation()
                },
                3,
            ),
            (
                AuthenticationPageObservation {
                    backup_codes_hint: true,
                    manual_checkpoint_present: true,
                    ..observation()
                },
                4,
            ),
        ] {
            let snapshot = AuthenticationWorkflowSnapshot::try_from(
                AuthenticationWorkflowMatch::from(observation),
            )?;
            assert_eq!(snapshot.stage, AuthenticationWorkflowStage::Manual);
            assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
            assert_eq!(u8::from(snapshot.current_step), expected_step);
            assert_eq!(
                snapshot.pilot_presentation_capability(),
                AuthenticationPilotPresentationCapability::Hidden
            );
        }
        Ok(())
    }
    #[test]
    fn pilot_presentation_requires_a_complete_approved_snapshot() -> anyhow::Result<()> {
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(AuthenticationPageObservation {
                username_field_count: 1.into(),
                ..observation()
            }),
        )?;
        assert_eq!(
            snapshot.pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::ProposeAction
        );
        assert_eq!(
            AuthenticationWorkflowSnapshot {
                stage: AuthenticationWorkflowStage::Recovery,
                ..snapshot
            }
            .pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::Hidden
        );
        Ok(())
    }
    #[test]
    fn classifies_standalone_one_time_code_as_second_factor() -> anyhow::Result<()> {
        let code = AuthenticationPageObservation {
            one_time_code_field_count: 1.into(),
            ..observation()
        };
        let code =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(code))?;
        assert_eq!(code.kind, AuthenticationWorkflowKind::TotpChallenge);
        assert_eq!(code.stage, AuthenticationWorkflowStage::SecondFactor);
        assert_eq!(code.action, AuthenticationWorkflowAction::FillTotp);
        assert_eq!(
            (u8::from(code.current_step), u8::from(code.total_steps)),
            (2, 3)
        );
        Ok(())
    }
    #[test]
    fn checkpointed_standalone_one_time_code_requires_takeover() -> anyhow::Result<()> {
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(AuthenticationPageObservation {
                one_time_code_field_count: 1.into(),
                manual_checkpoint_present: true,
                ..observation()
            }),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpChallenge);
        assert_eq!(snapshot.stage, AuthenticationWorkflowStage::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        assert_eq!(
            snapshot.saved_login_capability,
            AuthenticationSavedLoginCapability::Unavailable
        );
        assert_eq!(
            snapshot.pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::Hidden
        );
        Ok(())
    }
    #[test]
    fn checkpointed_login_requires_takeover_and_hides_pilot() -> anyhow::Result<()> {
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(AuthenticationPageObservation {
                current_password_field_count: 1.into(),
                manual_checkpoint_present: true,
                ..observation()
            }),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(snapshot.stage, AuthenticationWorkflowStage::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        assert_eq!(
            snapshot.pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::Hidden
        );
        Ok(())
    }
    #[test]
    fn backup_code_link_does_not_hide_an_active_totp_challenge() -> anyhow::Result<()> {
        let code = AuthenticationPageObservation {
            one_time_code_field_count: 1.into(),
            backup_codes_hint: true,
            ..observation()
        };
        let code =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(code))?;
        assert_eq!(code.kind, AuthenticationWorkflowKind::TotpChallenge);
        assert_eq!(code.stage, AuthenticationWorkflowStage::SecondFactor);
        assert_eq!(code.action, AuthenticationWorkflowAction::FillTotp);
        Ok(())
    }
    #[test]
    fn combined_password_and_code_fields_yield_to_manual_second_factor() -> anyhow::Result<()> {
        let combined = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            one_time_code_field_count: 1.into(),
            ..observation()
        };
        let snapshot =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(combined))?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpChallenge);
        assert_eq!(snapshot.stage, AuthenticationWorkflowStage::SecondFactor);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        Ok(())
    }
    #[test]
    fn generic_multi_password_forms_never_offer_login_fill() -> anyhow::Result<()> {
        let ambiguous = AuthenticationPageObservation {
            username_field_count: 1.into(),
            generic_password_field_count: 2.into(),
            ..observation()
        };
        let snapshot =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(ambiguous))?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        Ok(())
    }
    #[test]
    fn current_plus_generic_password_forms_never_offer_login_fill() -> anyhow::Result<()> {
        let ambiguous_change = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            generic_password_field_count: 1.into(),
            ..observation()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(ambiguous_change),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        Ok(())
    }
    #[test]
    fn separate_login_form_takes_precedence_over_signup_or_password_reset() -> anyhow::Result<()> {
        let signup = AuthenticationPageObservation {
            username_field_count: 1.into(),
            new_password_field_count: 1.into(),
            ..observation()
        };
        let login = AuthenticationPageObservation {
            username_field_count: 1.into(),
            current_password_field_count: 1.into(),
            ..observation()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&[
                signup, login,
            ]),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(
            snapshot.action,
            AuthenticationWorkflowAction::ContinueWithNook
        );
        assert_eq!(u32::from(snapshot.observation_index), 1);
        Ok(())
    }
    #[test]
    fn ranks_form_observations_for_bounded_host_scans() {
        let username = AuthenticationPageObservation {
            username_field_count: 1.into(),
            ..observation()
        };
        let signup = AuthenticationPageObservation {
            new_password_field_count: 1.into(),
            ..observation()
        };
        let generic_login = AuthenticationPageObservation {
            generic_password_field_count: 1.into(),
            ..observation()
        };
        let current_login = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            ..observation()
        };
        let code = AuthenticationPageObservation {
            one_time_code_field_count: 1.into(),
            ..observation()
        };
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::from(username)),
            1
        );
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::from(signup)),
            2
        );
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::from(generic_login)),
            3
        );
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::from(current_login)),
            4
        );
        assert_eq!(
            u8::from(AuthenticationFormObservationPriority::from(code)),
            5
        );
    }

    #[test]
    fn active_totp_takes_precedence_over_unrelated_signup() -> anyhow::Result<()> {
        let signup = AuthenticationPageObservation {
            username_field_count: 1.into(),
            new_password_field_count: 1.into(),
            ..observation()
        };
        let code = AuthenticationPageObservation {
            one_time_code_field_count: 1.into(),
            ..observation()
        };

        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&[
                signup, code,
            ]),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpChallenge);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::FillTotp);
        assert_eq!(u32::from(snapshot.observation_index), 1);
        Ok(())
    }

    #[test]
    fn apple_identifier_first_login_with_matching_passkeys_proposes_use() -> anyhow::Result<()> {
        let login = AuthenticationPageObservation {
            username_field_count: 1.into(),
            passkey_control_present: true,
            matching_passkey_account_count: 2.into(),
            ..observation()
        };
        let snapshot =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(login))?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::UsePasskey);
        assert_eq!(
            snapshot.saved_login_capability,
            AuthenticationSavedLoginCapability::FillSavedLogin
        );
        assert_eq!(
            snapshot.approval_requirement,
            AuthenticationApprovalRequirement::ExplicitUserApproval
        );
        Ok(())
    }

    #[test]
    fn apple_passkey_alternative_preserves_saved_login_fill() -> anyhow::Result<()> {
        let login = AuthenticationPageObservation {
            username_field_count: 1.into(),
            passkey_control_present: true,
            ..observation()
        };
        let snapshot =
            AuthenticationWorkflowSnapshot::try_from(AuthenticationWorkflowMatch::from(login))?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(
            snapshot.action,
            AuthenticationWorkflowAction::ContinueWithNook
        );
        assert_eq!(
            snapshot.saved_login_capability,
            AuthenticationSavedLoginCapability::FillSavedLogin
        );
        Ok(())
    }

    #[test]
    fn passkey_only_control_classifies_as_login_create() -> anyhow::Result<()> {
        let passkey_only = AuthenticationPageObservation {
            passkey_control_present: true,
            ..observation()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(passkey_only),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::CreatePasskey);
        assert_eq!(
            snapshot.saved_login_capability,
            AuthenticationSavedLoginCapability::Unavailable
        );
        Ok(())
    }

    #[test]
    fn manual_passkey_only_login_yields_to_manual_takeover() -> anyhow::Result<()> {
        let passkey_only = AuthenticationPageObservation {
            passkey_control_present: true,
            manual_checkpoint_present: true,
            ..observation()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::from(passkey_only),
        )?;
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::Login);
        assert_eq!(snapshot.stage, AuthenticationWorkflowStage::Manual);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::TakeOver);
        Ok(())
    }

    #[test]
    fn matching_passkeys_prefer_use_over_password_continue_candidate() -> anyhow::Result<()> {
        let password_login = AuthenticationPageObservation {
            current_password_field_count: 1.into(),
            ..observation()
        };
        let passkey_login = AuthenticationPageObservation {
            passkey_control_present: true,
            matching_passkey_account_count: 1.into(),
            ..observation()
        };
        let snapshot = AuthenticationWorkflowSnapshot::try_from(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(&[
                password_login,
                passkey_login,
            ]),
        )?;
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::UsePasskey);
        assert_eq!(u32::from(snapshot.observation_index), 1);
        Ok(())
    }
}

pub use enrollment::AuthenticationEnrollmentObservation;

pub use observation_facts::AuthenticationBackupCodesEvidence;

mod evidence;
use evidence::AuthenticationWorkflowEvidence;

mod progress;
use progress::AuthenticationWorkflowSnapshotDraft;
pub use progress::{AuthenticationWorkflowProgress, AuthenticatorEnrollmentProgress};

mod activity_presentation;
mod login_checklist;
pub use activity_presentation::{
    AuthenticationDisplayProgress, AuthenticationWorkflowActivity,
    PasswordWorkflowActivityEvidence, PasswordWorkflowActivityPresentation,
};
pub use login_checklist::{
    AuthenticationLoginChecklistActivity, AuthenticationLoginChecklistMessageKey,
    AuthenticationLoginChecklistObservation, AuthenticationLoginChecklistOutcomePolling,
    AuthenticationLoginChecklistPresentation, AuthenticationLoginChecklistProjection,
    AuthenticationLoginChecklistResult, AuthenticationLoginChecklistRow,
    AuthenticationLoginChecklistRowState, AuthenticationLoginChecklistState,
    AuthenticationLoginChecklistStatus, AuthenticationLoginChecklistStep,
};

pub use observation_facts::{
    ApprovedAuthenticationWorkflowDecision, ApprovedAuthenticationWorkflowRevalidation,
};
