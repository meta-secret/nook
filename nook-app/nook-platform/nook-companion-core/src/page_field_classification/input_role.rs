use super::{AutocompleteTokenQuery, PageInputFieldObservation, PageInputType};
use crate::AuthenticationControlText;
use crate::AutocompleteDetail;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Username;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OneTimeCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NonAuthentication;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unrelated;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthenticationInputRole {
    Username(Username),
    OneTimeCode(OneTimeCode),
    NonAuthentication(NonAuthentication),
    Unrelated(Unrelated),
}

pub(crate) enum AuthenticationFieldUsability {
    Unavailable,
    Role(AuthenticationInputRole),
}
impl AuthenticationFieldUsability {
    pub(super) fn is_username(&self) -> bool {
        matches!(self, Self::Role(AuthenticationInputRole::Username(_)))
    }

    pub(super) fn is_one_time_code(&self) -> bool {
        matches!(self, Self::Role(AuthenticationInputRole::OneTimeCode(_)))
    }
}

impl PageInputFieldObservation {
    pub(crate) fn usable_authentication_role(&self) -> AuthenticationFieldUsability {
        if self.disabled || self.read_only {
            AuthenticationFieldUsability::Unavailable
        } else {
            AuthenticationFieldUsability::Role(
                AuthenticationInput::from(self).classify_authentication_input_role(),
            )
        }
    }
}

impl PageInputFieldObservation {
    /// Classify whether an input should count as a username/email identity field.
    #[must_use]
    pub fn looks_like_username_field(&self) -> bool {
        self.usable_authentication_role().is_username()
    }
}

/// Classify whether an input should count as a one-time-code field.
impl PageInputFieldObservation {
    #[must_use]
    pub fn looks_like_one_time_code_field(&self) -> bool {
        self.usable_authentication_role().is_one_time_code()
    }
}

/// Whether autocomplete declares the field an account password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CredentialAutocomplete {
    Password,
    Undeclared,
}

impl PageInputFieldObservation {
    pub(super) fn credential_autocomplete(&self) -> CredentialAutocomplete {
        let tokens = &self.autocomplete_tokens;
        match [
            AutocompleteDetail::CurrentPassword,
            AutocompleteDetail::NewPassword,
        ]
        .into_iter()
        .find(|expected| {
            PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
                tokens,
                expected: *expected,
            })
        }) {
            Some(_) => CredentialAutocomplete::Password,
            None => CredentialAutocomplete::Undeclared,
        }
    }
}

/// Field evidence with the effective type for this classification. Submission
/// history may identify a revealed password without changing the observed type.
#[derive(Clone, Copy)]
pub(crate) struct AuthenticationInput<'a> {
    pub(crate) observation: &'a PageInputFieldObservation,
    pub(crate) input_type: PageInputType,
}

impl<'a> From<&'a PageInputFieldObservation> for AuthenticationInput<'a> {
    fn from(observation: &'a PageInputFieldObservation) -> Self {
        Self {
            observation,
            input_type: observation.input_type,
        }
    }
}

