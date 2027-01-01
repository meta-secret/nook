use super::AuthenticationFieldObservationFacts;
#[derive(Clone, Copy)]
pub(super) enum PasskeyFieldContext {
    Unobserved,
    Observed(AuthenticationFieldObservationFacts),
}
use crate::PasskeyControlMarking;

use crate::page_field_classification::{
    AuthenticationAdvanceControlObservation, PasskeyControlDecision,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthenticationPasskeyControlObservation {
    #[default]
    Absent,
    Present,
}

/// How the browser identified one bounded passkey control candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "observation", rename_all = "kebab-case")]
pub enum AuthenticationDetailedPasskeyControlCandidateObservation {
    Labeled(AuthenticationAdvanceControlObservation),
    ExplicitlyMarked(AuthenticationAdvanceControlObservation),
}

impl<'a> From<&'a AuthenticationDetailedPasskeyControlCandidateObservation>
    for &'a AuthenticationAdvanceControlObservation
{
    fn from(candidate: &'a AuthenticationDetailedPasskeyControlCandidateObservation) -> Self {
        match candidate {
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(observation)
            | AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked(
                observation,
            ) => observation,
        }
    }
}

impl AuthenticationDetailedPasskeyControlCandidateObservation {
    fn is_safe(&self) -> bool {
        <&AuthenticationAdvanceControlObservation>::from(self)
            .classify_authentication_passkey_control(if matches!(self, Self::ExplicitlyMarked(_)) {
                PasskeyControlMarking::Explicit
            } else {
                PasskeyControlMarking::Implicit
            })
            == PasskeyControlDecision::Assertion
    }
}

/// Validate one bounded passkey candidate before binding it to a DOM control.
impl AuthenticationDetailedPasskeyControlCandidateObservation {
    #[must_use]
    pub fn authentication_passkey_control_candidate_is_safe(&self) -> bool {
        let candidate = self;
        candidate.is_safe()
    }
}

/// Validate detailed passkey evidence before enriching it with vault metadata.
impl AuthenticationDetailedPasskeyControlObservation {
    #[must_use]
    pub fn authentication_passkey_control_evidence_is_safe(&self) -> bool {
        let evidence = self;
        evidence.is_safe()
    }
}

/// Detailed browser evidence for the passkey control selected by the host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "observation", rename_all = "kebab-case")]
pub enum AuthenticationDetailedPasskeyControlObservation {
    #[default]
    Absent,
    Observed(AuthenticationAdvanceControlObservation),
    /// The browser observed the dedicated non-secret passkey marker on this control.
    ExplicitlyMarked(AuthenticationAdvanceControlObservation),
    /// Every passkey candidate observed in the bounded authentication scope.
    Candidates(Vec<AuthenticationDetailedPasskeyControlCandidateObservation>),
}

impl AuthenticationDetailedPasskeyControlObservation {
    pub(super) fn is_bounded(&self) -> bool {
        matches!(self, Self::Absent)
            || matches!(self, Self::Observed(observation) | Self::ExplicitlyMarked(observation) if observation.is_bounded())
            || matches!(self, Self::Candidates(candidates)
                if !candidates.is_empty()
                    && candidates.len() <= crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize
                    && candidates.iter().all(|candidate| <&AuthenticationAdvanceControlObservation>::from(candidate).is_bounded()))
    }

    pub(super) fn is_safe(&self) -> bool {
        self.is_safe_for_fields(PasskeyFieldContext::Unobserved)
    }

    pub(super) fn is_safe_for_fields(&self, fields: PasskeyFieldContext) -> bool {
        if !self.is_bounded() {
            return false;
        }
        let compatible = |observation: &AuthenticationAdvanceControlObservation| match fields {
            PasskeyFieldContext::Unobserved => true,
            PasskeyFieldContext::Observed(fields) => {
                fields.is_compatible_with_detailed_control(observation)
            }
        };
        matches!(
            self,
            Self::Observed(observation)
                if compatible(observation)
                    && (observation).classify_authentication_passkey_control(PasskeyControlMarking::Implicit) == PasskeyControlDecision::Assertion
        ) || matches!(
            self,
            Self::ExplicitlyMarked(observation)
                if compatible(observation)
                    && (observation).classify_authentication_passkey_control(PasskeyControlMarking::Explicit) == PasskeyControlDecision::Assertion
        ) || matches!(
            self,
            Self::Candidates(candidates)
                if candidates.iter().any(|candidate| {
                    compatible(<&AuthenticationAdvanceControlObservation>::from(candidate)) && candidate.is_safe()
                })
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthenticationUsernameEvidence, PageControlActionability, PageControlOwnership,
        PageControlSemantics, PageControlSubmissionDestinationSource, PageControlSubmissionMethod,
    };

    fn passkey_control(label: &str) -> AuthenticationAdvanceControlObservation {
        AuthenticationAdvanceControlObservation {
            actionability: PageControlActionability::Actionable,
            ownership: PageControlOwnership::LocallyScoped,
            semantics: PageControlSemantics::Activation,
            authentication_username: AuthenticationUsernameEvidence::Explicit,
            password_field_count: 0.into(),
            new_password_field_count: 0.into(),
            one_time_code_field_count: 0.into(),
            semantic_submit_control_count: 0.into(),
            source_origin: "https://login.example.test".to_owned(),
            form_identity: "login-form".to_owned(),
            destination_identity: "https://login.example.test/auth/login".to_owned(),
            label: label.to_owned(),
            machine_identity: String::new(),
            submission_method: PageControlSubmissionMethod::Absent,
            submission_destination_source: PageControlSubmissionDestinationSource::Omitted,
        }
    }

    #[test]
    fn passkey_candidate_kind_controls_label_policy_without_weakening_route_vetoes() {
        let labeled = AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(
            passkey_control("Use passkey"),
        );
        assert!(labeled.authentication_passkey_control_candidate_is_safe());

        let explicitly_marked =
            AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked(
                passkey_control("Continue"),
            );
        assert!(explicitly_marked.authentication_passkey_control_candidate_is_safe());

        let mut unsafe_route = passkey_control("Use passkey");
        unsafe_route.destination_identity = "https://login.example.test/register".to_owned();
        let unsafe_candidate =
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(unsafe_route);
        assert!(!unsafe_candidate.authentication_passkey_control_candidate_is_safe());

        let mut get_submitter = passkey_control("Use passkey");
        get_submitter.submission_method = PageControlSubmissionMethod::Get;
        get_submitter.password_field_count = 1.into();
        assert!(
            !AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(get_submitter)
                .authentication_passkey_control_candidate_is_safe()
        );
        let mut dialog_submitter = passkey_control("Use passkey");
        dialog_submitter.submission_method = PageControlSubmissionMethod::Dialog;
        assert!(
            !AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(dialog_submitter)
                .authentication_passkey_control_candidate_is_safe()
        );
    }

    #[test]
    fn explicitly_marked_passkey_candidates_retain_destructive_machine_identity_vetoes() {
        let mut observation = passkey_control("Continue");
        observation.machine_identity = "delete-account =".to_owned();
        let candidate =
            AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked(observation);

        assert!(!candidate.authentication_passkey_control_candidate_is_safe());
    }

    #[test]
    fn explicitly_marked_passkey_candidates_retain_destructive_label_vetoes() {
        for label in ["Delete passkey", "Remove security key", "Revoke device"] {
            let candidate =
                AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked(
                    passkey_control(label),
                );
            assert!(!candidate.authentication_passkey_control_candidate_is_safe());
        }
    }

    #[test]
    fn passkey_candidates_require_authentication_context() {
        let mut observation = passkey_control("Use passkey");
        observation.authentication_username = AuthenticationUsernameEvidence::Absent;
        observation.form_identity.clear();
        observation.destination_identity = "https://login.example.test/".to_owned();
        let candidate =
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(observation);

        assert!(!candidate.authentication_passkey_control_candidate_is_safe());
    }

    #[test]
    fn explicitly_marked_enrollment_and_device_management_controls_are_rejected() {
        for label in [
            "Add passkey",
            "Create passkey",
            "Add a security key",
            "Set up security key",
            "Add hardware key",
            "Set up Touch ID",
            "Enable Face ID",
            "Configure Windows Hello",
            "Enable passkey",
            "Enroll passkey",
            "Manage devices",
        ] {
            let candidate =
                AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked(
                    passkey_control(label),
                );
            assert!(!candidate.authentication_passkey_control_candidate_is_safe());
        }
    }

    #[test]
    fn same_origin_passkey_authentication_routes_are_accepted() {
        for destination in [
            "https://login.example.test/auth/passkey",
            "https://login.example.test/webauthn/login",
        ] {
            let mut observation = passkey_control("Use passkey");
            observation.destination_identity = destination.to_owned();
            let candidate =
                AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(observation);
            assert!(
                candidate.authentication_passkey_control_candidate_is_safe(),
                "{destination}"
            );
        }
    }

    #[test]
    fn same_origin_passkey_enrollment_routes_are_rejected() {
        for destination in [
            "https://login.example.test/auth/passkey/create",
            "https://login.example.test/auth/passkey/enroll",
            "https://login.example.test/auth/passkey/setup",
            "https://login.example.test/webauthn/enable",
            "https://login.example.test/auth/security-key/create",
            "https://login.example.test/auth/fido2/create",
            "https://login.example.test/auth/hardware-key/enroll",
        ] {
            let mut observation = passkey_control("Use passkey");
            observation.destination_identity = destination.to_owned();
            let candidate =
                AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(observation);
            assert!(
                !candidate.authentication_passkey_control_candidate_is_safe(),
                "{destination}"
            );
        }
    }

    #[test]
    fn passkey_label_aliases_reject_matching_enrollment_routes() {
        for (label, destination) in [
            (
                "Use security key",
                "https://login.example.test/auth/security-key/create",
            ),
            ("Use FIDO", "https://login.example.test/auth/fido2/create"),
        ] {
            let mut observation = passkey_control(label);
            observation.destination_identity = destination.to_owned();
            let candidate =
                AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(observation);
            assert!(
                !candidate.authentication_passkey_control_candidate_is_safe(),
                "{label} {destination}"
            );
        }
    }

    #[test]
    fn new_password_passkey_ceremonies_require_explicit_login_assertion_routes() {
        let mut signup = passkey_control("Use passkey");
        signup.new_password_field_count = 1.into();
        signup.form_identity = "auth-form".to_owned();
        signup.destination_identity = "https://login.example.test/auth/passkey".to_owned();
        assert!(
            !AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(signup.clone())
                .authentication_passkey_control_candidate_is_safe()
        );
        assert!(
            !AuthenticationDetailedPasskeyControlCandidateObservation::ExplicitlyMarked({
                let mut marked = signup;
                marked.label = "Continue".to_owned();
                marked
            })
            .authentication_passkey_control_candidate_is_safe()
        );

        let mut assertion = passkey_control("Use passkey");
        assertion.new_password_field_count = 1.into();
        assertion.destination_identity = "https://login.example.test/webauthn/login".to_owned();
        assert!(
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(assertion)
                .authentication_passkey_control_candidate_is_safe()
        );
    }

    #[test]
    fn oversized_candidate_evidence_fails_before_selecting_a_safe_candidate() {
        let candidate = AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(
            passkey_control("Use passkey"),
        );
        let evidence = AuthenticationDetailedPasskeyControlObservation::Candidates(vec![
            candidate;
            crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT as usize
                + 1
        ]);

        assert!(!evidence.authentication_passkey_control_evidence_is_safe());
    }
}
