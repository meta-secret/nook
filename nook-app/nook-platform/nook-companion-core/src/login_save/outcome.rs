//! Eligibility to offer an explicit save for an observed submitted login.
//!
//! This is evidence of a submitted flow leaving authentication, not proof of
//! server authentication. Browser binding, unlocked vault authority, and explicit
//! Save consent remain required at the write boundary.

use crate::AuthenticationWorkflowKind;
use crate::{
    AuthenticationControlText, AuthenticationOutcomeElapsedMilliseconds,
    AuthenticationOutcomeObservation, AuthenticationOutcomeTimeoutMilliseconds,
    DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS, MAX_AUTHENTICATION_CONTROL_TEXT_BYTES,
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use tsify::Tsify;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(LoginObservationErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a login observation was refused, without its content.")]
pub enum LoginObservationError {
    #[error("login submission context is invalid")]
    InvalidSubmissionContext,
    #[error("login event target index is invalid")]
    InvalidTargetField,
    #[error("login control label exceeds the observation bound")]
    ControlLabelTooLong,
    #[error("login observation contains too many controls")]
    TooManyControls,
    #[error("login observation contains too many fields")]
    TooManyFields,
    #[error("login field metadata exceeds the observation bound")]
    FieldMetadataTooLong,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct LoginControlLabel(String);

impl TryFrom<String> for LoginControlLabel {
    type Error = LoginObservationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.len() {
            length if length > MAX_AUTHENTICATION_CONTROL_TEXT_BYTES => {
                Err(LoginObservationError::ControlLabelTooLong)
            }
            _ => Ok(Self(value)),
        }
    }
}

pub(super) enum LoginControlBinding<'a> {
    Identified(&'a crate::AuthenticationAdvanceControlObservation),
    Mismatched,
}

pub(super) enum LoginControlWording {
    Present,
    Absent,
}

impl LoginControlLabel {
    pub(super) fn bind<'a>(
        &self,
        control: &'a crate::AuthenticationAdvanceControlObservation,
    ) -> LoginControlBinding<'a> {
        let Self(label) = self;
        match control {
            observed if &observed.label == label => LoginControlBinding::Identified(observed),
            _ => LoginControlBinding::Mismatched,
        }
    }

    pub(super) fn wording(&self, words: &[&str]) -> LoginControlWording {
        let Self(label) = self;
        let normalized = AuthenticationControlText::from(label.as_str()).expand_identity_text();
        match AuthenticationControlText::from(normalized.as_str()) {
            text if text.contains_any_word(words) => LoginControlWording::Present,
            _ => LoginControlWording::Absent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumString)]
pub(crate) enum LoginControlSemantics {
    #[strum(
        serialize = "sign in",
        serialize = "signin",
        serialize = "sign on",
        serialize = "signon",
        serialize = "log in",
        serialize = "login",
        serialize = "log on",
        serialize = "logon"
    )]
    SubmitLogin,
    #[strum(
        serialize = "sign out",
        serialize = "signout",
        serialize = "sign off",
        serialize = "log out",
        serialize = "logout",
        serialize = "log off"
    )]
    SignOut,
    #[strum(disabled)]
    Other,
}

