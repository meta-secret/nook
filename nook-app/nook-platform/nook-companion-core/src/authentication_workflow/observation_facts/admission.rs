use super::{
    AuthenticationManualCheckpoint, AuthenticationPageObservation,
    AuthenticationPageObservationFacts,
};

/// Only a bounded input with progression or authenticated fill context contributes
/// a ranked workflow. The caller retains its position even when it contributes none.
struct AdmittedWorkflowFacts<'a>(&'a AuthenticationPageObservationFacts);

impl<'a> TryFrom<&'a AuthenticationPageObservationFacts> for AdmittedWorkflowFacts<'a> {
    type Error = crate::AuthenticationWorkflowSnapshotError;

    fn try_from(facts: &'a AuthenticationPageObservationFacts) -> Result<Self, Self::Error> {
        match facts {
            page if !page.is_bounded() => Err(Self::Error::Rejected),
            page if page.has_progression()
                || page
                    .ceremony
                    .authentication_context
                    .is_authenticated(page.fields) =>
            {
                Ok(Self(page))
            }
            _ => Err(Self::Error::NotDetected),
        }
    }
}

impl From<AdmittedWorkflowFacts<'_>> for AuthenticationPageObservation {
    fn from(AdmittedWorkflowFacts(facts): AdmittedWorkflowFacts<'_>) -> Self {
        facts.project_fields()
    }
}

impl AuthenticationPageObservationFacts {
    /// Fill eligibility does not grant permission to advance or submit the page.
    pub(super) fn workflow_observation(&self) -> AuthenticationPageObservation {
        use crate::AuthenticationWorkflowSnapshotError::{NotDetected, Rejected};
        match AdmittedWorkflowFacts::try_from(self) {
            Ok(page) => page.into(),
            Err(NotDetected | Rejected) => AuthenticationPageObservation::default(),
        }
    }

    fn project_fields(&self) -> AuthenticationPageObservation {
        let facts = self;
        AuthenticationPageObservation {
            username_field_count: facts.fields.username_field_count,
            current_password_field_count: facts.fields.current_password_field_count,
            new_password_field_count: facts.fields.new_password_field_count,
            generic_password_field_count: facts.fields.generic_password_field_count,
            one_time_code_field_count: facts.fields.one_time_code_field_count,
            manual_checkpoint_present: matches!(
                facts.ceremony.manual_checkpoint,
                AuthenticationManualCheckpoint::Present
            ),
            authenticator_setup_hint: facts.authenticator.authenticator_setup_hint(),
            backup_codes_hint: facts.authenticator.backup_codes_hint(),
            passkey_control_present: facts.authenticator.passkey_control_present(facts.fields),
            matching_passkey_account_count: facts.authenticator.matching_passkey_account_count(),
        }
    }
}

/// Login-save owns the submitted context and verifies controls independently.
impl From<AuthenticationPageObservationFacts> for AuthenticationPageObservation {
    fn from(facts: AuthenticationPageObservationFacts) -> Self {
        facts.project_fields()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthenticationAdvanceControlDecision, AuthenticationAdvanceControlObservation,
        AuthenticationCeremonyContextObservation, AuthenticationCeremonyObservationFacts,
        AuthenticationCredentialSubmissionFacts, AuthenticationCredentialSubmissionObservation,
        AuthenticationDetailedAdvanceControlObservation, AuthenticationFieldObservationFacts,
        AuthenticationFormObservationPriority, AuthenticationImplicitSubmitActuationObservation,
        AuthenticationOneTimeCodeProgressionEvidence, AuthenticationPageObservationFactsBatch,
        AuthenticationUsernameEvidence, AuthenticationWorkflowAction, AuthenticationWorkflowKind,
        AuthenticationWorkflowMatch, PageControlActionability, PageControlOwnership,
        PageControlSemantics, PageControlSubmissionDestinationSource, PageControlSubmissionMethod,
    };

