#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::control_identity::AuthenticationControlIdentity;
use super::control_text::AuthenticationIdentityPhraseEvidence;
#[derive(Clone, Copy)]
pub(super) enum AuthenticationPasswordRecoveryEvidence {
    Recovery,
    Unrelated,
}
use super::{AuthenticationUsernameEvidence, PASSKEY_OR_PLATFORM_AUTHENTICATOR_WORDS};
use crate::AuthenticationAdvanceControlObservation;
use crate::AuthenticationControlText;
/// Borrowed route or form evidence; predicates do not confer authorization.
#[derive(derive_more::From)]
pub(super) struct AuthenticationRouteIdentity<'a> {
    identity: &'a str,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthenticationRouteDecision {
    Eligible,
    Destructive,
    AccountManagement,
    Unrelated,
    DisallowedDestination,
}
impl AuthenticationRouteIdentity<'_> {
    pub(super) fn form_admission(&self) -> AuthenticationRouteDecision {
        if self.indicates_destructive_action() {
            AuthenticationRouteDecision::Destructive
        } else if self.indicates_account_management() {
            AuthenticationRouteDecision::AccountManagement
        } else {
            AuthenticationRouteDecision::Eligible
        }
    }
    pub(super) fn one_time_code_destination(&self) -> AuthenticationRouteDecision {
        if self.indicates_destructive_action() {
            AuthenticationRouteDecision::Destructive
        } else if self.indicates_non_authentication() {
            AuthenticationRouteDecision::Unrelated
        } else if self.has_disallowed_action_or_provider(DestinationPolicy {
            credential: CredentialDestination::Authentication,
            provider: OAuthAuthorization::Disallowed,
        }) {
            AuthenticationRouteDecision::DisallowedDestination
        } else {
            AuthenticationRouteDecision::Eligible
        }
    }
    pub(super) fn passkey_destination(&self) -> AuthenticationRouteDecision {
        if self.indicates_destructive_action() {
            AuthenticationRouteDecision::Destructive
        } else if self.indicates_non_authentication() {
            AuthenticationRouteDecision::Unrelated
        } else if self.has_disallowed_passkey_action_or_provider() {
            AuthenticationRouteDecision::DisallowedDestination
        } else {
            AuthenticationRouteDecision::Eligible
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum CredentialDestination {
    Authentication,
    PasswordUpdate,
}
#[derive(Clone, Copy)]
pub(super) enum OAuthAuthorization {
    Disallowed,
    Allowed,
}
#[derive(Clone, Copy)]
pub(super) struct DestinationPolicy {
    pub(super) credential: CredentialDestination,
    pub(super) provider: OAuthAuthorization,
}

/// The independently observed identities used to distinguish OTP login from enrollment.
pub(super) struct OneTimeCodeContext<'a> {
    pub(super) authentication_username: AuthenticationUsernameEvidence,
    pub(super) form_identity: &'a str,
    pub(super) destination_identity: &'a str,
    pub(super) label: &'a str,
}

impl AuthenticationRouteIdentity<'_> {
    pub(super) fn indicates_authentication(&self) -> bool {
        let identity = self.identity;
        AuthenticationControlText::from(
            AuthenticationControlText::from(identity)
                .expand_identity_text()
                .as_str(),
        )
        .contains_any_word(&[
            "login",
            "log in",
            "signin",
            "sign in",
            "identity",
            "auth",
            "authentication",
        ])
    }
    pub(super) fn indicates_login(&self) -> bool {
        let identity = self.identity;
        let identity = AuthenticationControlText::from(identity).expand_identity_text();
        AuthenticationControlText::from(identity.as_str())
            .contains_any_word(&["login", "log in", "signin", "sign in"])
    }
    fn normalized(&self) -> String {
        let identity = self.identity;
        let normalized = identity.trim().to_ascii_lowercase();
        normalized
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_owned()
    }
    pub(super) fn indicates_oauth_authorization(&self) -> bool {
        let destination_identity = self.identity;
        let route = AuthenticationRouteIdentity::from(destination_identity).normalized();
        if matches!(route.as_str(), "/oauth2/authorize" | "/oauth/authorize")
            || route.ends_with("/oauth2/authorize")
            || route.ends_with("/oauth/authorize")
        {
            return true;
        }
        let Some((_, versioned_authorization)) = route.rsplit_once("/oauth2/") else {
            return false;
        };
        let mut segments = versioned_authorization.split('/');
        let (Some(version), Some("authorize"), None) =
            (segments.next(), segments.next(), segments.next())
        else {
            return false;
        };
        version.strip_prefix('v').is_some_and(|digits| {
            !digits.is_empty()
                && digits.len() <= 3
                && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    }
    fn indicates_alternate_provider(&self, authorization: OAuthAuthorization) -> bool {
        let destination_identity = self.identity;
        let allow_generic_oauth_authorization =
            matches!(authorization, OAuthAuthorization::Allowed);
        AuthenticationControlIdentity::from(destination_identity).route_names_provider()
            || AuthenticationControlText::from(
                AuthenticationControlText::from(destination_identity)
                    .expand_identity_text()
                    .as_str(),
            )
            .contains_any_word(&["passkey", "saml", "sso"])
            || (AuthenticationControlText::from(
                AuthenticationControlText::from(destination_identity)
                    .expand_identity_text()
                    .as_str(),
            )
            .contains_any_word(&["oauth"])
                && !(allow_generic_oauth_authorization
                    && AuthenticationRouteIdentity::from(destination_identity)
                        .indicates_oauth_authorization()))
    }
    fn without_oauth_form_post_metadata(&self) -> String {
        let destination_identity = self.identity;
        let Some((path, query)) = destination_identity.split_once('?') else {
            return destination_identity.to_owned();
        };
        if !AuthenticationRouteIdentity::from(path).indicates_oauth_authorization() {
            return destination_identity.to_owned();
        }
        let remaining_query = query
            .split('&')
            .filter(|component| {
                let Some((key, value)) = component.split_once('=') else {
                    return true;
                };
                AuthenticationControlText::from(key).expand_identity_text() != "response mode"
                    || AuthenticationControlText::from(value).expand_identity_text() != "form post"
            })
            .collect::<Vec<_>>()
            .join("&");
        if remaining_query.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{remaining_query}")
        }
    }
    fn without_navigation_metadata(&self) -> String {
        let destination_identity = self.identity;
        let Some((path, query)) = destination_identity.split_once('?') else {
            return destination_identity.to_owned();
        };
        let remaining_query = query
            .split('&')
            .filter(|component| {
                let key = component.split_once('=').map_or(*component, |(key, _)| key);
                !matches!(
                    AuthenticationControlText::from(key)
                        .expand_identity_text()
                        .as_str(),
                    "next" | "return" | "return to" | "redirect" | "redirect uri" | "continue"
                )
            })
            .collect::<Vec<_>>()
            .join("&");
        if remaining_query.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{remaining_query}")
        }
    }
    pub(super) fn has_disallowed_action_or_provider(&self, policy: DestinationPolicy) -> bool {
        let destination_identity = self.identity;
        let password_update_destination =
            matches!(policy.credential, CredentialDestination::PasswordUpdate);
        let content_identity = AuthenticationRouteIdentity::from(
            AuthenticationRouteIdentity::from(destination_identity)
                .without_oauth_form_post_metadata()
                .as_str(),
        )
        .without_navigation_metadata();
        AuthenticationRouteIdentity::from(destination_identity).has_disallowed_route_action()
            || AuthenticationRouteIdentity::from(destination_identity
                    .split_once('#')
                    .map_or("", |(_, value)| value))
            .indicates_alternate_provider(policy.provider)
            || (AuthenticationAdvanceControlObservation::looks_like_non_authentication_submit_control_label(&content_identity)
                && !password_update_destination
                && !AuthenticationRouteIdentity::from(destination_identity)
                    .indicates_safe_post_login())
            || AuthenticationRouteIdentity::from(content_identity.as_str())
                .indicates_alternate_provider(policy.provider)
    }
    fn names_passkey_enrollment_or_management(&self) -> bool {
        let identity = self.identity;
        AuthenticationControlText::from(identity).contains_any_word(&[
            "create",
            "enable",
            "enroll",
            "enrollment",
            "setup",
            "set up",
            "register",
            "registration",
            "add",
            "manage",
            "management",
            "configure",
        ])
    }
    fn names_passkey_authentication(&self) -> bool {
        let destination_identity = self.identity;
        let identity = AuthenticationControlText::from(destination_identity).expand_identity_text();
        AuthenticationControlText::from(identity.as_str())
            .contains_any_word(PASSKEY_OR_PLATFORM_AUTHENTICATOR_WORDS)
            && AuthenticationRouteIdentity::from(identity.as_str()).indicates_authentication()
            && !AuthenticationRouteIdentity::from(identity.as_str())
                .names_passkey_enrollment_or_management()
            && !AuthenticationControlIdentity::from(destination_identity)
                .names_registered_provider()
    }
    pub(super) fn has_disallowed_passkey_action_or_provider(&self) -> bool {
        let destination_identity = self.identity;
        let content_identity = AuthenticationRouteIdentity::from(
            AuthenticationRouteIdentity::from(destination_identity)
                .without_oauth_form_post_metadata()
                .as_str(),
        )
        .without_navigation_metadata();
        let passkey_authentication_route =
            AuthenticationRouteIdentity::from(content_identity.as_str())
                .names_passkey_authentication();
        let content_identity_text =
            AuthenticationControlText::from(content_identity.as_str()).expand_identity_text();
        let passkey_enrollment_route =
            AuthenticationControlText::from(content_identity_text.as_str())
                .contains_any_word(PASSKEY_OR_PLATFORM_AUTHENTICATOR_WORDS)
                && AuthenticationRouteIdentity::from(content_identity_text.as_str())
                    .names_passkey_enrollment_or_management();
        passkey_enrollment_route
            || AuthenticationRouteIdentity::from(destination_identity).has_disallowed_route_action()
            || AuthenticationRouteIdentity::from(destination_identity
                    .split_once('#')
                    .map_or("", |(_, value)| value))
            .indicates_alternate_provider(OAuthAuthorization::Disallowed)
            || (AuthenticationAdvanceControlObservation::looks_like_non_authentication_submit_control_label(&content_identity)
                && !AuthenticationRouteIdentity::from(destination_identity)
                    .indicates_safe_post_login()
                && !passkey_authentication_route)
            || (AuthenticationRouteIdentity::from(content_identity.as_str())
                .indicates_alternate_provider(OAuthAuthorization::Disallowed)
                && !passkey_authentication_route)
    }
    pub(super) fn has_control_veto(&self) -> bool {
        self.has_signup_control_veto()
            || AuthenticationControlIdentity::from(self.identity).is_registration()
    }
    /// Sign-up submission expects registration wording, so only the remaining vetoes apply.
    pub(super) fn has_signup_control_veto(&self) -> bool {
        let identity = self.identity;
        AuthenticationRouteIdentity::from(identity).has_disallowed_action_or_provider(
            DestinationPolicy {
                credential: CredentialDestination::Authentication,
                provider: OAuthAuthorization::Disallowed,
            },
        ) || AuthenticationControlIdentity::from(identity).is_password_recovery()
            || AuthenticationControlIdentity::from(identity).is_auxiliary()
    }
    pub(super) fn indicates_one_time_code_authentication(&self) -> bool {
        let identity = self.identity;
        let identity = AuthenticationControlText::from(identity).expand_identity_text();
        AuthenticationRouteIdentity::from(identity.as_str()).indicates_authentication()
            || AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                "otp",
                "totp",
                "2 fa",
                "2fa",
                "mfa",
                "two factor",
                "one time code",
                "auth code",
                "authentication code",
                "authenticator",
            ])
    }
    /// Expanded words naming authenticator enrollment or setup rather than a challenge.
    pub(super) const AUTHENTICATOR_ENROLLMENT_WORDS: &'static [&'static str] = &[
        "enroll",
        "enrollment",
        "setup",
        "set up",
        "register",
        "create",
        "enable",
        "add",
        "configure",
        "activate",
        "pair",
        "pairing",
        "provision",
        "provisioning",
    ];
    pub(super) fn indicates_authenticator_enrollment(&self) -> bool {
        let identity = self.identity;
        let identity = AuthenticationControlText::from(identity).expand_identity_text();
        AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
            "otp",
            "totp",
            "2 fa",
            "2fa",
            "mfa",
            "two factor",
            "one time code",
            "authenticator",
        ]) && AuthenticationControlText::from(identity.as_str())
            .contains_any_word(Self::AUTHENTICATOR_ENROLLMENT_WORDS)
    }
}