impl From<&LoginControlLabel> for LoginControlSemantics {
    fn from(label: &LoginControlLabel) -> Self {
        let LoginControlLabel(value) = label;
        let normalized = AuthenticationControlText::from(value.as_str()).expand_identity_text();
        normalized.parse().unwrap_or(Self::Other)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSubmissionPresence {
    Captured,
    Absent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginAuthFieldPresence {
    Present,
    Absent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSubmissionOrigin {
    SameOrigin,
    ChangedOrigin,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSubmissionTransition {
    None,
    SameDocumentMutation,
    SameDocumentNavigation,
    DocumentNavigation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginManualCheckpoint {
    Clear,
    Pending,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum LoginSaveEligibility {
    Eligible,
    Waiting,
    Rejected,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct LoginSaveOutcomeDecision {
    pub eligibility: LoginSaveEligibility,
}

/// Current-runtime non-secret contract. Every field is required; no persisted
/// credential or vault schema changes. Consumers must roll out with this export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct LoginSaveOutcomeObservation {
    pub observation: AuthenticationOutcomeObservation,
    pub captured_workflow: crate::AuthenticationWorkflowKind,
    pub submission: LoginSubmissionPresence,
    pub origin: LoginSubmissionOrigin,
    pub initial_auth_fields: LoginAuthFieldPresence,
    pub transition: LoginSubmissionTransition,
    pub checkpoint: LoginManualCheckpoint,
    pub no_auth_elapsed_ms: AuthenticationOutcomeElapsedMilliseconds,
    pub baseline_controls: Vec<LoginControlLabel>,
    pub current_controls: Vec<LoginControlLabel>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthenticatedControlEvidence {
    Present,
    Absent,
}

impl TryFrom<&[LoginControlLabel]> for AuthenticatedControlEvidence {
    type Error = LoginObservationError;

    fn try_from(controls: &[LoginControlLabel]) -> Result<Self, Self::Error> {
        if let 65.. = controls.len() {
            return Err(LoginObservationError::TooManyControls);
        }
        let true = controls.iter().any(|control| {
            matches!(
                LoginControlSemantics::from(control),
                LoginControlSemantics::SignOut
            )
        }) else {
            return Ok(Self::Absent);
        };
        Ok(Self::Present)
    }
}

enum LoginObservedError {
    Present,
    Absent,
}

enum LoginFrameContext {
    TopLevel,
    Embedded,
}

struct LoginPageEvidence {
    auth_fields: LoginAuthFieldPresence,
    error: LoginObservedError,
    frame: LoginFrameContext,
}

impl From<&AuthenticationOutcomeObservation> for LoginPageEvidence {
    fn from(observation: &AuthenticationOutcomeObservation) -> Self {
        Self {
            auth_fields: match observation {
                AuthenticationOutcomeObservation {
                    auth_fields_present: true,
                    ..
                } => LoginAuthFieldPresence::Present,
                AuthenticationOutcomeObservation {
                    auth_fields_present: false,
                    ..
                } => LoginAuthFieldPresence::Absent,
            },
            error: match observation {
                AuthenticationOutcomeObservation {
                    error_marker_present: true,
                    ..
                } => LoginObservedError::Present,
                AuthenticationOutcomeObservation {
                    error_marker_present: false,
                    ..
                } => LoginObservedError::Absent,
            },
            frame: match observation {
                AuthenticationOutcomeObservation {
                    in_iframe: true, ..
                } => LoginFrameContext::Embedded,
                AuthenticationOutcomeObservation {
                    in_iframe: false, ..
                } => LoginFrameContext::TopLevel,
            },
        }
    }
}

/// Only stable, captured, same-origin submissions may use navigation or
/// newly appeared authenticated controls as success evidence.
enum LoginSaveProgress {
    Rejected,
    Waiting(AuthenticationOutcomeElapsedMilliseconds),
    Navigation(LoginSubmissionNavigation),
    Mutation(StableLoginMutation),
}

enum LoginSubmissionNavigation {
    Document,
    SameDocument,
}

struct StableLoginMutation {
    baseline: AuthenticatedControlEvidence,
    current: AuthenticatedControlEvidence,
    elapsed: AuthenticationOutcomeElapsedMilliseconds,
}

impl TryFrom<&LoginSaveOutcomeObservation> for LoginSaveProgress {
    type Error = LoginObservationError;

    fn try_from(wire: &LoginSaveOutcomeObservation) -> Result<Self, Self::Error> {
        // Bound both external lists even on paths that do not use their contents.
        let baseline = AuthenticatedControlEvidence::try_from(wire.baseline_controls.as_slice())?;
        let current = AuthenticatedControlEvidence::try_from(wire.current_controls.as_slice())?;
        let page = LoginPageEvidence::from(&wire.observation);
        let elapsed = wire.observation.elapsed_ms;

        match wire.captured_workflow {
            AuthenticationWorkflowKind::Login | AuthenticationWorkflowKind::Signup => {}
            AuthenticationWorkflowKind::PasswordChange
            | AuthenticationWorkflowKind::TotpChallenge
            | AuthenticationWorkflowKind::TotpEnrollment
            | AuthenticationWorkflowKind::Manual => return Ok(Self::Rejected),
        }
        match wire.no_auth_elapsed_ms.cmp(&elapsed) {
            Ordering::Greater => return Ok(Self::Rejected),
            Ordering::Less | Ordering::Equal => {}
        }
        match wire.origin {
            LoginSubmissionOrigin::ChangedOrigin => return Ok(Self::Rejected),
            LoginSubmissionOrigin::SameOrigin => {}
        }
        match page.error {
            LoginObservedError::Present => return Ok(Self::Rejected),
            LoginObservedError::Absent => {}
        }
        match wire.submission {
            LoginSubmissionPresence::Absent => return Ok(Self::Waiting(elapsed)),
            LoginSubmissionPresence::Captured => {}
        }
        match wire.initial_auth_fields {
            LoginAuthFieldPresence::Absent => return Ok(Self::Waiting(elapsed)),
            LoginAuthFieldPresence::Present => {}
        }
        match wire.checkpoint {
            LoginManualCheckpoint::Pending => return Ok(Self::Waiting(elapsed)),
            LoginManualCheckpoint::Clear => {}
        }
        match page.auth_fields {
            LoginAuthFieldPresence::Present => return Ok(Self::Waiting(elapsed)),
            LoginAuthFieldPresence::Absent => {}
        }
        match wire.no_auth_elapsed_ms {
            stable if stable.has_reached(LoginSaveOutcomeObservation::STABILITY_DELAY_MS) => {}
            _ => return Ok(Self::Waiting(elapsed)),
        }
        match page.frame {
            LoginFrameContext::Embedded => return Ok(Self::Waiting(elapsed)),
            LoginFrameContext::TopLevel => {}
        }

        Ok(match wire.transition {
            LoginSubmissionTransition::None => Self::Waiting(elapsed),
            LoginSubmissionTransition::DocumentNavigation => {
                Self::Navigation(LoginSubmissionNavigation::Document)
            }
            LoginSubmissionTransition::SameDocumentNavigation => {
                Self::Navigation(LoginSubmissionNavigation::SameDocument)
            }
            LoginSubmissionTransition::SameDocumentMutation => {
                Self::Mutation(StableLoginMutation {
                    baseline,
                    current,
                    elapsed,
                })
            }
        })
    }
}

impl LoginSaveOutcomeObservation {
    pub const STABILITY_DELAY_MS: AuthenticationOutcomeTimeoutMilliseconds =
        AuthenticationOutcomeTimeoutMilliseconds::STABILITY_DELAY;

    pub fn classify(&self) -> Result<LoginSaveOutcomeDecision, LoginObservationError> {
        Ok(LoginSaveProgress::try_from(self)?.into())
    }
}

impl From<LoginSaveProgress> for LoginSaveOutcomeDecision {
    fn from(progress: LoginSaveProgress) -> Self {
        let eligibility = match progress {
            LoginSaveProgress::Rejected => LoginSaveEligibility::Rejected,
            LoginSaveProgress::Navigation(
                LoginSubmissionNavigation::Document | LoginSubmissionNavigation::SameDocument,
            )
            | LoginSaveProgress::Mutation(StableLoginMutation {
                baseline: AuthenticatedControlEvidence::Absent,
                current: AuthenticatedControlEvidence::Present,
                ..
            }) => LoginSaveEligibility::Eligible,
            LoginSaveProgress::Waiting(elapsed)
            | LoginSaveProgress::Mutation(
                StableLoginMutation {
                    baseline: AuthenticatedControlEvidence::Present,
                    current:
                        AuthenticatedControlEvidence::Absent | AuthenticatedControlEvidence::Present,
                    elapsed,
                }
                | StableLoginMutation {
                    baseline: AuthenticatedControlEvidence::Absent,
                    current: AuthenticatedControlEvidence::Absent,
                    elapsed,
                },
            ) => {
                if elapsed.has_reached(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS) {
                    LoginSaveEligibility::Expired
                } else {
                    LoginSaveEligibility::Waiting
                }
            }
        };
        Self { eligibility }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;

    struct Fixture;

    impl Fixture {
        fn successful_transition() -> Result<LoginSaveOutcomeObservation, LoginObservationError> {
            Ok(LoginSaveOutcomeObservation {
                observation: AuthenticationOutcomeObservation {
                    same_document_mutation: true,
                    elapsed_ms: 1_000.into(),
                    ..Default::default()
                },
                submission: LoginSubmissionPresence::Captured,
                captured_workflow: AuthenticationWorkflowKind::Login,
                origin: LoginSubmissionOrigin::SameOrigin,
                no_auth_elapsed_ms: 750.into(),
                initial_auth_fields: LoginAuthFieldPresence::Present,
                transition: LoginSubmissionTransition::SameDocumentMutation,
                checkpoint: LoginManualCheckpoint::Clear,
                baseline_controls: vec![LoginControlLabel::try_from("Sign in".to_owned())?],
                current_controls: vec![LoginControlLabel::try_from("Sign Out".to_owned())?],
            })
        }
    }

    #[test]
    fn navigation_requires_new_authenticated_ui_and_disappearing_authentication()
    -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        observed.transition = LoginSubmissionTransition::DocumentNavigation;
        observed.observation.same_document_mutation = false;
        observed.observation.navigated_away_from_auth_path = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        observed.current_controls.clear();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        Ok(())
    }

    #[test]
    fn typing_fill_disabled_replaced_or_toggled_inputs_do_not_prove_a_login() -> anyhow::Result<()>
    {
        let mut observed = Fixture::successful_transition()?;
        observed.submission = LoginSubmissionPresence::Absent;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.submission = LoginSubmissionPresence::Captured;
        observed.transition = LoginSubmissionTransition::None;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.transition = LoginSubmissionTransition::SameDocumentMutation;
        observed.observation.auth_fields_present = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.observation.auth_fields_present = false;
        observed.initial_auth_fields = LoginAuthFieldPresence::Absent;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        Ok(())
    }

    #[test]
    fn otp_captcha_manual_checkpoint_and_errors_veto_save() -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        observed.checkpoint = LoginManualCheckpoint::Pending;
        observed.observation.success_marker_present = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.checkpoint = LoginManualCheckpoint::Clear;
        observed.observation.error_marker_present = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        observed.observation.success_marker_present = false;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        observed.current_controls.clear();
        observed.checkpoint = LoginManualCheckpoint::Pending;
        observed.observation.elapsed_ms = 8_000.into();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        Ok(())
    }

    #[test]
    fn late_evidence_and_generic_iframe_observations_remain_unavailable() -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        observed.observation.elapsed_ms = 8_000.into();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        observed.current_controls.clear();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Expired
        );
        observed.observation.elapsed_ms = 1_000.into();
        observed.observation.in_iframe = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        for elapsed in [750, 1_000, 8_000] {
            observed.observation.elapsed_ms = elapsed.into();
            observed.no_auth_elapsed_ms = 750.into();
            for marker in [false, true] {
                observed.observation.success_marker_present = marker;
                assert_eq!(
                    observed.classify()?.eligibility,
                    match elapsed {
                        8_000 => LoginSaveEligibility::Expired,
                        _ => LoginSaveEligibility::Waiting,
                    }
                );
            }
        }
        observed.observation.elapsed_ms = 1_000.into();
        observed.observation.in_iframe = false;
        observed.observation.success_marker_present = true;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        Ok(())
    }

    #[test]
    fn already_present_marker_cannot_admit_pure_removal_or_uncorroborated_mutation()
    -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        observed.observation.success_marker_present = true;
        observed.current_controls.clear();
        for transition in [
            LoginSubmissionTransition::None,
            LoginSubmissionTransition::SameDocumentMutation,
        ] {
            observed.transition = transition;
            for elapsed in [1_000, 8_000] {
                observed.observation.elapsed_ms = elapsed.into();
                assert_eq!(
                    observed.classify()?.eligibility,
                    match elapsed {
                        8_000 => LoginSaveEligibility::Expired,
                        _ => LoginSaveEligibility::Waiting,
                    }
                );
            }
        }
        observed.observation.elapsed_ms = 1_000.into();
        observed.current_controls = vec![LoginControlLabel::try_from("Sign out".to_owned())?];
        observed.baseline_controls = observed.current_controls.clone();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.current_controls.clear();
        observed.transition = LoginSubmissionTransition::SameDocumentNavigation;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        Ok(())
    }

    #[test]
    fn bounded_control_labels_require_semantic_actions() -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        for label in [
            "Logged out",
            "Sign out information",
            "My account",
            "Account balance",
            "Do not log out",
        ] {
            observed.current_controls = vec![LoginControlLabel::try_from(label.to_owned())?];
            assert_eq!(
                observed.classify()?.eligibility,
                LoginSaveEligibility::Waiting
            );
        }
        observed.current_controls = vec![LoginControlLabel::try_from(" LOG-OFF ".to_owned())?];
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        observed.origin = LoginSubmissionOrigin::ChangedOrigin;
        observed.current_controls = vec![LoginControlLabel::try_from("Sign out".to_owned())?; 65];
        assert_eq!(
            observed.classify(),
            Err(LoginObservationError::TooManyControls)
        );
        observed.baseline_controls = mem::take(&mut observed.current_controls);
        assert_eq!(
            observed.classify(),
            Err(LoginObservationError::TooManyControls)
        );
        assert_eq!(
            LoginControlLabel::try_from("x".repeat(513)),
            Err(LoginObservationError::ControlLabelTooLong)
        );
        Ok(())
    }

    #[test]
    fn stability_and_original_capture_timing_are_required() -> anyhow::Result<()> {
        let mut observed = Fixture::successful_transition()?;
        observed.no_auth_elapsed_ms = 749.into();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Waiting
        );
        observed.no_auth_elapsed_ms = 1_001.into();
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        observed.no_auth_elapsed_ms = 750.into();
        observed.origin = LoginSubmissionOrigin::ChangedOrigin;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        observed.origin = LoginSubmissionOrigin::SameOrigin;
        observed.captured_workflow = AuthenticationWorkflowKind::Signup;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Eligible
        );
        observed.captured_workflow = AuthenticationWorkflowKind::PasswordChange;
        assert_eq!(
            observed.classify()?.eligibility,
            LoginSaveEligibility::Rejected
        );
        Ok(())
    }
}
