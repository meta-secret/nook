//! Select the account identifier and new password from one submitted sign-up scope.
use super::{
    LoginCapturedFieldIndex, LoginControlWording, LoginSubmissionDecision, LoginSubmissionField,
    LoginSubmissionIntent, SubmissionTrigger, TrustedSubmission,
};
use crate::AutocompleteDetail;
use crate::SessionSecretText;
use crate::credential_fill::field::{
    Credential, CredentialFieldPosition, CredentialRole, Editability, Index, NewPassword,
    Observation, Password,
};
use crate::extension_session_protocol::SessionSecretPresence;
use crate::page_field_classification::{SubmittedCredentialIntent, SubmittedLoginControlAdmission};
use crate::{
    AuthenticationControlText, AuthenticationDetailedAdvanceControlObservation,
    AuthenticationFieldCount, AuthenticationFieldObservationFacts, AuthenticationPageObservation,
    AuthenticationWorkflowKind, AuthenticationWorkflowMatch, AuthenticationWorkflowStage,
    AutocompleteTokenQuery, PageInputFieldObservation,
};

/// Registration wording on the submitted control, form, or route.
pub(super) const REGISTRATION_WORDS: [&str; 6] = [
    "signup",
    "sign up",
    "register",
    "registration",
    "create account",
    "new account",
];

/// Rust-derived equality of captured field values; it retains no value bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginCapturedValueMatches {
    groups: Vec<LoginCapturedValueGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginCapturedValueGroup {
    Empty,
    /// Position of the first captured field holding exactly the same bytes.
    Value(usize),
}

impl From<&[SessionSecretText]> for LoginCapturedValueMatches {
    fn from(values: &[SessionSecretText]) -> Self {
        let groups = values
            .iter()
            .enumerate()
            .map(
                |(position, value)| match SessionSecretPresence::from(value) {
                    SessionSecretPresence::Empty => LoginCapturedValueGroup::Empty,
                    SessionSecretPresence::Populated => LoginCapturedValueGroup::Value(
                        values
                            .iter()
                            .position(|other| other == value)
                            .unwrap_or(position),
                    ),
                },
            )
            .collect();
        Self { groups }
    }
}