impl OneTimeCodeContext<'_> {
    pub(super) fn has_authentication_context(&self) -> bool {
        let Self {
            authentication_username,
            form_identity,
            destination_identity,
            label,
        } = *self;
        if [form_identity, destination_identity, label]
            .into_iter()
            .any(|identity| {
                AuthenticationRouteIdentity::from(identity).indicates_authenticator_enrollment()
            })
        {
            return false;
        }
        matches!(
            authentication_username,
            AuthenticationUsernameEvidence::Strong | AuthenticationUsernameEvidence::Explicit
        ) || [form_identity, destination_identity, label]
            .into_iter()
            .any(|identity| {
                AuthenticationRouteIdentity::from(identity).indicates_one_time_code_authentication()
            })
    }
}

impl AuthenticationRouteIdentity<'_> {
    pub(super) fn has_safe_login_identity(&self) -> bool {
        let destination_identity = self.identity;
        AuthenticationRouteIdentity::from(destination_identity).indicates_login()
            && !AuthenticationRouteIdentity::from(destination_identity)
                .indicates_non_authentication()
            && !AuthenticationRouteIdentity::from(destination_identity).has_control_veto()
    }
    pub(super) fn indicates_destructive_action(&self) -> bool {
        let form_identity = self.identity;
        let identity = AuthenticationControlText::from(form_identity).expand_identity_text();
        let changes_account_detail = AuthenticationControlText::from(identity.as_str())
            .contains_any_word(&["change", "update", "edit", "save"])
            && (AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                "email",
                "username",
                "user name",
                "phone",
                "profile",
            ]) || (AuthenticationControlText::from(identity.as_str())
                .contains_any_word(&["account detail", "details"])
                && !AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                    "password",
                    "credential",
                    "credentials",
                ])));
        let transaction_action =
            AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                "pay",
                "payment",
                "checkout",
                "purchase",
                "buy",
                "place order",
                "confirm order",
                "cart",
                "transfer",
                "wire",
                "withdraw",
                "withdrawal",
                "deposit",
                "send money",
                "financial transaction",
                "authorize transaction",
                "transaction authorization",
            ]) || (AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                "authorize",
                "confirm",
                "submit",
            ]) && (AuthenticationControlText::from(identity.as_str())
                .contains_any_word(&["transaction", "transactions", "payment", "payments"])
                || AuthenticationControlText::from(identity.as_str())
                    .contains_any_word(&["order", "orders"])));
        let locks_account_or_session = AuthenticationControlText::from(identity.as_str())
            .contains_any_word(&["lock", "freeze", "close"])
            && AuthenticationControlText::from(identity.as_str())
                .contains_any_word(&["account", "session"]);
        changes_account_detail
            || transaction_action
            || locks_account_or_session
            || AuthenticationControlText::from(identity.as_str()).contains_any_word(&[
                "delete",
                "remove",
                "deactivate",
                "disable",
                "unlink",
                "disconnect",
                "logout",
                "log out",
                "signout",
                "sign out",
                "logoff",
                "log off",
                "signoff",
                "sign off",
                "revoke",
                "suspend",
                "close account",
                "erase",
                "destroy",
                "terminate",
                "eliminar",
            ])
    }
}
const NON_AUTHENTICATION_ACCOUNT_WORDS: &[&str] = &[
    "profile",
    "settings",
    "preferences",
    "newsletter",
    "subscribe",
    "marketing",
    "contact",
];
impl AuthenticationRouteIdentity<'_> {
    pub(super) fn indicates_account_management(&self) -> bool {
        let form = self.identity;
        AuthenticationControlText::from(
            AuthenticationControlText::from(form)
                .expand_identity_text()
                .as_str(),
        )
        .contains_any_word(NON_AUTHENTICATION_ACCOUNT_WORDS)
    }
    pub(super) fn indicates_non_authentication(&self) -> bool {
        matches!(
            self.non_authentication_admission(),
            AuthenticationRouteDecision::Destructive
                | AuthenticationRouteDecision::AccountManagement
                | AuthenticationRouteDecision::Unrelated
        )
    }
    fn non_authentication_admission(&self) -> AuthenticationRouteDecision {
        if let AuthenticationRouteDecision::Destructive = self.form_admission() {
            return AuthenticationRouteDecision::Destructive;
        }
        if let AuthenticationPasswordRecoveryEvidence::Recovery = self.password_recovery_evidence()
        {
            return AuthenticationRouteDecision::Unrelated;
        }
        if let AuthenticationPasswordRecoveryEvidence::Recovery = self.reset_route_evidence() {
            return AuthenticationRouteDecision::Unrelated;
        }
        let identity = AuthenticationControlText::from(self.identity).expand_identity_text();
        let text = AuthenticationControlText::from(identity.as_str());
        if let AuthenticationIdentityPhraseEvidence::Found(_) =
            text.identity_phrase_evidence(&["register", "registration", "signup", "sign up"])
        {
            return AuthenticationRouteDecision::Unrelated;
        }
        match self.form_admission() {
            AuthenticationRouteDecision::AccountManagement => {
                match text.identity_phrase_evidence(&[
                    "login",
                    "log in",
                    "signin",
                    "sign in",
                    "identity",
                    "auth",
                    "authentication",
                ]) {
                    AuthenticationIdentityPhraseEvidence::Found(_) => {
                        AuthenticationRouteDecision::Eligible
                    }
                    AuthenticationIdentityPhraseEvidence::Absent => {
                        AuthenticationRouteDecision::AccountManagement
                    }
                }
            }
            AuthenticationRouteDecision::Eligible => AuthenticationRouteDecision::Eligible,
            AuthenticationRouteDecision::Destructive => AuthenticationRouteDecision::Destructive,
            AuthenticationRouteDecision::Unrelated => AuthenticationRouteDecision::Unrelated,
            AuthenticationRouteDecision::DisallowedDestination => {
                AuthenticationRouteDecision::DisallowedDestination
            }
        }
    }
    fn reset_route_evidence(&self) -> AuthenticationPasswordRecoveryEvidence {
        let Some(_) = self.identity.split_once('/') else {
            return AuthenticationPasswordRecoveryEvidence::Unrelated;
        };
        match self
            .normalized()
            .split('/')
            .find(|segment| *segment == "reset")
        {
            Some(_) => AuthenticationPasswordRecoveryEvidence::Recovery,
            None => AuthenticationPasswordRecoveryEvidence::Unrelated,
        }
    }
    fn indicates_safe_post_login(&self) -> bool {
        let destination_identity = self.identity;
        matches!(
            AuthenticationRouteIdentity::from(destination_identity)
                .normalized()
                .as_str(),
            "/auth/post-login" | "/authentication/post-login"
        )
    }
    fn has_disallowed_route_action(&self) -> bool {
        let destination_identity = self.identity;
        let path_identity = AuthenticationControlText::from(
            destination_identity
                .split(['?', '#'])
                .next()
                .unwrap_or_default(),
        )
        .expand_identity_text();
        AuthenticationControlText::from(path_identity.as_str())
            .contains_any_word(&["cancel", "back", "help", "profile", "payment"])
            || AuthenticationControlText::from(path_identity.as_str()).contains_any_word(&[
                "billing",
                "subscribe",
                "search",
                "publish",
            ])
            || (AuthenticationControlText::from(path_identity.as_str())
                .contains_any_word(&["post"])
                && !AuthenticationRouteIdentity::from(destination_identity)
                    .indicates_safe_post_login())
            || AuthenticationControlText::from(path_identity.as_str())
                .contains_any_word(&["learn more"])
    }
    pub(super) fn indicates_password_update(&self) -> bool {
        let destination_identity = self.identity;
        let identity = AuthenticationControlText::from(destination_identity).expand_identity_text();
        (AuthenticationAdvanceControlObservation::looks_like_password_update_submit_control_label(
            destination_identity,
        ) || (AuthenticationControlText::from(identity.as_str())
            .contains_any_word(&["credential", "credentials"])
            && AuthenticationControlText::from(identity.as_str())
                .contains_any_word(&["save", "update", "change", "set", "reset"])))
            && !AuthenticationRouteIdentity::from(destination_identity)
                .indicates_destructive_action()
            && !AuthenticationRouteIdentity::from(destination_identity)
                .has_disallowed_route_action()
    }
    pub(super) fn indicates_registration(&self) -> bool {
        let destination_identity = self.identity;
        !destination_identity.trim().is_empty()
            && AuthenticationControlText::from(
                AuthenticationControlText::from(destination_identity)
                    .expand_identity_text()
                    .as_str(),
            )
            .contains_any_word(&["register", "registration", "signup", "sign up"])
    }
    pub(super) fn indicates_password_recovery(&self) -> bool {
        matches!(
            self.password_recovery_evidence(),
            AuthenticationPasswordRecoveryEvidence::Recovery
        )
    }
    pub(super) fn password_recovery_evidence(&self) -> AuthenticationPasswordRecoveryEvidence {
        let identity = AuthenticationControlText::from(self.identity).expand_identity_text();
        let text = AuthenticationControlText::from(identity.as_str());
        if let AuthenticationIdentityPhraseEvidence::Found(phrase) =
            text.identity_phrase_evidence(&["recover", "recovery", "forgot password"])
        {
            match phrase.value {
                "recover" | "recovery" | "forgot password" => {
                    return AuthenticationPasswordRecoveryEvidence::Recovery;
                }
                _ => {}
            }
        }
        let AuthenticationIdentityPhraseEvidence::Found(_) =
            text.identity_phrase_evidence(&["reset"])
        else {
            return AuthenticationPasswordRecoveryEvidence::Unrelated;
        };
        match text.identity_phrase_evidence(&["password", "credential", "credentials"]) {
            AuthenticationIdentityPhraseEvidence::Found(_) => {
                AuthenticationPasswordRecoveryEvidence::Recovery
            }
            AuthenticationIdentityPhraseEvidence::Absent => {
                AuthenticationPasswordRecoveryEvidence::Unrelated
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_reset_identity_does_not_veto_authentication() {
        let identity = AuthenticationRouteIdentity::from("reset_base__abc flex_column knox-reset");
        assert!(!identity.indicates_non_authentication());
        for recovery in [
            "reset-password",
            "passwordRecovery",
            "/reset",
            "/auth/reset/",
        ] {
            assert!(
                AuthenticationRouteIdentity::from(recovery).indicates_non_authentication(),
                "{recovery}"
            );
        }
    }

    #[test]
    fn destination_metadata_removal_preserves_action_evidence() {
        for (raw, expected) in [
            (
                "/oauth2/authorize?response_mode=form_post",
                "/oauth2/authorize",
            ),
            (
                "/login?response_mode=form_post",
                "/login?response_mode=form_post",
            ),
            (
                "/oauth/authorize?response_mode=form_post&action=delete",
                "/oauth/authorize?action=delete",
            ),
            (
                "/oauth/authorize?response_mode=query",
                "/oauth/authorize?response_mode=query",
            ),
        ] {
            assert_eq!(
                AuthenticationRouteIdentity::from(raw).without_oauth_form_post_metadata(),
                expected
            );
        }
        for (raw, expected) in [
            (
                "/login?next=/checkout&action=delete",
                "/login?action=delete",
            ),
            ("/login?return_to=/settings&redirect_uri=/billing", "/login"),
            (
                "/login?provider=unknown&continue=/checkout",
                "/login?provider=unknown",
            ),
        ] {
            assert_eq!(
                AuthenticationRouteIdentity::from(raw).without_navigation_metadata(),
                expected
            );
        }
    }

    #[test]
    fn oauth_permission_does_not_admit_provider_selection_or_destructive_actions() {
        for (route, expected) in [
            (
                "/oauth2/authorize?response_mode=form_post&next=/checkout",
                false,
            ),
            ("/oauth2/v1/authorize", false),
            ("/login?provider=unknown", true),
            ("/auth/payment", true),
            ("/login#provider=unknown", true),
        ] {
            assert_eq!(
                AuthenticationRouteIdentity::from(route).has_disallowed_action_or_provider(
                    DestinationPolicy {
                        credential: CredentialDestination::Authentication,
                        provider: OAuthAuthorization::Allowed,
                    }
                ),
                expected,
                "{route}"
            );
        }
        assert!(
            AuthenticationRouteIdentity::from("/oauth2/authorize")
                .has_disallowed_action_or_provider(DestinationPolicy {
                    credential: CredentialDestination::Authentication,
                    provider: OAuthAuthorization::Disallowed,
                })
        );
        for route in [
            "/oauth2/v/authorize",
            "/oauth2/v1beta/authorize",
            "/oauth2/v1234/authorize",
            "/oauth2/v1/token",
            "/oauth2/v1/authorize/continue",
        ] {
            assert!(
                AuthenticationRouteIdentity::from(route).has_disallowed_action_or_provider(
                    DestinationPolicy {
                        credential: CredentialDestination::Authentication,
                        provider: OAuthAuthorization::Allowed,
                    }
                ),
                "{route}"
            );
        }
    }

    #[test]
    fn passkey_routes_distinguish_authentication_from_enrollment() {
        for (route, expected) in [
            ("/auth/passkey/login", false),
            ("/auth/passkey/enroll", true),
            ("/auth/passkey/manage", true),
            ("/auth/passkey/login?provider=google", true),
        ] {
            assert_eq!(
                AuthenticationRouteIdentity::from(route)
                    .has_disallowed_passkey_action_or_provider(),
                expected,
                "{route}"
            );
        }
    }

    #[test]
    fn strong_username_evidence_supplies_one_time_code_authentication_context() {
        for evidence in [
            AuthenticationUsernameEvidence::Strong,
            AuthenticationUsernameEvidence::Explicit,
        ] {
            assert!(
                OneTimeCodeContext {
                    authentication_username: evidence,
                    form_identity: "",
                    destination_identity: "",
                    label: ""
                }
                .has_authentication_context()
            );
        }
    }

    #[test]
    fn authenticator_enrollment_identities_do_not_supply_otp_authentication_context() {
        for (form_identity, destination_identity) in [
            ("mfa-enrollment-form", "/auth/mfa/enroll"),
            ("totp-setup-form", "/auth/totp/setup"),
            ("authenticator-enable-form", "/account/authenticator/enable"),
            ("mfa-add-form", "/auth/mfa/add"),
            ("totp-configure-form", "/auth/totp/configure"),
            ("authenticator-activate-form", "/auth/mfa/activate"),
            ("totp-pair-form", "/auth/totp/pair"),
            ("mfa-provision-form", "/auth/mfa/provision"),
        ] {
            assert!(
                !OneTimeCodeContext {
                    authentication_username: AuthenticationUsernameEvidence::Explicit,
                    form_identity,
                    destination_identity,
                    label: "Continue"
                }
                .has_authentication_context(),
                "{form_identity} {destination_identity}"
            );
        }
        assert!(
            OneTimeCodeContext {
                authentication_username: AuthenticationUsernameEvidence::Explicit,
                form_identity: "otp-challenge-form",
                destination_identity: "/auth/mfa/verify",
                label: "Continue"
            }
            .has_authentication_context()
        );
    }

    #[test]
    fn weaker_username_evidence_still_requires_string_authentication_context() {
        for evidence in [
            AuthenticationUsernameEvidence::Absent,
            AuthenticationUsernameEvidence::Generic,
            AuthenticationUsernameEvidence::StandardsBasedEmail,
            AuthenticationUsernameEvidence::WebAuthnEmail,
        ] {
            assert!(
                !OneTimeCodeContext {
                    authentication_username: evidence,
                    form_identity: "",
                    destination_identity: "",
                    label: ""
                }
                .has_authentication_context()
            );
            assert!(
                OneTimeCodeContext {
                    authentication_username: evidence,
                    form_identity: "verify-otp-form",
                    destination_identity: "",
                    label: "Continue"
                }
                .has_authentication_context()
            );
        }
    }

    #[test]
    fn unconditional_vetoes_cover_account_detail_transaction_and_termination_actions() {
        for identity in "/auth/change-email|Update username|Edit phone|Save profile|Change account details|Pay now|/checkout/confirm|Purchase|Place order|Transfer funds|Wire funds|Withdraw|Withdrawal|Deposit|Send money|Financial transaction|Authorize transaction|Transaction authorization|/transactions/123/authorize|/payments/123/confirm|/orders/123/confirm|/auth/logoff|Log off|signoff|Sign off|Lock account|Freeze session".split('|') {
            assert!(AuthenticationRouteIdentity::from(identity).indicates_destructive_action());
        }
        for identity in "Change password|Update credentials|/account/details/change-password|/account/details/update-credentials|Sign in|signin|login|log in|lock password field|freeze animation".split('|') {
            assert!(!AuthenticationRouteIdentity::from(identity).indicates_destructive_action());
        }
    }
}
