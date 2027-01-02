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
            return Err(InvalidAuthenticationControl::Untrusted);
        };
        let (PageControlOwnership::OwnedForm | PageControlOwnership::LocallyScoped) =
            checked.observation.ownership
        else {
            return Err(InvalidAuthenticationControl::Untrusted);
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
        use ScopedControl::{Activation, SemanticSubmit};
        match control {
            SemanticSubmit(checked)
                if checked.has_semantic_submit_ceremony()
                    && (checked
                        .observation
                        .semantic_submit_control_count
                        .is_single()
                        || AuthenticationControlIdentity::from(
                            checked.observation.label.as_str(),
                        )
                        .is_explicit_advance()) =>
            {
                Self::AdvancesAuthentication
            }
            Activation(checked) | SemanticSubmit(checked)
                if AuthenticationAdvanceControlObservation::looks_like_login_advance_control_label(
                    &checked.observation.label,
                )
                    && (checked.has_semantic_submit_ceremony()
                        || AuthenticationControlIdentity::from(
                            checked.observation.label.as_str(),
                        )
                        .is_explicit_advance()) =>
            {
                Self::AdvancesAuthentication
            }
            Activation(_) | SemanticSubmit(_) => Self::DoesNotAdvanceAuthentication,
        }
    }
}

impl CheckedAuthenticationControl<'_> {
    pub(super) fn classify(self) -> AuthenticationAdvanceControlDecision {
        match ScopedControl::try_from(self) {
            Ok(scoped) => scoped.into(),
            Err(
                InvalidAuthenticationControl::Untrusted
                | InvalidAuthenticationControl::Destination(_),
            ) => AuthenticationAdvanceControlDecision::DoesNotAdvanceAuthentication,
        }
    }

    fn require_authentication_identity(&self) -> Result<(), InvalidAuthenticationControl> {
        let label = AuthenticationControlIdentity::from(self.observation.label.as_str());
        let form = AuthenticationRouteIdentity::from(self.observation.form_identity.as_str());
        let destination = AuthenticationRouteIdentity::from(
            self.destination.authentication_policy_route_identity(),
        );
        match self.observation {
            _ if self.has_unconditional_veto_identity()
                || self.one_time_code_control_lacks_authentication_context() =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            control
                if control.new_password_field_count.is_zero()
                    && control.one_time_code_field_count.is_zero()
                    && ((form.indicates_account_management() && !form.indicates_authentication())
                        || (control.password_field_count.is_nonzero()
                            && !self.has_positive_login_identity())) =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            control
                if AuthenticationAdvanceControlObservation::looks_like_non_authentication_submit_control_label(
                    &control.label,
                ) && !(control.new_password_field_count.is_nonzero()
                    && AuthenticationAdvanceControlObservation::looks_like_password_update_submit_control_label(
                        &control.label,
                    )) =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            control
                if label.is_alternate_authentication_route()
                    || label.is_auxiliary()
                    || (control.one_time_code_field_count.is_nonzero()
                        && label.is_one_time_code_resend()) =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            control
                if control.new_password_field_count.is_zero()
                    && (label.is_registration()
                        || AuthenticationControlText::from(AuthenticationControlText::from(control.label.as_str()).expand_identity_text().as_str(),
                        )
                        .contains_any_word(&["join"])
                        || label.is_password_recovery()
                        || form.indicates_non_authentication()) =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            _ if destination.indicates_non_authentication()
                && !self.credential_update_destination() =>
            {
                Err(InvalidAuthenticationControl::Untrusted)
            }
            _ => Ok(()),
        }
    }
}
