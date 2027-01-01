#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::NookError;
use crate::TypedOutput;
use nook_core::{AuthenticationWorkflowMatch, SecretId, WebsiteLoginSaveDecision};
use secrecy::{ExposeSecret, SecretString};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// Generated structural input for one explicitly selected credential value.
#[derive(serde::Serialize, serde::Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct NookFocusedLoginFillRequest {
    #[tsify(type = "string")]
    pub secret_id: SecretId,
    #[tsify(type = "string")]
    pub origin: nook_core::FocusedLoginFillOrigin,
    #[tsify(type = "keyof typeof CredentialKind")]
    pub credential: nook_core::CredentialKind,
}

/// Short-lived selected value; freeing this wrapper zeroizes its Rust owner.
#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookFocusedLoginFillCredential {
    credential: nook_core::FocusedLoginFillCredential,
}

#[wasm_bindgen]
impl NookFocusedLoginFillCredential {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn value(&self) -> String {
        self.credential.as_str().to_owned()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookLoginAccount {
    secret_id: String,
    username: String,
    website_url: String,
    pub(crate) website_host: nook_core::WebsiteHost,
}

#[wasm_bindgen]
pub struct NookAuthenticationPageObservation(nook_core::AuthenticationPageObservation);

#[wasm_bindgen]
impl NookAuthenticationPageObservation {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: accepts browser-observed field and account counts as JavaScript Number scalars"
        )
    )]
    pub fn new(
        username_field_count: u32,
        current_password_field_count: u32,
        new_password_field_count: u32,
        generic_password_field_count: u32,
        one_time_code_field_count: u32,
        manual_checkpoint_present: bool,
        authenticator_setup_hint: bool,
        backup_codes_hint: bool,
        passkey_control_present: bool,
        matching_passkey_account_count: u32,
    ) -> Self {
        Self(nook_core::AuthenticationPageObservation {
            username_field_count: username_field_count.into(),
            current_password_field_count: current_password_field_count.into(),
            new_password_field_count: new_password_field_count.into(),
            generic_password_field_count: generic_password_field_count.into(),
            one_time_code_field_count: one_time_code_field_count.into(),
            manual_checkpoint_present,
            authenticator_setup_hint,
            backup_codes_hint,
            passkey_control_present,
            matching_passkey_account_count: matching_passkey_account_count.into(),
        })
    }
}

#[wasm_bindgen]
#[derive(Debug, PartialEq, Eq)]
pub struct NookAuthenticationPageObservations(Vec<nook_core::AuthenticationPageObservation>);

#[wasm_bindgen]
impl NookAuthenticationPageObservations {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn add(&mut self, observation: &NookAuthenticationPageObservation) {
        let Self(observations) = self;
        observations.push(observation.into());
    }
}