    #[test]
    fn browser_facts_require_detailed_controls_and_independent_handler_signals()
    -> anyhow::Result<()> {
        let facts = OtpChallengeScenario::facts();
        let encoded = serde_json::to_value(&facts)?;
        assert_eq!(
            serde_json::from_value::<AuthenticationPageObservationFacts>(encoded.clone())?,
            facts
        );
        for (path, field) in [
            ("", "detailedAdvanceControl"),
            ("/authenticator", "detailedPasskeyControl"),
            ("/ceremony", "oneTimeCodeHandlerSignals"),
            ("/ceremony", "implicitSubmissionMethod"),
            ("/ceremony", "authenticationContext"),
            ("/detailedAdvanceControl/observations/0", "machineIdentity"),
            ("/detailedAdvanceControl/observations/0", "submissionMethod"),
        ] {
            let mut incomplete = encoded.clone();
            let fields = incomplete
                .pointer_mut(path)
                .and_then(serde_json::Value::as_object_mut)
                .ok_or_else(|| anyhow::anyhow!("missing fixture at {path}"))?;
            assert!(fields.remove(field).is_some());
            assert!(
                serde_json::from_value::<AuthenticationPageObservationFacts>(incomplete).is_err()
            );
        }
        for (path, field, value) in [
            ("/authenticator", "passkeyControl", "present"),
            ("/ceremony", "advanceControl", "present"),
            (
                "/ceremony",
                "oneTimeCodeProgression",
                "auto-submit-observed",
            ),
            (
                "/ceremony",
                "oneTimeCodeHandlerSignal",
                "oninput=this.form.submit()",
            ),
        ] {
            let mut reduced = encoded.clone();
            let fields = reduced
                .pointer_mut(path)
                .and_then(serde_json::Value::as_object_mut)
                .ok_or_else(|| anyhow::anyhow!("missing fixture at {path}"))?;
            fields.insert(field.to_owned(), value.into());
            assert!(serde_json::from_value::<AuthenticationPageObservationFacts>(reduced).is_err());
        }
        Ok(())
    }

    struct OtpChallengeScenario;

    impl OtpChallengeScenario {
        fn get_submit() -> AuthenticationAdvanceControlObservation {
            AuthenticationAdvanceControlObservation {
                actionability: PageControlActionability::Actionable,
                ownership: PageControlOwnership::OwnedForm,
                semantics: PageControlSemantics::SemanticSubmit,
                authentication_username: AuthenticationUsernameEvidence::Absent,
                password_field_count: 0.into(),
                new_password_field_count: 0.into(),
                one_time_code_field_count: 1.into(),
                semantic_submit_control_count: 1.into(),
                source_origin: "https://example.test".to_owned(),
                form_identity: String::new(),
                destination_identity: "https://example.test/twofa/totp/".to_owned(),
                label: "Submit".to_owned(),
                machine_identity: String::new(),
                submission_method: PageControlSubmissionMethod::Get,
                submission_destination_source: PageControlSubmissionDestinationSource::Authored,
            }
        }

        fn facts() -> AuthenticationPageObservationFacts {
            Self::facts_for(Self::get_submit())
        }

        fn facts_for(
            control: AuthenticationAdvanceControlObservation,
        ) -> AuthenticationPageObservationFacts {
            AuthenticationPageObservationFacts {
                fields: AuthenticationFieldObservationFacts {
                    one_time_code_field_count: 1.into(),
                    ..Default::default()
                },
                ceremony: AuthenticationCeremonyObservationFacts {
                    authentication_context: AuthenticationCeremonyContextObservation {
                        authentication_username: control.authentication_username,
                        source_origin: control.source_origin.clone(),
                        form_identity: control.form_identity.clone(),
                        destination_identity: control.destination_identity.clone(),
                    },
                    ..Default::default()
                },
                credential_submission: AuthenticationCredentialSubmissionObservation::Observed(
                    AuthenticationCredentialSubmissionFacts {
                        actionability: control.actionability,
                        method: control.submission_method,
                        source_origin: control.source_origin.clone(),
                        form_identity: control.form_identity.clone(),
                        destination_identity: control.destination_identity.clone(),
                    },
                ),
                detailed_advance_control: AuthenticationDetailedAdvanceControlObservation::observed(
                    control,
                ),
                ..Default::default()
            }
        }

        fn assert_fill_only(facts: AuthenticationPageObservationFacts) {
            let expected_priority = AuthenticationPageObservation {
                one_time_code_field_count: 1.into(),
                ..Default::default()
            }
            .form_priority();
            assert_eq!(facts.clone().form_priority(), expected_priority);
            assert_eq!(
                facts
                    .clone()
                    .authentication_page_observation_facts_priority(),
                expected_priority
            );
            assert_eq!(
                facts.detailed_advance_control.evidence(facts.fields),
                AuthenticationAdvanceControlDecision::DoesNotAdvanceAuthentication
            );
            assert_eq!(
                facts
                    .ceremony
                    .derived_one_time_code_progression(facts.fields),
                AuthenticationOneTimeCodeProgressionEvidence::AdvanceControlRequired
            );
            assert!(!facts.ceremony.has_safe_implicit_submission(facts.fields));
            let AuthenticationWorkflowMatch::Matched(snapshot) =
                (AuthenticationPageObservationFactsBatch {
                    observations: vec![facts],
                })
                .classify()
            else {
                panic!("expected a fill-only OTP challenge");
            };
            assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpChallenge);
            assert_eq!(snapshot.action, AuthenticationWorkflowAction::FillTotp);
        }

        fn assert_no_match(facts: AuthenticationPageObservationFacts) {
            assert_eq!(
                facts.clone().form_priority(),
                AuthenticationFormObservationPriority::default()
            );
            assert_eq!(
                AuthenticationPageObservationFactsBatch {
                    observations: vec![facts],
                }
                .classify(),
                AuthenticationWorkflowMatch::NoMatch
            );
        }

