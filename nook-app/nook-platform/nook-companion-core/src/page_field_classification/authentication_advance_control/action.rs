//! Only scoped, actionable controls with a vetted identity can advance login.
use super::{
    AuthenticationAdvanceControlDecision, AuthenticationAdvanceControlObservation,
    CheckedAuthenticationControl, InvalidAuthenticationControl, PageControlActionability,
    PageControlOwnership, PageControlSemantics,
};
use crate::AuthenticationControlText;
use crate::page_field_classification::control_identity::AuthenticationControlIdentity;
use crate::page_field_classification::form_identity::AuthenticationRouteIdentity;

enum ScopedControl<'a> {
    Activation(CheckedAuthenticationControl<'a>),
    SemanticSubmit(CheckedAuthenticationControl<'a>),
}

impl<'a> TryFrom<CheckedAuthenticationControl<'a>> for ScopedControl<'a> {
    type Error = InvalidAuthenticationControl;

    fn try_from(checked: CheckedAuthenticationControl<'a>) -> Result<Self, Self::Error> {
        let PageControlActionability::Actionable = checked.observation.actionability else {
            return Err(InvalidAuthenticationControl);
        };
        let (PageControlOwnership::OwnedForm | PageControlOwnership::LocallyScoped) =
            checked.observation.ownership
        else {
            return Err(InvalidAuthenticationControl);
        };
        checked.require_authentication_identity()?;
        match checked.observation.semantics {
            PageControlSemantics::Activation => Ok(Self::Activation(checked)),
            PageControlSemantics::SemanticSubmit => Ok(Self::SemanticSubmit(checked)),
        }
    }
}

impl From<ScopedControl<'_>> for AuthenticationAdvanceControlDecision {
    fn from(control: ScopedControl<'_>) -> Self {
        let checked = match &control {
            ScopedControl::Activation(checked) | ScopedControl::SemanticSubmit(checked) => checked,
        };
        let observation = checked.observation;
        let ceremony = checked.has_semantic_submit_ceremony();
        let explicit = AuthenticationControlIdentity::new(&observation.label).is_explicit_advance();
        let login_label =
            AuthenticationAdvanceControlObservation::looks_like_login_advance_control_label(
                &observation.label,
            );
        match control {
            ScopedControl::SemanticSubmit(_)
                if ceremony
                    && (observation.semantic_submit_control_count.is_single() || explicit) =>
            {
                Self::AdvancesAuthentication
            }
            ScopedControl::SemanticSubmit(_) | ScopedControl::Activation(_)
                if login_label && (ceremony || explicit) =>
            {
                Self::AdvancesAuthentication
            }
            ScopedControl::Activation(_) | ScopedControl::SemanticSubmit(_) => {
                Self::DoesNotAdvanceAuthentication
            }
        }
    }
}

impl CheckedAuthenticationControl<'_> {
    pub(super) fn classify(self) -> AuthenticationAdvanceControlDecision {
        match ScopedControl::try_from(self) {
            Ok(scoped) => scoped.into(),
            Err(InvalidAuthenticationControl) => {
                AuthenticationAdvanceControlDecision::DoesNotAdvanceAuthentication
            }
        }
    }

    fn require_authentication_identity(&self) -> Result<(), InvalidAuthenticationControl> {
        let non_authentication_label =
            AuthenticationAdvanceControlObservation::looks_like_non_authentication_submit_control_label(&self.observation.label);
        let contextual_password_update = self.observation.new_password_field_count.is_nonzero()
            && AuthenticationAdvanceControlObservation::looks_like_password_update_submit_control_label(&self.observation.label);
        let credential_update_destination = self.credential_update_destination();
        let false = self.has_unconditional_veto_identity() else {
            return Err(InvalidAuthenticationControl);
        };
        let false = self.one_time_code_control_lacks_authentication_context() else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (self.observation.new_password_field_count.is_zero()
            && self.observation.one_time_code_field_count.is_zero()
            && AuthenticationRouteIdentity::new(&self.observation.form_identity)
                .indicates_account_management()
            && !AuthenticationRouteIdentity::new(&self.observation.form_identity)
                .indicates_authentication())
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (non_authentication_label && !contextual_password_update) else {
            return Err(InvalidAuthenticationControl);
        };
        let current_password_only = self.observation.password_field_count.is_nonzero()
            && self.observation.new_password_field_count.is_zero()
            && self.observation.one_time_code_field_count.is_zero();
        let false = (current_password_only && !self.has_positive_login_identity()) else {
            return Err(InvalidAuthenticationControl);
        };
        let false = AuthenticationControlIdentity::new(&self.observation.label)
            .is_alternate_authentication_route()
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (self.observation.new_password_field_count.is_zero()
            && (AuthenticationControlIdentity::new(&self.observation.label).is_registration()
                || AuthenticationControlText::new(
                    &AuthenticationControlText::new(&self.observation.label).expand_identity_text(),
                )
                .contains_any_word(&["join"])))
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = AuthenticationControlIdentity::new(&self.observation.label).is_auxiliary()
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (self.observation.one_time_code_field_count.is_nonzero()
            && AuthenticationControlIdentity::new(&self.observation.label)
                .is_one_time_code_resend())
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (self.observation.new_password_field_count.is_zero()
            && AuthenticationControlIdentity::new(&self.observation.label).is_password_recovery())
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (AuthenticationRouteIdentity::new(
            self.destination.authentication_policy_route_identity(),
        )
        .indicates_non_authentication()
            && !credential_update_destination)
        else {
            return Err(InvalidAuthenticationControl);
        };
        let false = (self.observation.new_password_field_count.is_zero()
            && AuthenticationRouteIdentity::new(&self.observation.form_identity)
                .indicates_non_authentication())
        else {
            return Err(InvalidAuthenticationControl);
        };
        Ok(())
    }
}