impl From<&NookAuthenticationPageObservations> for NookAuthenticationWorkflowMatch {
    fn from(
        NookAuthenticationPageObservations(observations): &NookAuthenticationPageObservations,
    ) -> Self {
        Self::from(
            AuthenticationWorkflowMatch::classify_authentication_workflow_candidates(observations),
        )
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn authentication_page_observations_are_valid(
    observations: &NookAuthenticationPageObservations,
) -> bool {
    let NookAuthenticationPageObservations(batch) = observations;
    nook_core::AuthenticationPageObservation::authentication_page_observations_are_valid(batch)
}

impl From<&NookAuthenticationPageObservation> for nook_core::AuthenticationPageObservation {
    fn from(
        NookAuthenticationPageObservation(observation): &NookAuthenticationPageObservation,
    ) -> Self {
        *observation
    }
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookAuthenticationWorkflowSnapshot(nook_core::AuthenticationWorkflowSnapshot);

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookAuthenticationWorkflowMatchState {
    NoMatch,
    Rejected,
    Matched,
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookAuthenticationWorkflowMatch(nook_core::AuthenticationWorkflowMatch);

#[wasm_bindgen]
impl NookAuthenticationWorkflowMatch {
    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookAuthenticationWorkflowMatchState {
        match self.0 {
            AuthenticationWorkflowMatch::NoMatch => NookAuthenticationWorkflowMatchState::NoMatch,
            AuthenticationWorkflowMatch::Rejected => NookAuthenticationWorkflowMatchState::Rejected,
            AuthenticationWorkflowMatch::Matched(_) => {
                NookAuthenticationWorkflowMatchState::Matched
            }
        }
    }

    pub fn snapshot(&self) -> Result<NookAuthenticationWorkflowSnapshot, crate::NookRejection> {
        match self.0 {
            AuthenticationWorkflowMatch::NoMatch => {
                Err(NookError::invariant("authentication workflow was not detected").into())
            }
            AuthenticationWorkflowMatch::Rejected => Err(NookError::invariant(
                "authentication workflow observations were rejected",
            )
            .into()),
            AuthenticationWorkflowMatch::Matched(snapshot) => {
                Ok(NookAuthenticationWorkflowSnapshot::from(snapshot))
            }
        }
    }
}

#[wasm_bindgen]
pub struct NookAuthenticationOutcomeObservation(nook_core::AuthenticationOutcomeObservation);

#[wasm_bindgen]
impl NookAuthenticationOutcomeObservation {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: accepts elapsed authentication milliseconds as a JavaScript Number scalar"
        )
    )]
    pub fn new(
        navigated_away_from_auth_path: bool,
        auth_fields_present: bool,
        success_marker_present: bool,
        error_marker_present: bool,
        same_document_mutation: bool,
        in_iframe: bool,
        elapsed_ms: u32,
    ) -> Self {
        Self(nook_core::AuthenticationOutcomeObservation {
            navigated_away_from_auth_path,
            auth_fields_present,
            success_marker_present,
            error_marker_present,
            same_document_mutation,
            in_iframe,
            elapsed_ms: elapsed_ms.into(),
        })
    }
}
impl From<&NookAuthenticationOutcomeObservation> for nook_core::AuthenticationOutcomeObservation {
    fn from(
        NookAuthenticationOutcomeObservation(observation): &NookAuthenticationOutcomeObservation,
    ) -> Self {
        *observation
    }
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookAuthenticationOutcomeVerdict(nook_core::AuthenticationOutcomeVerdict);

#[wasm_bindgen]
impl NookAuthenticationOutcomeVerdict {
    #[wasm_bindgen(getter)]
    pub fn verdict(&self) -> nook_core::AuthenticationOutcomeVerdict {
        self.0
    }

    #[wasm_bindgen(getter, js_name = allowsCredentialCommit)]
    pub fn allows_credential_commit(&self) -> bool {
        self.0.allows_credential_commit()
    }
}

#[wasm_bindgen]
impl NookAuthenticationWorkflowSnapshot {
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> nook_core::AuthenticationWorkflowKind {
        self.0.kind
    }

