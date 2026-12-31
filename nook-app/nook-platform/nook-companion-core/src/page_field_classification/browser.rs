//! Typed browser observations shared by synchronous field discovery and offscreen page scans.

use super::{
    AuthenticationAdvanceControlObservation, AuthenticationContainerIdentity,
    AuthenticationControlText, AuthenticationUsernameEvidence, LoginContextObservation,
    OneTimeCodeEntryEvidence, OneTimeCodeEntrySignals, PageInputFieldObservation, PageInputType,
    PageSecondFactorRoute,
};
use crate::recovery_code_language::RecoveryCodeSubject;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Necessary text for waking the corresponding classifier. A hit never
/// authorizes an action. Passkey terms use expanded identities, so their word
/// separators may be implicit in the original control label.
#[derive(Serialize, Tsify)]
pub struct IdleAuthenticationTextDependencies {
    #[tsify(type = "readonly string[]")]
    passkey_labels: Vec<AuthenticationControlText<'static>>,
    #[tsify(type = "readonly string[]")]
    recovery_instructions: Vec<AuthenticationControlText<'static>>,
    #[tsify(type = "readonly string[]")]
    setup_instructions: Vec<AuthenticationControlText<'static>>,
}

impl IdleAuthenticationTextDependencies {
    #[must_use]
    pub fn from_classifiers() -> Self {
        Self {
            passkey_labels: super::PASSKEY_OR_PLATFORM_AUTHENTICATOR_WORDS
                .iter()
                .copied()
                .map(AuthenticationControlText::from)
                .collect(),
            recovery_instructions: RecoveryCodeSubject::plural_phrases().collect(),
            setup_instructions:
                crate::AuthenticationAuthenticatorSetupCopy::authenticator_references().collect(),
        }
    }
}

/// The existing numeric wasm-bindgen route used by the browser message contract.
/// The domain enum's ordinary Serde representation is used by other callers.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(try_from = "BrowserRouteCode", into = "BrowserRouteCode")]
struct BrowserSecondFactorRoute(PageSecondFactorRoute);