impl LoginCapturedValueMatches {
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.groups.len()
    }

    fn same_nonempty_value(&self, left: Index, right: Index) -> bool {
        let group = |index: Index| {
            self.groups
                .iter()
                .zip((0_u32..).map(CredentialFieldPosition::from))
                .find(|(_, position)| index == Index::from(*position))
                .map_or(LoginCapturedValueGroup::Empty, |(group, _)| *group)
        };
        matches!(
            (group(left), group(right)),
            (LoginCapturedValueGroup::Value(left), LoginCapturedValueGroup::Value(right)) if left == right
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignupConfirmation {
    Absent,
    Present(Index),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SignupSelection {
    username: Index,
    password: Index,
    confirmation: SignupConfirmation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignupSelectionMatch {
    Selected(SignupSelection),
    NotSignup,
}

pub(super) struct SignupScope<'a> {
    pub intent: &'a LoginSubmissionIntent,
    pub fields: &'a [LoginSubmissionField],
    pub observed: &'a [Observation],
    pub values: &'a LoginCapturedValueMatches,
}

impl SignupScope<'_> {
    /// A sign-up scope holds one new password, or a password and an identical
    /// confirmation, plus the account identifier preceding them. Any current,
    /// read-only, or one-time-code field leaves it to the existing flows.
    pub(super) fn select(&self) -> SignupSelectionMatch {
        let mut passwords = Vec::with_capacity(2);
        for observation in self.observed {
            match *observation {
                Observation::NewPassword(field) => passwords.push(field.field_index),
                Observation::Credential(Credential {
                    field_index,
                    role: CredentialRole::Password(Password::Generic),
                    editability: Editability::Writable,
                }) => passwords.push(field_index),
                Observation::Credential(Credential {
                    role: CredentialRole::Username,
                    ..
                }) => {}
                Observation::Credential(
                    Credential {
                        role: CredentialRole::Password(Password::Current),
                        ..
                    }
                    | Credential {
                        role: CredentialRole::Password(Password::Generic),
                        editability: Editability::Readonly,
                        ..
                    },
                )
                | Observation::OneTimeCode(_) => return SignupSelectionMatch::NotSignup,
            }
        }
        let (password, confirmation) = match passwords.as_slice() {
            [password] if self.is_new_password(*password) => {
                (*password, SignupConfirmation::Absent)
            }
            [password] => match self.registration_wording() {
                LoginControlWording::Present => (*password, SignupConfirmation::Absent),
                LoginControlWording::Absent => return SignupSelectionMatch::NotSignup,
            },
            [password, confirmation]
                if self.values.same_nonempty_value(*password, *confirmation) =>
            {
                (*password, SignupConfirmation::Present(*confirmation))
            }
            _ => return SignupSelectionMatch::NotSignup,
        };
        let Some(username) = self.account_identifier(password) else {
            return SignupSelectionMatch::NotSignup;
        };
        SignupSelectionMatch::Selected(SignupSelection {
            username,
            password,
            confirmation,
        })
    }

    fn is_new_password(&self, index: Index) -> bool {
        self.observed
            .iter()
            .any(|observation| *observation == Observation::from(NewPassword::from(index)))
    }

    fn registration_wording(&self) -> LoginControlWording {
        match self.intent.control_label.wording(&REGISTRATION_WORDS) {
            LoginControlWording::Present => return LoginControlWording::Present,
            LoginControlWording::Absent => {}
        }
        let context = &self.intent.context.ceremony.authentication_context;
        match [
            context.form_identity.as_str(),
            context.destination_identity.as_str(),
        ]
        .into_iter()
        .find(|text| {
            AuthenticationControlText::from(
                AuthenticationControlText::from(*text)
                    .expand_identity_text()
                    .as_str(),
            )
            .contains_any_word(&REGISTRATION_WORDS)
        }) {
            Some(_) => LoginControlWording::Present,
            None => LoginControlWording::Absent,
        }
    }

    /// Prefer the sole `autocomplete="username"` field; otherwise the nearest
    /// writable username-shaped field before the new password.
    fn account_identifier(&self, password: Index) -> Option<Index> {
        let usernames: Vec<Index> = self
            .observed
            .iter()
            .filter_map(|observation| match *observation {
                Observation::Credential(Credential {
                    field_index,
                    role: CredentialRole::Username,
                    editability: Editability::Writable,
                }) => Some(field_index),
                Observation::Credential(_)
                | Observation::NewPassword(_)
                | Observation::OneTimeCode(_) => None,
            })
            .collect();
        let explicit: Vec<Index> = usernames
            .iter()
            .copied()
            .filter(|index| self.has_username_token(*index))
            .collect();
        if let [username] = explicit.as_slice() {
            return Some(*username);
        }
        usernames
            .into_iter()
            .filter(|index| *index < password)
            .max()
    }

    fn has_username_token(&self, index: Index) -> bool {
        self.fields
            .iter()
            .zip((0_u32..).map(CredentialFieldPosition::from))
            .find(|(_, position)| index == Index::from(*position))
            .is_some_and(|(field, _)| {
                PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
                    tokens: &field.autocomplete_tokens,
                    expected: AutocompleteDetail::Username,
                })
            })
    }
}

impl SignupSelection {
    fn includes_target(self, target: LoginCapturedFieldIndex) -> bool {
        let confirmation = match self.confirmation {
            SignupConfirmation::Present(index) => target == LoginCapturedFieldIndex::from(index),
            SignupConfirmation::Absent => false,
        };
        confirmation
            || target == LoginCapturedFieldIndex::from(self.username)
            || target == LoginCapturedFieldIndex::from(self.password)
    }
}

impl From<SignupSelection> for AuthenticationFieldCount {
    fn from(selection: SignupSelection) -> Self {
        match selection.confirmation {
            SignupConfirmation::Present(_) => 2.into(),
            SignupConfirmation::Absent => 1.into(),
        }
    }
}

