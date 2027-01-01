//! Typed WASM bindings for portable page-field and password-form policy.

use nook_companion_core::{PageInputType, PageSecondFactorRoute};
mod input_field_observation;
mod page_input_classifier;
pub use page_input_classifier::NookPageInputClassifier;
mod observation_priority;
mod passkey_control;

pub use input_field_observation::{
    NookPageInputFieldObservation, looks_like_one_time_code_field, looks_like_username_field,
};

pub use observation_priority::{
    authentication_form_observation_priority, authentication_page_observation_facts_priority,
};

pub use passkey_control::{
    authentication_passkey_control_candidate_is_safe,
    authentication_passkey_control_evidence_is_safe, looks_like_passkey_control_label,
    looks_like_passkey_enrollment_or_management_label,
};

use nook_companion_core::AuthenticationAdvanceControlObservation;
use nook_companion_core::AuthenticationContainerIdentity;
use nook_companion_core::AuthenticationControlText;
use nook_companion_core::AuthenticationRouteEvidence;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn expand_identity_text(value: &str) -> String {
    AuthenticationControlText::from(value).expand_identity_text()
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct NookLoginContextObservation {
    inner: nook_companion_core::LoginContextObservation,
}

#[wasm_bindgen]
impl NookLoginContextObservation {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        form_identity: String,
        ancestor_identities: Vec<String>,
        advance_control_label: String,
        path_context: String,
    ) -> Self {
        Self {
            inner: nook_companion_core::LoginContextObservation {
                form_identity,
                ancestor_identities,
                advance_control_label,
                path_context,
            },
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn has_login_context(observation: &NookLoginContextObservation) -> bool {
    observation.inner.has_login_context()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn second_factor_route(observation: &NookLoginContextObservation) -> PageSecondFactorRoute {
    observation.inner.second_factor_route()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_one_time_code_auto_submit_signal(signal: &str) -> bool {
    AuthenticationControlText::from(signal).looks_like_one_time_code_auto_submit_signal()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_manual_checkpoint_label(label: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_manual_checkpoint_label(label)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_email_verification_body(body: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_email_verification_body(body)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen label predicate export"))] pub fn looks_like_authentication_container_identity(identity: &str) -> bool {
    matches!(
        AuthenticationControlText::from(identity).authentication_container_identity(),
        AuthenticationContainerIdentity::Authentication
    )
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_login_advance_control_label(label: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_login_advance_control_label(label)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn has_safe_authentication_route_identity(
    source_origin: &str,
    form_identity: &str,
    destination_identity: &str,
) -> bool {
    AuthenticationAdvanceControlObservation::has_safe_authentication_route_identity(
        AuthenticationRouteEvidence {
            source_origin,
            form_identity,
            destination_identity,
        },
    )
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn parse_page_input_type(value: &str) -> nook_companion_core::PageInputType {
    PageInputType::parse(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_companion_core::PageInputType;
    use nook_companion_core::{
        AuthenticationDetailedPasskeyControlCandidateObservation,
        AuthenticationDetailedPasskeyControlObservation, AuthenticationUsernameEvidence,
        PageControlActionability, PageControlOwnership, PageControlSemantics,
        PageControlSubmissionDestinationSource, PageControlSubmissionMethod,
    };

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn page_form_wasm_exports_match_one_time_code_policy() {
        let otp = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            Vec::new(),
            "Enter OTP Code".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert!(looks_like_one_time_code_field(&otp));
        assert!(looks_like_one_time_code_auto_submit_signal(
            "oninput=this.form.requestSubmit()"
        ));
        assert!(looks_like_one_time_code_auto_submit_signal(
            "oninput=this.form.submit()"
        ));
        assert!(!looks_like_one_time_code_auto_submit_signal(
            "oninput=validate_requestSubmit()"
        ));
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn page_form_wasm_exports_match_authentication_route_policy() {
        assert!(looks_like_authentication_container_identity("signIn"));
        assert!(looks_like_authentication_container_identity(
            "reset-password"
        ));
        assert!(!looks_like_authentication_container_identity(
            "reset_base__abc knox-reset"
        ));
        let username = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            Vec::new(),
            "loginfmt".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert!(looks_like_username_field(&username));
        assert!(looks_like_login_advance_control_label("Entrar Entrar"));
        assert!(has_safe_authentication_route_identity(
            "https://example.test",
            "login-form",
            "https://example.test/auth/login?x=1",
        ));
        assert!(!has_safe_authentication_route_identity(
            "https://example.test",
            "login-form",
            "https://example.test/login?provider",
        ));
    }

    fn login_advance_observation(
        destination: &str,
        label: &str,
    ) -> nook_companion_core::AuthenticationAdvanceControlObservation {
        nook_companion_core::AuthenticationAdvanceControlObservation {
            actionability: PageControlActionability::Actionable,
            ownership: PageControlOwnership::OwnedForm,
            semantics: PageControlSemantics::SemanticSubmit,
            authentication_username: AuthenticationUsernameEvidence::Explicit,
            password_field_count: 1.into(),
            new_password_field_count: 0.into(),
            one_time_code_field_count: 0.into(),
            semantic_submit_control_count: 1.into(),
            source_origin: "https://login.example.test".to_owned(),
            form_identity: "login-form".to_owned(),
            destination_identity: destination.to_owned(),
            label: label.to_owned(),
            machine_identity: String::new(),
            submission_method: PageControlSubmissionMethod::Absent,
            submission_destination_source: PageControlSubmissionDestinationSource::Authored,
        }
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn authentication_passkey_control_wasm_export_accepts_and_rejects_candidates() {
        let accepted = AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(
            login_advance_observation("https://login.example.test/auth/passkey", "Use passkey"),
        );
        assert!((accepted).authentication_passkey_control_candidate_is_safe());

        let rejected = AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(
            login_advance_observation(
                "https://login.example.test/auth/passkey/enroll",
                "Use passkey",
            ),
        );
        assert!(!(rejected).authentication_passkey_control_candidate_is_safe());

        let security_key_enrollment =
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(
                login_advance_observation(
                    "https://login.example.test/auth/security-key/create",
                    "Use security key",
                ),
            );
        assert!(!(security_key_enrollment).authentication_passkey_control_candidate_is_safe());

        let mut signup =
            login_advance_observation("https://login.example.test/auth/passkey", "Use passkey");
        signup.new_password_field_count = 1.into();
        let signup_candidate =
            AuthenticationDetailedPasskeyControlCandidateObservation::Labeled(signup);
        assert!(!(signup_candidate).authentication_passkey_control_candidate_is_safe());
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn remaining_page_policy_wrappers_preserve_core_classification() {
        assert_eq!(expand_identity_text("SignInForm2"), "sign in form 2");

        let login_context = NookLoginContextObservation::new(
            "checkout".to_owned(),
            vec!["account-login".to_owned()],
            "Submit".to_owned(),
            "/cart".to_owned(),
        );
        assert!(has_login_context(&login_context));

        assert!(looks_like_passkey_control_label("Sign in with passkey"));
        assert!(!looks_like_passkey_control_label("Remove passkey"));
        assert!(looks_like_passkey_enrollment_or_management_label(
            "Add passkey"
        ));
        assert!(looks_like_manual_checkpoint_label("Accept privacy policy"));
        assert!(looks_like_email_verification_body(
            "Check your email to continue"
        ));

        let safe_passkey = AuthenticationDetailedPasskeyControlObservation::ExplicitlyMarked(
            login_advance_observation("https://login.example.test/auth/passkey", "Use passkey"),
        );
        assert!((safe_passkey).authentication_passkey_control_evidence_is_safe());
        assert_eq!(parse_page_input_type(" PASSWORD "), PageInputType::Password);
    }
}