        fn enrollment_verification() -> AuthenticationPageObservationFacts {
            let mut control = Self::get_submit();
            control.submission_method = PageControlSubmissionMethod::Post;
            control.form_identity = "enroll-otp-form".to_owned();
            control.destination_identity = "https://example.test/auth/verify".to_owned();
            control.label = "Verify".to_owned();
            Self::facts_for(control)
        }
    }

    #[test]
    fn otp_get_form_is_available_for_explicit_fill_without_submit_permission() {
        assert_eq!(
            OtpChallengeScenario::get_submit().classify(),
            AuthenticationAdvanceControlDecision::DoesNotAdvanceAuthentication
        );
        let facts = OtpChallengeScenario::facts();
        assert!(
            !AuthenticationImplicitSubmitActuationObservation {
                fields: facts.fields,
                ceremony: facts.ceremony.clone(),
                control_label: String::new(),
                control_machine_identity: String::new(),
            }
            .is_safe()
        );
        OtpChallengeScenario::assert_fill_only(facts);
    }

    #[test]
    fn otp_fill_needs_no_control_or_auto_submit_handler() {
        let mut facts = OtpChallengeScenario::facts();
        facts.detailed_advance_control = AuthenticationDetailedAdvanceControlObservation::Absent;
        OtpChallengeScenario::assert_fill_only(facts);
    }

    #[test]
    fn enrollment_verification_is_not_admitted_as_a_login_challenge() {
        OtpChallengeScenario::assert_no_match(OtpChallengeScenario::enrollment_verification());
        for destination in [
            "https://example.test/auth/totp/enroll/verify",
            "https://example.test/auth/verify?flow=totp-setup",
        ] {
            let mut control = OtpChallengeScenario::get_submit();
            control.submission_method = PageControlSubmissionMethod::Post;
            control.destination_identity = destination.to_owned();
            let mut facts = OtpChallengeScenario::facts_for(control);
            facts.detailed_advance_control =
                AuthenticationDetailedAdvanceControlObservation::Absent;
            OtpChallengeScenario::assert_no_match(facts);
        }
    }

    #[test]
    fn explicit_authenticator_setup_keeps_enrollment_verification_available() {
        let mut facts = OtpChallengeScenario::enrollment_verification();
        facts.authenticator.authenticator_setup =
            crate::AuthenticationAuthenticatorSetupObservation::Present;
        let AuthenticationWorkflowMatch::Matched(snapshot) =
            (AuthenticationPageObservationFactsBatch {
                observations: vec![facts],
            })
            .classify()
        else {
            panic!("expected authenticator enrollment verification");
        };
        assert_eq!(snapshot.kind, AuthenticationWorkflowKind::TotpEnrollment);
        assert_eq!(snapshot.action, AuthenticationWorkflowAction::FillTotp);
        assert_eq!(
            snapshot.stage,
            crate::AuthenticationWorkflowStage::Verification
        );
    }

    #[test]
    fn otp_fill_excludes_unrelated_cross_origin_and_missing_context() {
        for destination in [
            "https://example.test/checkout/confirm",
            "https://example.test/search",
            "https://other.test/twofa/totp/",
            "",
        ] {
            let mut facts = OtpChallengeScenario::facts();
            facts.ceremony.authentication_context.destination_identity = destination.to_owned();
            OtpChallengeScenario::assert_no_match(facts);
        }
        let mut facts = OtpChallengeScenario::facts();
        facts.ceremony.authentication_context.form_identity = "delete account".to_owned();
        OtpChallengeScenario::assert_no_match(facts);
    }

    #[test]
    fn otp_fill_excludes_password_and_mismatched_username_contexts() {
        let mut password = OtpChallengeScenario::facts();
        password.fields.current_password_field_count = 1.into();
        password.fields.actionable_password_field_count = 1.into();
        OtpChallengeScenario::assert_no_match(password);

        let mut username = OtpChallengeScenario::facts();
        username.fields.username_field_count = 1.into();
        OtpChallengeScenario::assert_no_match(username);

        let mut no_otp = OtpChallengeScenario::facts();
        no_otp.fields.one_time_code_field_count = 0.into();
        OtpChallengeScenario::assert_no_match(no_otp);
    }

    #[test]
    fn unbounded_otp_facts_remain_rejected_before_fill_admission() {
        let mut facts = OtpChallengeScenario::facts();
        facts.fields.one_time_code_field_count =
            (crate::MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT + 1).into();
        assert_eq!(
            facts.clone().form_priority(),
            AuthenticationFormObservationPriority::default()
        );
        assert_eq!(
            AuthenticationPageObservationFactsBatch {
                observations: vec![facts],
            }
            .classify(),
            AuthenticationWorkflowMatch::Rejected
        );
    }
}