impl AuthenticationInput<'_> {
    pub(crate) fn classify_authentication_input_role(&self) -> AuthenticationInputRole {
        let field = self.observation;
        if PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
            tokens: &field.autocomplete_tokens,
            expected: AutocompleteDetail::OneTimeCode,
        }) {
            return AuthenticationInputRole::OneTimeCode(OneTimeCode);
        }

        let identity =
            AuthenticationControlText::from(field.identity_text.as_str()).expand_identity_text();
        if PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
            tokens: &field.autocomplete_tokens,
            expected: AutocompleteDetail::CcCsc,
        }) || PageInputFieldObservation::one_time_code_negative(&identity)
            || PageInputFieldObservation::username_negative(&identity)
        {
            return AuthenticationInputRole::NonAuthentication(NonAuthentication);
        }

        if matches!(
            self.input_type,
            PageInputType::Text | PageInputType::Email | PageInputType::Tel
        ) && (PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
            tokens: &field.autocomplete_tokens,
            expected: AutocompleteDetail::Username,
        }) || PageInputFieldObservation::has_autocomplete_token(AutocompleteTokenQuery {
            tokens: &field.autocomplete_tokens,
            expected: AutocompleteDetail::Email,
        })) {
            return AuthenticationInputRole::Username(Username);
        }

        if matches!(
            self.input_type,
            PageInputType::Text
                | PageInputType::Tel
                | PageInputType::Number
                | PageInputType::Password
        ) && !identity.is_empty()
            && matches!(
                field.credential_autocomplete(),
                CredentialAutocomplete::Undeclared
            )
            && PageInputFieldObservation::one_time_code_positive(&identity)
        {
            return AuthenticationInputRole::OneTimeCode(OneTimeCode);
        }

        if matches!(
            self.input_type,
            PageInputType::Text | PageInputType::Email | PageInputType::Tel
        ) && !identity.is_empty()
            && (PageInputFieldObservation::username_positive(&identity)
                || (self.input_type == PageInputType::Email
                    && matches!(field.login_context, super::PageLoginContext::Authentication)))
        {
            return AuthenticationInputRole::Username(Username);
        }

        self.one_time_code_entry_role(&identity)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        AuthenticationUsernameEvidence, MAX_AUTHENTICATION_CONTROL_TEXT_BYTES,
        OneTimeCodeEntryEvidence, PageInputFieldObservation, PageInputType,
    };

    impl PageInputFieldObservation {
        fn airbnb_mixed_identity() -> Self {
            Self {
                input_type: PageInputType::Text,
                disabled: false,
                read_only: false,
                autocomplete_tokens: vec!["tel-national".to_owned()],
                identity_text: "tel-national Phone number or email".to_owned(),
                login_context: true.into(),
                one_time_code_entry: OneTimeCodeEntryEvidence::Unobserved,
            }
        }
    }

    #[test]
    fn strongest_username_evidence_follows_the_published_order() {
        let order = AuthenticationUsernameEvidence::BY_STRENGTH;
        for (rank, expected) in order.iter().enumerate() {
            let weaker = order.get(rank..).unwrap_or_default();
            assert_eq!(
                AuthenticationUsernameEvidence::strongest_authentication_username_evidence(weaker),
                *expected
            );
        }
        assert_eq!(
            AuthenticationUsernameEvidence::strongest_authentication_username_evidence(&[]),
            AuthenticationUsernameEvidence::Absent
        );
    }

    #[test]
    fn exact_mixed_phone_or_email_identity_has_distinct_evidence() {
        assert_eq!(
            PageInputFieldObservation::airbnb_mixed_identity().authentication_username_evidence(),
            AuthenticationUsernameEvidence::MixedPhoneOrEmail
        );
    }

    #[test]
    fn mixed_phone_or_email_evidence_requires_the_complete_bounded_shape() {
        let mut missing_context = PageInputFieldObservation::airbnb_mixed_identity();
        missing_context.login_context = false.into();
        let mut missing_autocomplete = PageInputFieldObservation::airbnb_mixed_identity();
        missing_autocomplete.autocomplete_tokens.clear();
        let mut other_autocomplete = PageInputFieldObservation::airbnb_mixed_identity();
        other_autocomplete.autocomplete_tokens = vec!["tel".to_owned()];
        let mut extra_autocomplete = PageInputFieldObservation::airbnb_mixed_identity();
        extra_autocomplete
            .autocomplete_tokens
            .push("email".to_owned());
        let mut phone_only = PageInputFieldObservation::airbnb_mixed_identity();
        phone_only.identity_text = "Phone number".to_owned();
        let mut email_only = PageInputFieldObservation::airbnb_mixed_identity();
        email_only.identity_text = "Email".to_owned();
        let mut label_only = PageInputFieldObservation::airbnb_mixed_identity();
        label_only.identity_text = "Phone number or email".to_owned();
        let mut hostile = PageInputFieldObservation::airbnb_mixed_identity();
        hostile.identity_text = "tel-national Phone number or email delete account".to_owned();
        let mut generic = PageInputFieldObservation::airbnb_mixed_identity();
        generic.identity_text = "Generic identifier".to_owned();
        let mut tel_input = PageInputFieldObservation::airbnb_mixed_identity();
        tel_input.input_type = PageInputType::Tel;
        let mut oversized = PageInputFieldObservation::airbnb_mixed_identity();
        oversized.identity_text = "x".repeat(MAX_AUTHENTICATION_CONTROL_TEXT_BYTES + 1);
        for field in [
            missing_context,
            missing_autocomplete,
            other_autocomplete,
            extra_autocomplete,
            phone_only,
            email_only,
            label_only,
            hostile,
            generic,
            tel_input,
            oversized,
        ] {
            assert_ne!(
                field.authentication_username_evidence(),
                AuthenticationUsernameEvidence::MixedPhoneOrEmail
            );
        }
    }
}