#[derive(Deserialize, Serialize)]
#[serde(transparent)]
struct BrowserRouteCode(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Invalid page second-factor route")]
struct InvalidBrowserSecondFactorRoute;

impl TryFrom<BrowserRouteCode> for BrowserSecondFactorRoute {
    type Error = InvalidBrowserSecondFactorRoute;

    fn try_from(code: BrowserRouteCode) -> Result<Self, Self::Error> {
        [
            PageSecondFactorRoute::Unrelated,
            PageSecondFactorRoute::SecondFactor,
        ]
        .into_iter()
        .find(|route| *route as u32 == code.0)
        .map(Self)
        .ok_or(InvalidBrowserSecondFactorRoute)
    }
}

impl From<BrowserSecondFactorRoute> for BrowserRouteCode {
    fn from(route: BrowserSecondFactorRoute) -> Self {
        Self(route.0 as u32)
    }
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PageInputContext {
    login_context: bool,
    #[tsify(type = "PageSecondFactorRoute")]
    second_factor_route: BrowserSecondFactorRoute,
}

impl From<&LoginContextObservation> for PageInputContext {
    fn from(observation: &LoginContextObservation) -> Self {
        Self {
            login_context: observation.has_login_context(),
            second_factor_route: BrowserSecondFactorRoute(observation.second_factor_route()),
        }
    }
}

/// Raw DOM attributes and caller-supplied context for a standalone field.
#[derive(Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPageInput {
    input_type: String,
    disabled: bool,
    read_only: bool,
    #[tsify(type = "readonly string[]")]
    autocomplete_tokens: Vec<String>,
    identity_text: String,
    login_context: bool,
    #[tsify(type = "PageSecondFactorRoute")]
    second_factor_route: BrowserSecondFactorRoute,
    input_mode: String,
    max_length: i32,
    pattern: String,
}

impl From<BrowserPageInput> for PageInputClassification {
    fn from(input: BrowserPageInput) -> Self {
        let context = PageInputContext {
            login_context: input.login_context,
            second_factor_route: input.second_factor_route,
        };
        input.classify_in(&context)
    }
}

impl BrowserPageInput {
    fn classify_in(self, context: &PageInputContext) -> PageInputClassification {
        let field = PageInputFieldObservation {
            input_type: PageInputType::parse(&self.input_type),
            disabled: self.disabled,
            read_only: self.read_only,
            autocomplete_tokens: self.autocomplete_tokens,
            identity_text: self.identity_text,
            login_context: context.login_context.into(),
            one_time_code_entry: OneTimeCodeEntryEvidence::Observed(OneTimeCodeEntrySignals {
                second_factor_route: context.second_factor_route.0,
                input_mode: self.input_mode.as_str().into(),
                max_length: self.max_length.into(),
                pattern: self.pattern.as_str().into(),
            }),
        };
        let role = field.usable_authentication_role();
        PageInputClassification {
            authentication_username_evidence: field.username_evidence_for(&role),
            looks_like_username_field: role.is_username(),
            looks_like_one_time_code_field: role.is_one_time_code(),
        }
    }
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PageInputClassification {
    authentication_username_evidence: AuthenticationUsernameEvidence,
    looks_like_username_field: bool,
    looks_like_one_time_code_field: bool,
}

/// Echo the host's numeric identity, independent of the field's batch position.
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
struct PageInputRequestIndex(f64);

#[derive(Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PageInputFieldRequest {
    #[tsify(type = "number")]
    index: PageInputRequestIndex,
    observation: BrowserPageInput,
    login_context_observation: LoginContextObservation,
}

impl From<PageInputFieldRequest> for IndexedPageInputClassification {
    fn from(request: PageInputFieldRequest) -> Self {
        let context = PageInputContext::from(&request.login_context_observation);
        Self {
            index: request.index,
            login_context: context.login_context,
            field: request.observation.classify_in(&context),
        }
    }
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
#[tsify(hashmap_as_object)]
pub struct IndexedPageInputClassification {
    #[tsify(type = "number")]
    index: PageInputRequestIndex,
    login_context: bool,
    #[serde(flatten)]
    field: PageInputClassification,
}

#[derive(Deserialize, Serialize, Tsify)]
#[serde(rename_all = "kebab-case")]
enum PageInputLabelKind {
    AuthenticationContainerIdentity,
    LoginAdvance,
    ManualCheckpoint,
    PasskeyControl,
    EmailVerificationBody,
    OneTimeCodeAutoSubmitSignal,
}

#[derive(Deserialize, Serialize, Tsify)]
pub struct PageInputLabel {
    kind: PageInputLabelKind,
    value: String,
}

impl PageInputLabel {
    #[must_use]
    pub fn matches(&self) -> bool {
        match self.kind {
            PageInputLabelKind::AuthenticationContainerIdentity => matches!(
                AuthenticationControlText::from(self.value.as_str())
                    .authentication_container_identity(),
                AuthenticationContainerIdentity::Authentication
            ),
            PageInputLabelKind::LoginAdvance => {
                AuthenticationAdvanceControlObservation::looks_like_login_advance_control_label(
                    &self.value,
                )
            }
            PageInputLabelKind::ManualCheckpoint => {
                AuthenticationAdvanceControlObservation::looks_like_manual_checkpoint_label(
                    &self.value,
                )
            }
            PageInputLabelKind::PasskeyControl => {
                AuthenticationAdvanceControlObservation::looks_like_passkey_control_label(
                    &self.value,
                )
            }
            PageInputLabelKind::EmailVerificationBody => {
                AuthenticationAdvanceControlObservation::looks_like_email_verification_body(
                    &self.value,
                )
            }
            PageInputLabelKind::OneTimeCodeAutoSubmitSignal => {
                AuthenticationControlText::from(self.value.as_str())
                    .looks_like_one_time_code_auto_submit_signal()
            }
        }
    }
}

#[derive(Serialize, Tsify)]
struct ClassifiedPageInputLabel {
    #[serde(flatten)]
    label: PageInputLabel,
    matches: bool,
}

impl From<PageInputLabel> for ClassifiedPageInputLabel {
    fn from(label: PageInputLabel) -> Self {
        Self {
            matches: label.matches(),
            label,
        }
    }
}

#[derive(Deserialize, Tsify)]
pub struct PageInputsObservation {
    #[tsify(type = "readonly PageInputFieldRequest[]")]
    fields: Vec<PageInputFieldRequest>,
    #[tsify(type = "readonly PageInputLabel[]")]
    labels: Vec<PageInputLabel>,
}

#[derive(Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
#[tsify(hashmap_as_object)]
pub struct PageInputsClassification {
    fields: Vec<IndexedPageInputClassification>,
    strongest_authentication_username_evidence: AuthenticationUsernameEvidence,
    username_evidence_by_strength: Vec<AuthenticationUsernameEvidence>,
    labels: Vec<ClassifiedPageInputLabel>,
}

impl From<PageInputsObservation> for PageInputsClassification {
    fn from(page: PageInputsObservation) -> Self {
        let fields: Vec<_> = page
            .fields
            .into_iter()
            .map(IndexedPageInputClassification::from)
            .collect();
        let evidence: Vec<_> = fields
            .iter()
            .map(|result| result.field.authentication_username_evidence)
            .collect();
        Self {
            fields,
            strongest_authentication_username_evidence:
                AuthenticationUsernameEvidence::strongest_authentication_username_evidence(
                    &evidence,
                ),
            username_evidence_by_strength: AuthenticationUsernameEvidence::BY_STRENGTH.to_vec(),
            labels: page
                .labels
                .into_iter()
                .map(ClassifiedPageInputLabel::from)
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct PageFixture;

    impl PageFixture {
        fn field() -> BrowserPageInput {
            BrowserPageInput {
                input_type: "text".into(),
                disabled: false,
                read_only: false,
                autocomplete_tokens: vec![],
                identity_text: String::new(),
                login_context: false,
                second_factor_route: BrowserSecondFactorRoute(PageSecondFactorRoute::Unrelated),
                input_mode: String::new(),
                max_length: -1,
                pattern: String::new(),
            }
        }

        fn email() -> BrowserPageInput {
            BrowserPageInput {
                input_type: "email".into(),
                autocomplete_tokens: vec!["email".into()],
                ..Self::field()
            }
        }

        fn otp() -> BrowserPageInput {
            BrowserPageInput {
                identity_text: "ctl00$MainContent$txtValue".into(),
                input_mode: " numeric ".into(),
                pattern: r"\d{6}".into(),
                ..Self::field()
            }
        }

        fn context() -> LoginContextObservation {
            LoginContextObservation {
                form_identity: String::new(),
                ancestor_identities: vec![],
                advance_control_label: "Submit".into(),
                path_context: "/ example.test".into(),
            }
        }

        fn challenge() -> LoginContextObservation {
            LoginContextObservation {
                path_context: "/twofa/totp/ example.test".into(),
                ..Self::context()
            }
        }
    }

    #[test]
    fn idle_labels_cover_normalized_passkey_controls_without_standalone_pass() {
        let terms = IdleAuthenticationTextDependencies::from_classifiers();
        let labels: Vec<_> = terms
            .passkey_labels
            .into_iter()
            .map(|AuthenticationControlText { value }| value)
            .collect();
        assert!(!labels.contains(&"pass"));
        for label in [
            "passKey",
            "PASSKEY",
            "webauthn",
            "security-key",
            "hardware_key",
            "fido2",
            "touch.ID",
            "face/ID",
            "windows#hello",
            "security\u{85}key",
        ] {
            assert!(
                AuthenticationAdvanceControlObservation::looks_like_passkey_control_label(label)
            );
            let expanded = AuthenticationControlText::from(label).expand_identity_text();
            assert!(AuthenticationControlText::from(expanded.as_str()).contains_any_word(&labels));
        }
    }

    #[test]
    fn idle_instructions_cover_each_recovery_subject_and_setup_reference() -> anyhow::Result<()> {
        use crate::{
            AuthenticationAuthenticatorSetupCopy, AuthenticationAuthenticatorSetupEvidence,
            AuthenticationAuthenticatorSetupObservation, AuthenticationBackupCodesEvidence,
            AuthenticationBackupCodesObservation, AuthenticationQrMediaObservation,
            BackupCodeCandidatePresence,
        };

        let terms = IdleAuthenticationTextDependencies::from_classifiers();
        for copy in [
            "SAVE BACKUP CODES!",
            "Print recovery codes.",
            "Keep emergency codes",
        ] {
            let recovery = AuthenticationBackupCodesEvidence {
                text: copy,
                candidate_presence: BackupCodeCandidatePresence::Absent,
            };
            assert_eq!(
                AuthenticationBackupCodesObservation::from(recovery),
                AuthenticationBackupCodesObservation::Present
            );
            let normalized = copy.to_ascii_lowercase();
            assert!(
                terms
                    .recovery_instructions
                    .iter()
                    .any(|AuthenticationControlText { value }| normalized.contains(*value))
            );
        }
        for copy in [
            "Scan QR with Authenticator",
            "Enter setup key in your authentication app",
            "Scan QR using your TOTP app.",
        ] {
            let setup = AuthenticationAuthenticatorSetupEvidence {
                visible_context_copy: AuthenticationAuthenticatorSetupCopy::try_from(
                    copy.to_owned(),
                )?,
                qr_media: AuthenticationQrMediaObservation::Present,
            };
            assert_eq!(
                AuthenticationAuthenticatorSetupObservation::from(&setup),
                AuthenticationAuthenticatorSetupObservation::Present
            );
            let normalized = copy.to_ascii_lowercase();
            assert!(
                terms
                    .setup_instructions
                    .iter()
                    .any(|AuthenticationControlText { value }| normalized.contains(*value))
            );
        }
        Ok(())
    }

    #[test]
    fn page_fields_override_standalone_context_and_preserve_host_identity_and_order()
    -> serde_json::Result<()> {
        assert_eq!(
            PageInputClassification::from(PageFixture::email()).authentication_username_evidence,
            AuthenticationUsernameEvidence::StandardsBasedEmail
        );
        assert!(!PageInputClassification::from(PageFixture::otp()).looks_like_one_time_code_field);

        let login = LoginContextObservation {
            ancestor_identities: vec!["panel".into(), "login-form".into()],
            ..PageFixture::context()
        };
        let page = PageInputsObservation {
            fields: vec![
                PageInputFieldRequest {
                    index: PageInputRequestIndex(29.0),
                    observation: PageFixture::email(),
                    login_context_observation: login.clone(),
                },
                PageInputFieldRequest {
                    index: PageInputRequestIndex(3.0),
                    observation: PageFixture::otp(),
                    login_context_observation: PageFixture::challenge(),
                },
                PageInputFieldRequest {
                    index: PageInputRequestIndex(29.0),
                    observation: BrowserPageInput {
                        read_only: true,
                        ..PageFixture::email()
                    },
                    login_context_observation: login,
                },
            ],
            labels: vec![],
        };
        let result = PageInputsClassification::from(page);
        assert_eq!(
            serde_json::to_value(result.fields)?,
            json!([
                {"index": 29.0, "loginContext": true, "authenticationUsernameEvidence": "strong",
                 "looksLikeUsernameField": true, "looksLikeOneTimeCodeField": false},
                {"index": 3.0, "loginContext": false, "authenticationUsernameEvidence": "absent",
                 "looksLikeUsernameField": false, "looksLikeOneTimeCodeField": true},
                {"index": 29.0, "loginContext": true, "authenticationUsernameEvidence": "absent",
                 "looksLikeUsernameField": false, "looksLikeOneTimeCodeField": false}
            ])
        );
        assert_eq!(
            result.strongest_authentication_username_evidence,
            AuthenticationUsernameEvidence::Strong
        );
        assert_eq!(
            result.username_evidence_by_strength,
            AuthenticationUsernameEvidence::BY_STRENGTH
        );
        Ok(())
    }

    #[test]
    fn page_preserves_empty_field_ranking_and_duplicate_ordered_label_results()
    -> serde_json::Result<()> {
        let cases = [
            ("login-advance", "next", true),
            ("manual-checkpoint", "accept terms", true),
            ("authentication-container-identity", "reset_base", false),
            ("passkey-control", "Sign in with a passkey", true),
            ("email-verification-body", "Check your email", true),
            (
                "one-time-code-auto-submit-signal",
                "oninput=this.form.requestSubmit()",
                true,
            ),
            ("login-advance", "delete account", false),
            ("login-advance", "next", true),
        ];
        let labels: Vec<_> = cases
            .iter()
            .map(|(kind, value, _)| json!({ "kind": kind, "value": value }))
            .collect();
        let page: PageInputsObservation =
            serde_json::from_value(json!({"fields": [], "labels": labels}))?;
        let result = PageInputsClassification::from(page);
        assert!(result.fields.is_empty());
        assert_eq!(
            result.strongest_authentication_username_evidence,
            AuthenticationUsernameEvidence::Absent
        );
        let expected: Vec<_> = cases
            .iter()
            .map(|(kind, value, matches)| json!({"kind": kind, "value": value, "matches": matches}))
            .collect();
        assert_eq!(serde_json::to_value(result.labels)?, json!(expected));
        Ok(())
    }

    #[test]
    fn standalone_observations_preserve_numeric_routes_and_reject_unknown_typed_values()
    -> serde_json::Result<()> {
        let context = PageInputContext::from(&PageFixture::challenge());
        assert_eq!(
            serde_json::to_value(context)?,
            json!({"loginContext":false,"secondFactorRoute":1})
        );

        let field = BrowserPageInput {
            second_factor_route: serde_json::from_value(json!(1))?,
            ..PageFixture::otp()
        };
        assert!(PageInputClassification::from(field).looks_like_one_time_code_field);
        assert!(serde_json::from_value::<BrowserSecondFactorRoute>(json!(2)).is_err());
        assert!(
            serde_json::from_value::<PageInputLabel>(json!({"kind":"unknown","value":""})).is_err()
        );
        Ok(())
    }
}