impl TrustedSubmission<'_> {
    /// Capture a sign-up through the same submission intent rules as a login,
    /// with registration wording admitted on the submitting control.
    pub(super) fn classify_signup(
        self,
        observed: &[Observation],
        selection: SignupSelection,
    ) -> LoginSubmissionDecision {
        let AuthenticationWorkflowMatch::Matched(workflow) =
            self.intent.details.classify_signup_workflow(selection)
        else {
            return LoginSubmissionDecision::Ignored;
        };
        let (AuthenticationWorkflowKind::Signup, AuthenticationWorkflowStage::Credentials) =
            (workflow.kind, workflow.stage)
        else {
            return LoginSubmissionDecision::Ignored;
        };
        let SubmittedLoginControlAdmission::Admitted =
            self.submission_control_admission(observed, SubmittedCredentialIntent::Signup)
        else {
            return LoginSubmissionDecision::Ignored;
        };
        if let SubmissionTrigger::Enter(target) = self.intent.trigger
            && !selection.includes_target(target)
        {
            return LoginSubmissionDecision::Ignored;
        }
        LoginSubmissionDecision::Captured {
            username_field_index: LoginCapturedFieldIndex::from(selection.username),
            password_field_index: LoginCapturedFieldIndex::from(selection.password),
            workflow_kind: AuthenticationWorkflowKind::Signup,
        }
    }
}