    #[wasm_bindgen(getter, js_name = kindName)]
    pub fn kind_name(&self) -> js_sys::JsString {
        use nook_core::AuthenticationWorkflowKind;
        let Self(snapshot) = self;
        match snapshot.kind {
            AuthenticationWorkflowKind::Login => "login".into(),
            AuthenticationWorkflowKind::Signup => "signup".into(),
            AuthenticationWorkflowKind::PasswordChange => "password-change".into(),
            AuthenticationWorkflowKind::TotpChallenge => "totp-challenge".into(),
            AuthenticationWorkflowKind::TotpEnrollment => "totp-enrollment".into(),
            AuthenticationWorkflowKind::Manual => "manual".into(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn stage(&self) -> nook_core::AuthenticationWorkflowStage {
        self.0.stage
    }

    #[wasm_bindgen(getter, js_name = stageName)]
    pub fn stage_name(&self) -> js_sys::JsString {
        use nook_core::AuthenticationWorkflowStage;
        let Self(snapshot) = self;
        match snapshot.stage {
            AuthenticationWorkflowStage::Credentials => "credentials".into(),
            AuthenticationWorkflowStage::SecondFactor => "second-factor".into(),
            AuthenticationWorkflowStage::Verification => "verification".into(),
            AuthenticationWorkflowStage::Setup => "setup".into(),
            AuthenticationWorkflowStage::Recovery => "recovery".into(),
            AuthenticationWorkflowStage::Manual => "manual".into(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn action(&self) -> nook_core::AuthenticationWorkflowAction {
        self.0.action
    }

    #[wasm_bindgen(getter, js_name = actionName)]
    pub fn action_name(&self) -> js_sys::JsString {
        use nook_core::AuthenticationWorkflowAction;
        let Self(snapshot) = self;
        match snapshot.action {
            AuthenticationWorkflowAction::ContinueWithNook => "continue-with-nook".into(),
            AuthenticationWorkflowAction::GeneratePassword => "generate-password".into(),
            AuthenticationWorkflowAction::FillTotp => "fill-totp".into(),
            AuthenticationWorkflowAction::EnrollAuthenticator => "enroll-authenticator".into(),
            AuthenticationWorkflowAction::UsePasskey => "use-passkey".into(),
            AuthenticationWorkflowAction::CreatePasskey => "create-passkey".into(),
            AuthenticationWorkflowAction::TakeOver => "take-over".into(),
            AuthenticationWorkflowAction::SaveBackupCodes => "save-backup-codes".into(),
        }
    }

    #[wasm_bindgen(getter, js_name = currentStep)]
    pub fn current_step(
        &self,
    ) -> Result<tsify::Ts<nook_core::AuthenticationWorkflowCurrentStep>, crate::NookRejection> {
        Ok(self.0.current_step.encode()?)
    }

    #[wasm_bindgen(getter, js_name = totalSteps)]
    pub fn total_steps(
        &self,
    ) -> Result<tsify::Ts<nook_core::AuthenticationWorkflowTotalSteps>, crate::NookRejection> {
        Ok(self.0.total_steps.encode()?)
    }

    #[wasm_bindgen(getter, js_name = approvalRequirement)]
    pub fn approval_requirement(
        &self,
    ) -> Result<tsify::Ts<nook_core::AuthenticationApprovalRequirement>, crate::NookRejection> {
        let result = { self.0.approval_requirement };
        Ok(result.encode()?)
    }

    #[wasm_bindgen(getter, js_name = savedLoginCapability)]
    pub fn saved_login_capability(
        &self,
    ) -> Result<tsify::Ts<nook_core::AuthenticationSavedLoginCapability>, crate::NookRejection>
    {
        let result = { self.0.saved_login_capability() };
        Ok(result.encode()?)
    }

    #[wasm_bindgen(getter, js_name = observationIndex)]
    pub fn observation_index(
        &self,
    ) -> Result<tsify::Ts<nook_core::AuthenticationWorkflowObservationIndex>, crate::NookRejection>
    {
        Ok(self.0.observation_index.encode()?)
    }
}

impl From<nook_core::LoginAccountMetadata> for NookLoginAccount {
    fn from(projection: nook_core::LoginAccountMetadata) -> Self {
        Self {
            secret_id: projection.secret_id.to_string(),
            username: projection.username.into(),
            website_url: projection.website_url.into(),
            website_host: projection.website_host,
        }
    }
}

#[wasm_bindgen]
impl NookLoginAccount {
    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> String {
        self.secret_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn username(&self) -> String {
        self.username.clone()
    }

    #[wasm_bindgen(getter, js_name = websiteUrl)]
    pub fn website_url(&self) -> String {
        self.website_url.clone()
    }

    #[wasm_bindgen(getter, js_name = websiteHost)]
    pub fn website_host(&self) -> Result<tsify::Ts<nook_core::WebsiteHost>, crate::NookRejection> {
        Ok(self.website_host.encode()?)
    }
}

#[wasm_bindgen]
pub struct NookLoginFillCredential {
    username: SecretString,
    password: SecretString,
}

#[wasm_bindgen]
impl NookLoginFillCredential {
    pub(crate) fn new(username: String, password: String) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn username(&self) -> String {
        self.username.expose_secret().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn password(&self) -> String {
        self.password.expose_secret().to_owned()
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookWebsiteLoginSaveDecision {
    Create,
    Update,
    AlreadySaved,
    Invalid,
}

#[wasm_bindgen]
pub struct NookWebsiteLoginSavePlan {
    decision: NookWebsiteLoginSaveDecision,
    target: WebsiteLoginSaveTarget,
}

enum WebsiteLoginSaveTarget {
    NoExistingSecret,
    ExistingSecret(String),
}

impl From<WebsiteLoginSaveDecision> for NookWebsiteLoginSavePlan {
    fn from(decision: WebsiteLoginSaveDecision) -> Self {
        match decision {
            WebsiteLoginSaveDecision::Create => Self {
                decision: NookWebsiteLoginSaveDecision::Create,
                target: WebsiteLoginSaveTarget::NoExistingSecret,
            },
            WebsiteLoginSaveDecision::Invalid => Self {
                decision: NookWebsiteLoginSaveDecision::Invalid,
                target: WebsiteLoginSaveTarget::NoExistingSecret,
            },
            WebsiteLoginSaveDecision::Update { secret_id } => Self {
                decision: NookWebsiteLoginSaveDecision::Update,
                target: WebsiteLoginSaveTarget::ExistingSecret(secret_id.to_string()),
            },
            WebsiteLoginSaveDecision::AlreadySaved { secret_id } => Self {
                decision: NookWebsiteLoginSaveDecision::AlreadySaved,
                target: WebsiteLoginSaveTarget::ExistingSecret(secret_id.to_string()),
            },
        }
    }
}

#[wasm_bindgen]
impl NookWebsiteLoginSavePlan {
    #[wasm_bindgen(getter)]
    pub fn decision(&self) -> NookWebsiteLoginSaveDecision {
        self.decision
    }

    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> Result<String, crate::NookRejection> {
        match &self.target {
            WebsiteLoginSaveTarget::NoExistingSecret => Err(NookError::invariant(
                "login save decision does not target an existing secret",
            )
            .into()),
            WebsiteLoginSaveTarget::ExistingSecret(secret_id) => Ok(secret_id.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{CredentialKind, FocusedLoginFillOrigin};

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn focused_request_round_trip_keeps_exact_generated_shape() -> anyhow::Result<()> {
        let request = NookFocusedLoginFillRequest {
            secret_id: SecretId::parse("secret_SMypl8K0w9a")?,
            origin: FocusedLoginFillOrigin::try_from("https://example.com/".to_owned())?,
            credential: CredentialKind::Username,
        };
        let encoded = serde_json::to_string(&request)?;
        let decoded: NookFocusedLoginFillRequest = serde_json::from_str(&encoded)?;
        assert_eq!(decoded.secret_id, request.secret_id);
        assert!(
            decoded.origin.eq(&request.origin),
            "the focused login request changed the origin on round trip"
        );
        assert_eq!(decoded.credential, request.credential);
        assert_eq!(
            encoded,
            r#"{"secret_id":"secret_SMypl8K0w9a","origin":"https://example.com/","credential":"Username"}"#
        );
        assert!(serde_json::from_str::<NookFocusedLoginFillRequest>(r#"{"secret_id":"secret_SMypl8K0w9a","origin":"https://example.com/","credential":"Unavailable"}"#).is_err());
        assert!(
            serde_json::from_str::<NookFocusedLoginFillRequest>(
                r#"{"secret_id":"secret_SMypl8K0w9a","origin":"https://","credential":"Username"}"#
            )
            .is_err()
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::SecretId;
    use nook_core::{
        AuthenticationApprovalRequirement, AuthenticationOutcomeVerdict,
        AuthenticationSavedLoginCapability, AuthenticationWorkflowAction,
        AuthenticationWorkflowKind, AuthenticationWorkflowMatch, AuthenticationWorkflowSnapshot,
        AuthenticationWorkflowStage, WebsiteHost,
    };
    use nook_core::{AuthenticationOutcomeObservation, WebsiteLoginSaveDecision};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn authentication_observation_and_snapshot_wrappers_project_fields()
    -> Result<(), crate::NookRejection> {
        let observation =
            NookAuthenticationPageObservation::new(1, 1, 0, 0, 1, false, true, false, true, 2);
        let mut observations = NookAuthenticationPageObservations::new();
        observations.add(&observation);
        assert_eq!(
            observations,
            NookAuthenticationPageObservations(vec![
                nook_core::AuthenticationPageObservation::from(&observation)
            ])
        );

        let outcome =
            NookAuthenticationOutcomeObservation::new(true, false, true, false, true, false, 120);
        assert!(AuthenticationOutcomeObservation::from(&outcome).navigated_away_from_auth_path);

        let snapshot = AuthenticationWorkflowSnapshot {
            kind: AuthenticationWorkflowKind::Login,
            stage: AuthenticationWorkflowStage::Credentials,
            action: AuthenticationWorkflowAction::ContinueWithNook,
            current_step: 1u8.into(),
            total_steps: 3u8.into(),
            approval_requirement: AuthenticationApprovalRequirement::ExplicitUserApproval,
            saved_login_capability: AuthenticationSavedLoginCapability::FillSavedLogin,
            observation_index: 1u32.into(),
        };
        let matched =
            NookAuthenticationWorkflowMatch::from(AuthenticationWorkflowMatch::Matched(snapshot));
        assert_eq!(
            matched.state(),
            NookAuthenticationWorkflowMatchState::Matched
        );
        let snapshot = matched.snapshot().unwrap();
        assert_eq!(snapshot.kind(), AuthenticationWorkflowKind::Login);
        assert_eq!(snapshot.kind_name(), "login");
        assert_eq!(snapshot.stage(), AuthenticationWorkflowStage::Credentials);
        assert_eq!(snapshot.stage_name(), "credentials");
        assert_eq!(
            snapshot.action(),
            AuthenticationWorkflowAction::ContinueWithNook
        );
        assert_eq!(snapshot.action_name(), "continue-with-nook");
        assert_eq!(snapshot.current_step()?.to_rust()?, 1.into());
        assert_eq!(snapshot.total_steps()?.to_rust()?, 3.into());
        assert_eq!(
            snapshot.approval_requirement()?.to_rust()?,
            AuthenticationApprovalRequirement::ExplicitUserApproval
        );
        assert_eq!(
            snapshot.saved_login_capability()?.to_rust()?,
            AuthenticationSavedLoginCapability::FillSavedLogin
        );
        assert_eq!(snapshot.observation_index()?.to_rust()?, 1.into());

        let no_match = NookAuthenticationWorkflowMatch::from(AuthenticationWorkflowMatch::NoMatch);
        assert_eq!(
            no_match.state(),
            NookAuthenticationWorkflowMatchState::NoMatch
        );
        assert!(no_match.snapshot().is_err());
        let rejected = NookAuthenticationWorkflowMatch::from(AuthenticationWorkflowMatch::Rejected);
        assert_eq!(
            rejected.state(),
            NookAuthenticationWorkflowMatchState::Rejected
        );
        assert!(rejected.snapshot().is_err());

        for (verdict, allows) in [
            (AuthenticationOutcomeVerdict::Sufficient, true),
            (AuthenticationOutcomeVerdict::Insufficient, false),
            (AuthenticationOutcomeVerdict::Conflicting, false),
            (AuthenticationOutcomeVerdict::Timeout, false),
        ] {
            let projected = NookAuthenticationOutcomeVerdict::from(verdict);
            assert_eq!(projected.verdict(), verdict);
            assert_eq!(projected.allows_credential_commit(), allows);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn login_account_and_save_plan_wrappers_project_success_and_errors() -> anyhow::Result<()> {
        let id = SecretId::from_vault_record("secret_hhhhhhhhhhh");
        let account = NookLoginAccount::from(nook_core::LoginAccountMetadata {
            secret_id: id.clone(),
            website_url: "https://login.example.test/path".to_owned().into(),
            username: "alice".to_owned().into(),
            website_host: WebsiteHost::try_from("https://login.example.test/path")?,
        });
        assert_eq!(account.secret_id(), "secret_hhhhhhhhhhh");
        assert_eq!(account.username(), "alice");
        assert_eq!(account.website_url(), "https://login.example.test/path");
        assert_eq!(
            wasm_bindgen::JsValue::from(crate::test_fixtures::WasmFixture::js(
                account.website_host()
            )?),
            "login.example.test"
        );

        let credential = NookLoginFillCredential::new("alice".into(), "secret".into());
        let expected_fill = credential.username() == "alice" && credential.password() == "secret";
        assert!(expected_fill);
        let diagnostic = format!("{:?} {:?}", credential.username, credential.password);
        assert!(!diagnostic.contains("alice"));
        assert!(!diagnostic.contains("secret"));

        for (decision, expected, has_id) in [
            (
                WebsiteLoginSaveDecision::Create,
                NookWebsiteLoginSaveDecision::Create,
                false,
            ),
            (
                WebsiteLoginSaveDecision::Invalid,
                NookWebsiteLoginSaveDecision::Invalid,
                false,
            ),
            (
                WebsiteLoginSaveDecision::Update {
                    secret_id: id.clone(),
                },
                NookWebsiteLoginSaveDecision::Update,
                true,
            ),
            (
                WebsiteLoginSaveDecision::AlreadySaved {
                    secret_id: id.clone(),
                },
                NookWebsiteLoginSaveDecision::AlreadySaved,
                true,
            ),
        ] {
            let plan = NookWebsiteLoginSavePlan::from(decision);
            assert_eq!(plan.decision(), expected);
            assert_eq!(plan.secret_id().is_ok(), has_id);
        }
        Ok(())
    }
}