impl LoginSubmissionIntent {
    fn classify_signup_workflow(&self, selection: SignupSelection) -> AuthenticationWorkflowMatch {
        let mut facts = self.context.clone();
        let new_passwords = AuthenticationFieldCount::from(selection);
        facts.fields = AuthenticationFieldObservationFacts {
            username_field_count: 1.into(),
            new_password_field_count: new_passwords,
            actionable_password_field_count: new_passwords,
            ..AuthenticationFieldObservationFacts::default()
        };
        facts.detailed_advance_control = AuthenticationDetailedAdvanceControlObservation::Absent;
        AuthenticationWorkflowMatch::from(AuthenticationPageObservation::from(facts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthenticationAdvanceControlObservation, AuthenticationPageObservationFacts,
        AuthenticationUsernameEvidence, LoginControlLabel, LoginSubmissionEvent,
        LoginSubmissionObservation, LoginSubmissionTarget, LoginSubmissionTrust,
        OneTimeCodeEntryEvidence, PageControlActionability, PageControlOwnership,
        PageControlSemantics, PageControlSubmissionDestinationSource, PageControlSubmissionMethod,
        PageInputType,
    };

    struct Fixture;
    impl Fixture {
        fn matches(values: &[&str]) -> LoginCapturedValueMatches {
            let captured: Vec<_> = values.iter().copied().map(str::to_owned).collect();
            LoginCapturedValueMatches::from(captured)
        }

        fn input(
            input_type: PageInputType,
            tokens: &[&str],
            identity: &str,
        ) -> LoginSubmissionField {
            PageInputFieldObservation {
                input_type,
                disabled: false,
                read_only: false,
                autocomplete_tokens: tokens.iter().map(ToString::to_string).collect(),
                identity_text: identity.to_owned(),
                login_context: true.into(),
                one_time_code_entry: OneTimeCodeEntryEvidence::Unobserved,
            }
            .into()
        }

        fn email() -> LoginSubmissionField {
            Self::input(PageInputType::Email, &["email"], "Email")
        }

        fn password(identity: &str) -> LoginSubmissionField {
            Self::input(PageInputType::Password, &[], identity)
        }

        fn control(label: &str) -> AuthenticationAdvanceControlObservation {
            AuthenticationAdvanceControlObservation {
                actionability: PageControlActionability::Actionable,
                ownership: PageControlOwnership::OwnedForm,
                semantics: PageControlSemantics::SemanticSubmit,
                authentication_username: AuthenticationUsernameEvidence::Absent,
                password_field_count: 0.into(),
                new_password_field_count: 0.into(),
                one_time_code_field_count: 0.into(),
                semantic_submit_control_count: 0.into(),
                source_origin: "https://example.test".to_owned(),
                form_identity: String::new(),
                destination_identity: String::new(),
                label: label.to_owned(),
                machine_identity: String::new(),
                submission_method: PageControlSubmissionMethod::Absent,
                submission_destination_source: PageControlSubmissionDestinationSource::Omitted,
            }
        }

        fn submission(
            event: LoginSubmissionEvent,
            label: &str,
            fields: Vec<LoginSubmissionField>,
        ) -> anyhow::Result<LoginSubmissionObservation> {
            let target = match event {
                LoginSubmissionEvent::Enter => {
                    let last = CredentialFieldPosition::from(
                        u32::try_from(fields.len())?.saturating_sub(1),
                    );
                    LoginSubmissionTarget::CredentialField {
                        field_index: LoginCapturedFieldIndex::from(Index::from(last)),
                    }
                }
                LoginSubmissionEvent::FormSubmit
                | LoginSubmissionEvent::Click
                | LoginSubmissionEvent::Other => LoginSubmissionTarget::CredentialScope,
            };
            let mut observation = LoginSubmissionObservation::try_from(LoginSubmissionIntent {
                event,
                trust: LoginSubmissionTrust::Trusted,
                target,
                control_label: LoginControlLabel::try_from(label.to_owned())?,
                context: AuthenticationPageObservationFacts {
                    detailed_advance_control: AuthenticationDetailedAdvanceControlObservation::from(
                        Self::control(label),
                    ),
                    ..Default::default()
                },
            })?;
            for field in fields {
                observation = observation.add_field(field)?;
            }
            Ok(observation)
        }

        fn confirmed() -> Vec<LoginSubmissionField> {
            vec![
                Self::email(),
                Self::password("Password"),
                Self::password("Confirm password"),
            ]
        }

        fn captured(username: Index, password: Index) -> LoginSubmissionDecision {
            LoginSubmissionDecision::Captured {
                username_field_index: LoginCapturedFieldIndex::from(username),
                password_field_index: LoginCapturedFieldIndex::from(password),
                workflow_kind: AuthenticationWorkflowKind::Signup,
            }
        }
    }

    #[test]
    fn value_matches_pair_identical_nonempty_values_without_keeping_them() {
        let matches = Fixture::matches(&["a@example.test", "pw", "pw", "", ""]);
        assert_eq!(matches.len(), 5);
        assert!(matches.same_nonempty_value(Index::ONE, Index::TWO));
        assert!(!matches.same_nonempty_value(Index::ZERO, Index::ONE));
        assert!(
            !matches.same_nonempty_value(Index::THREE, CredentialFieldPosition::from(4).into())
        );
        assert!(!matches.same_nonempty_value(Index::ONE, CredentialFieldPosition::from(9).into()));
        assert!(!format!("{matches:?}").contains("pw"));
    }

    #[test]
    fn password_typed_twice_captures_signup_on_submit_click_and_enter() -> anyhow::Result<()> {
        let values = Fixture::matches(&["a@example.test", "pw", "pw"]);
        for (event, label) in [
            (LoginSubmissionEvent::FormSubmit, ""),
            (LoginSubmissionEvent::Click, "Create account"),
            (LoginSubmissionEvent::Click, "Sign up"),
            (LoginSubmissionEvent::Click, "Continue"),
            (LoginSubmissionEvent::Enter, ""),
        ] {
            assert_eq!(
                Fixture::submission(event, label, Fixture::confirmed())?.classify(&values),
                Fixture::captured(Index::ZERO, Index::ONE),
                "{event:?} {label}"
            );
        }
        Ok(())
    }

    #[test]
    fn mismatched_or_empty_confirmation_and_untrusted_events_are_not_saved() -> anyhow::Result<()> {
        for values in [
            Fixture::matches(&["a@example.test", "pw", "pW"]),
            Fixture::matches(&["a@example.test", "", ""]),
        ] {
            let observation =
                Fixture::submission(LoginSubmissionEvent::FormSubmit, "", Fixture::confirmed())?;
            assert_eq!(
                observation.classify(&values),
                LoginSubmissionDecision::Ignored
            );
        }
        let values = Fixture::matches(&["a@example.test", "pw", "pw"]);
        let mut observation =
            Fixture::submission(LoginSubmissionEvent::FormSubmit, "", Fixture::confirmed())?;
        observation.intent.trust = LoginSubmissionTrust::Untrusted;
        assert_eq!(
            observation.classify(&values),
            LoginSubmissionDecision::Ignored
        );
        let mut observation =
            Fixture::submission(LoginSubmissionEvent::Enter, "", Fixture::confirmed())?;
        observation.intent.target = LoginSubmissionTarget::OutsideCredentialScope;
        assert_eq!(
            observation.classify(&values),
            LoginSubmissionDecision::Ignored
        );
        Ok(())
    }

    #[test]
    fn signup_click_keeps_provider_reveal_and_destructive_vetoes() -> anyhow::Result<()> {
        let values = Fixture::matches(&["a@example.test", "pw", "pw"]);
        for label in [
            "Sign up with Google",
            "Show password",
            "Cancel",
            "Forgot password",
        ] {
            assert_eq!(
                Fixture::submission(LoginSubmissionEvent::Click, label, Fixture::confirmed())?
                    .classify(&values),
                LoginSubmissionDecision::Ignored,
                "{label}"
            );
        }
        Ok(())
    }

    #[test]
    fn single_password_is_signup_only_with_registration_wording() -> anyhow::Result<()> {
        let values = Fixture::matches(&["a@example.test", "pw"]);
        let fields = || vec![Fixture::email(), Fixture::password("Password")];
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::Click, "Create account", fields())?
                .classify(&values),
            Fixture::captured(Index::ZERO, Index::ONE)
        );
        let mut by_form = Fixture::submission(LoginSubmissionEvent::FormSubmit, "", fields())?;
        by_form
            .intent
            .context
            .ceremony
            .authentication_context
            .form_identity = "signup-form".to_owned();
        assert_eq!(
            by_form.classify(&values),
            Fixture::captured(Index::ZERO, Index::ONE)
        );
        let mut by_route = Fixture::submission(LoginSubmissionEvent::FormSubmit, "", fields())?;
        by_route
            .intent
            .context
            .ceremony
            .authentication_context
            .destination_identity = "/users/register".to_owned();
        assert_eq!(
            by_route.classify(&values),
            Fixture::captured(Index::ZERO, Index::ONE)
        );
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::Click, "Sign in", fields())?
                .classify(&values),
            LoginSubmissionDecision::Captured {
                username_field_index: LoginCapturedFieldIndex::from(Index::ZERO),
                password_field_index: LoginCapturedFieldIndex::from(Index::ONE),
                workflow_kind: AuthenticationWorkflowKind::Login,
            }
        );
        Ok(())
    }

    #[test]
    fn account_identifier_prefers_username_token_then_nearest_preceding_field() -> anyhow::Result<()>
    {
        let values = Fixture::matches(&["a", "b", "pw", "pw"]);
        let tokened = vec![
            Fixture::email(),
            Fixture::input(PageInputType::Text, &["username"], "Username"),
            Fixture::password("Password"),
            Fixture::password("Repeat password"),
        ];
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::FormSubmit, "", tokened)?.classify(&values),
            Fixture::captured(Index::ONE, Index::TWO)
        );
        let untokened = vec![
            Fixture::input(PageInputType::Text, &[], "Username"),
            Fixture::email(),
            Fixture::password("Password"),
            Fixture::password("Repeat password"),
        ];
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::FormSubmit, "", untokened)?.classify(&values),
            Fixture::captured(Index::ONE, Index::TWO)
        );
        let values = Fixture::matches(&["pw", "pw"]);
        let passwords_only = vec![Fixture::password("Password"), Fixture::password("Confirm")];
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::FormSubmit, "", passwords_only)?
                .classify(&values),
            LoginSubmissionDecision::Ignored
        );
        Ok(())
    }

    #[test]
    fn current_password_keeps_password_change_out_of_signup_capture() -> anyhow::Result<()> {
        let values = Fixture::matches(&["a", "old", "pw", "pw"]);
        let fields = vec![
            Fixture::email(),
            Fixture::input(
                PageInputType::Password,
                &["current-password"],
                "Current password",
            ),
            Fixture::input(PageInputType::Password, &["new-password"], "New password"),
            Fixture::input(
                PageInputType::Password,
                &["new-password"],
                "Confirm password",
            ),
        ];
        assert_eq!(
            Fixture::submission(LoginSubmissionEvent::FormSubmit, "", fields)?.classify(&values),
            LoginSubmissionDecision::ExplicitAuthentication {
                workflow_kind: AuthenticationWorkflowKind::PasswordChange
            }
        );
        Ok(())
    }
}
