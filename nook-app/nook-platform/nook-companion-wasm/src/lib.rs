//! Thin WASM exports for portable auth-companion heuristics and host policy.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_raw_numeric_api_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]
#![allow(
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::uninlined_format_args
)]
use nook_companion_core::AuthenticationOutcomeDecision;
use tsify::Tsify;
use wasm_bindgen::JsError;

use nook_companion_core::AuthenticationUsernameEvidence;
use nook_companion_core::BackupCodePageText;
use wasm_bindgen::prelude::wasm_bindgen;

mod authentication_action_projection;
mod error;
#[cfg(test)]
use error::BridgeTestError;
use error::WasmValueError;
mod login_save;
pub use login_save::*;
mod authentication_login_checklist;
pub use authentication_action_projection::*;
pub use authentication_login_checklist::*;
mod account_picker_authorization;
mod authentication_control_actuation;
mod authentication_observation_binding;
mod authentication_workflow;
mod authenticator_code_response;
mod browser_tab_target;
mod companion_pairing;
mod companion_protocol;
mod credential_fill;
mod extension_pairing;
mod extension_persistence;
mod google_two_step_login;
mod grant_authority;
mod page_form_policy;
mod personal_field_fill;
mod response_decoding;
mod site_secret_listing;
mod vault_host_policy;

pub use account_picker_authorization::*;
pub use authentication_control_actuation::*;
pub use authentication_observation_binding::*;
pub use authentication_workflow::*;
pub use authenticator_code_response::*;
pub use browser_tab_target::*;
pub use companion_pairing::*;
pub use companion_protocol::*;
pub use credential_fill::*;
pub use extension_pairing::*;
pub use extension_persistence::*;
pub use google_two_step_login::*;
pub use grant_authority::*;
pub use page_form_policy::*;
pub use personal_field_fill::*;
pub use response_decoding::*;
pub use site_secret_listing::*;
pub use vault_host_policy::*;

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn page_has_backup_code_hint(text: &str) -> bool {
    BackupCodePageText::from(text).page_has_backup_code_hint()
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn contains_backup_code_candidate(text: &str) -> bool {
    BackupCodePageText::from(text).contains_backup_code_candidate()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extract_backup_code_candidates(
    text: String,
) -> Result<tsify::Ts<nook_companion_core::BackupCodeCandidates>, JsError> {
    let text = zeroize::Zeroizing::new(text);
    BackupCodePageText::from(text.as_str())
        .extract_backup_code_candidates()
        .into_ts()
        .map_err(|_: tsify::Error| WasmValueError::BackupCodeProjection.into())
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn authentication_username_evidence(
    field: &NookPageInputFieldObservation,
) -> Result<tsify::Ts<nook_companion_core::AuthenticationUsernameEvidence>, wasm_bindgen::JsError> {
    let result = <&nook_companion_core::PageInputFieldObservation>::from(field)
        .authentication_username_evidence();
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn strongest_authentication_username_evidence(
    evidence: Vec<tsify::Ts<nook_companion_core::AuthenticationUsernameEvidence>>,
) -> Result<tsify::Ts<nook_companion_core::AuthenticationUsernameEvidence>, wasm_bindgen::JsError> {
    let evidence = evidence
        .into_iter()
        .map(|value| value.to_rust())
        .collect::<Result<Vec<_>, _>>()
        .map_err(WasmValueError::decode)?;
    let result =
        { AuthenticationUsernameEvidence::strongest_authentication_username_evidence(&evidence) };
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

/// Username evidence strongest first, so a host picks the strongest of any
/// field subset without keeping its own order.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn authentication_username_evidence_by_strength() -> Result<
    Vec<tsify::Ts<nook_companion_core::AuthenticationUsernameEvidence>>,
    wasm_bindgen::JsError,
> {
    AuthenticationUsernameEvidence::BY_STRENGTH
        .iter()
        .map(Tsify::into_ts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(WasmValueError::output)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn classify_companion_authentication_outcome(
    input: &tsify::Ts<nook_companion_core::AuthenticationOutcomeClassification>,
) -> Result<tsify::Ts<nook_companion_core::AuthenticationOutcomeDecision>, wasm_bindgen::JsError> {
    let input = input.to_rust().map_err(WasmValueError::decode)?;
    let result = { AuthenticationOutcomeDecision::classify(input.observation, input.timeout_ms) };
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn classify_companion_authentication_outcome_with_default_timeout(
    observation: &tsify::Ts<nook_companion_core::AuthenticationOutcomeObservation>,
) -> Result<tsify::Ts<nook_companion_core::AuthenticationOutcomeDecision>, wasm_bindgen::JsError> {
    let observation = observation.to_rust().map_err(WasmValueError::decode)?;
    let result = {
        AuthenticationOutcomeDecision::classify(
            observation,
            nook_companion_core::DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS,
        )
    };
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn validate_companion_authentication_outcome_decision(
    decision: &tsify::Ts<nook_companion_core::AuthenticationOutcomeDecision>,
) -> Result<tsify::Ts<nook_companion_core::AuthenticationOutcomeDecision>, wasm_bindgen::JsError> {
    let decision = decision.to_rust().map_err(WasmValueError::decode)?;
    let result = { decision };
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_companion_core::{
        AuthenticationApprovalRequirement, AuthenticationPilotPresentationCapability,
        AuthenticationSavedLoginCapability, AuthenticationWorkflowAction,
        AuthenticationWorkflowKind, AuthenticationWorkflowMatch, AuthenticationWorkflowStage,
        PageInputType, PageSecondFactorRoute,
    };
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn detailed_workflow_wasm_export_rejects_unbounded_handler_facts() {
        let input = nook_companion_core::AuthenticationPageObservationFactsBatch {
            observations: vec![nook_companion_core::AuthenticationPageObservationFacts {
                ceremony: nook_companion_core::AuthenticationCeremonyObservationFacts {
                    one_time_code_handler_signals: vec![
                        "x".repeat(nook_companion_core::MAX_AUTHENTICATION_CONTROL_TEXT_BYTES + 1),
                    ],
                    ..Default::default()
                },
                ..Default::default()
            }],
        };
        assert!(matches!(
            (input).classify(),
            AuthenticationWorkflowMatch::Rejected
        ));
    }
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn username_evidence_exports_preserve_core_classification_and_ordering() {
        let field = NookPageInputFieldObservation::new(
            PageInputType::Email,
            false,
            false,
            vec!["email".to_owned()],
            "account email".to_owned(),
            true,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert_eq!(
            <&nook_companion_core::PageInputFieldObservation>::from(&field)
                .authentication_username_evidence(),
            AuthenticationUsernameEvidence::Strong
        );
        let tesla = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            vec!["email".to_owned(), "webauthn".to_owned()],
            "identity".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert_eq!(
            <&nook_companion_core::PageInputFieldObservation>::from(&tesla)
                .authentication_username_evidence(),
            AuthenticationUsernameEvidence::WebAuthnEmail
        );
        let airbnb = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            vec!["tel-national".to_owned()],
            "tel-national Phone number or email".to_owned(),
            true,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert_eq!(
            <&nook_companion_core::PageInputFieldObservation>::from(&airbnb)
                .authentication_username_evidence(),
            AuthenticationUsernameEvidence::MixedPhoneOrEmail
        );
        assert_eq!(
            AuthenticationUsernameEvidence::strongest_authentication_username_evidence(&[
                AuthenticationUsernameEvidence::Absent,
                AuthenticationUsernameEvidence::StandardsBasedEmail,
                AuthenticationUsernameEvidence::MixedPhoneOrEmail,
                AuthenticationUsernameEvidence::WebAuthnEmail,
                AuthenticationUsernameEvidence::Explicit,
                AuthenticationUsernameEvidence::Strong,
            ]),
            AuthenticationUsernameEvidence::Explicit
        );
        assert_eq!(
            AuthenticationUsernameEvidence::strongest_authentication_username_evidence(
                &(Vec::new())
            ),
            AuthenticationUsernameEvidence::Absent
        );
    }
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn saved_login_capability_export_preserves_classifier_contract() {
        let valid = nook_companion_core::AuthenticationWorkflowSnapshot {
            kind: AuthenticationWorkflowKind::Login,
            stage: AuthenticationWorkflowStage::Credentials,
            action: AuthenticationWorkflowAction::ContinueWithNook,
            current_step: 1.into(),
            total_steps: 3.into(),
            approval_requirement: AuthenticationApprovalRequirement::ExplicitUserApproval,
            saved_login_capability: AuthenticationSavedLoginCapability::FillSavedLogin,
            observation_index: 0.into(),
        };
        assert_eq!(
            (valid).saved_login_capability(),
            AuthenticationSavedLoginCapability::FillSavedLogin
        );
        assert!((valid).requires_login_match_availability());
        assert!(
            (nook_companion_core::AuthenticationWorkflowSnapshot {
                action: AuthenticationWorkflowAction::UsePasskey,
                ..valid
            })
            .requires_login_match_availability()
        );
        assert_eq!(
            (valid).pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::ProposeAction
        );
        assert_eq!(
            (nook_companion_core::AuthenticationWorkflowSnapshot {
                stage: AuthenticationWorkflowStage::Recovery,
                ..valid
            })
            .saved_login_capability(),
            AuthenticationSavedLoginCapability::Unavailable
        );
        assert_eq!(
            (nook_companion_core::AuthenticationWorkflowSnapshot {
                stage: AuthenticationWorkflowStage::Recovery,
                ..valid
            })
            .pilot_presentation_capability(),
            AuthenticationPilotPresentationCapability::Hidden
        );
    }
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn pairing_storage_exports_preserve_released_keys() -> Result<(), JsError> {
        assert_eq!(
            extension_pairing_grant_storage_key("store_abcdefghijk")?,
            "nook:extension-pairing-grant:store_abcdefghijk"
        );
        assert_eq!(
            extension_pairing_setup_storage_key(),
            "nook:extension-setup"
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use crate::WasmValueError;
    use nook_companion_core::ExtensionSessionStatusAvailability;
    use nook_companion_core::{
        AuthenticationApprovalRequirement, AuthenticationSavedLoginCapability,
        AuthenticationWorkflowAction, AuthenticationWorkflowKind,
        AuthenticationWorkflowSelectedFacts, AuthenticationWorkflowSnapshot,
        AuthenticationWorkflowStage, ExtensionSessionDeviceProtectionStatusWire,
        WebsiteLoginMatchAvailabilityKind,
    };
    use tsify::Ts;

    use nook_companion_core::{
        AuthenticationBackupCodesEvidence, AuthenticationBackupCodesObservation,
        BackupCodeCandidatePresence,
    };
    use serde::{Deserialize, Serialize};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionDeviceFixture {
        device_id: &'static str,
        device_public_key: &'static str,
        device_signing_public_key: &'static str,
    }

    #[derive(Serialize)]
    #[serde(untagged)]
    enum SessionFixtureDevice {
        Omitted,
        Identity(SessionDeviceFixture),
    }
    impl SessionFixtureDevice {
        fn omitted(&self) -> bool {
            matches!(self, Self::Omitted)
        }
    }
    #[derive(Serialize)]
    struct SessionStatusFixture {
        ok: bool,
        status: ExtensionSessionDeviceProtectionStatusWire,
        #[serde(skip_serializing_if = "SessionFixtureDevice::omitted")]
        device: SessionFixtureDevice,
    }

    #[derive(Serialize)]
    struct WorkflowFixture {
        ok: bool,
        snapshot: AuthenticationWorkflowSnapshot,
    }

    #[derive(Serialize)]
    struct LoginMatchesFixture {
        kind: WebsiteLoginMatchAvailabilityKind,
        count: u32,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct RuntimeResponseFixture {
        workflow: WorkflowFixture,
        login_matches: LoginMatchesFixture,
        selected_facts: nook_companion_core::AuthenticationWorkflowSelectedFacts,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RuntimeResponseResult {
        login_matches: LoginMatchesResult,
    }

    #[derive(Deserialize)]
    struct LoginMatchesResult {
        kind: WebsiteLoginMatchAvailabilityKind,
        count: u32,
    }

    #[wasm_bindgen_test]
    fn session_status_bridge_classifies_supported_device_states()
    -> Result<(), wasm_bindgen::JsError> {
        for (status, expected) in [
            (
                ExtensionSessionDeviceProtectionStatusWire::Loading,
                ExtensionSessionStatusAvailability::Unavailable,
            ),
            (
                ExtensionSessionDeviceProtectionStatusWire::Missing,
                ExtensionSessionStatusAvailability::Locked,
            ),
            (
                ExtensionSessionDeviceProtectionStatusWire::Passkey,
                ExtensionSessionStatusAvailability::Locked,
            ),
            (
                ExtensionSessionDeviceProtectionStatusWire::DevicePassphrase,
                ExtensionSessionStatusAvailability::Locked,
            ),
            (
                ExtensionSessionDeviceProtectionStatusWire::Error,
                ExtensionSessionStatusAvailability::Unavailable,
            ),
        ] {
            let fixture = SessionStatusFixture {
                ok: true,
                status,
                device: SessionFixtureDevice::Omitted,
            };
            let js_input =
                serde_wasm_bindgen::to_value(&fixture).map_err(WasmValueError::serialize)?;
            let wire = Ts::new_unchecked(js_input);
            assert_eq!(
                super::decode_extension_session_status_response(&wire)?,
                expected
            );
        }
        let unlocked = SessionStatusFixture {
            ok: true,
            status: ExtensionSessionDeviceProtectionStatusWire::Unlocked,
            device: SessionFixtureDevice::Identity(SessionDeviceFixture {
                device_id: "device",
                device_public_key: "public",
                device_signing_public_key: "signing",
            }),
        };
        let js_input =
            serde_wasm_bindgen::to_value(&unlocked).map_err(WasmValueError::serialize)?;
        let wire = Ts::new_unchecked(js_input);
        assert_eq!(
            super::decode_extension_session_status_response(&wire)?,
            ExtensionSessionStatusAvailability::Unlocked
        );
        Ok(())
    }
    #[wasm_bindgen_test]
    fn runtime_response_bridge_accepts_the_complete_js_envelope()
    -> Result<(), wasm_bindgen::JsError> {
        let fixture = RuntimeResponseFixture {
            workflow: WorkflowFixture {
                ok: true,
                snapshot: AuthenticationWorkflowSnapshot {
                    kind: AuthenticationWorkflowKind::Login,
                    stage: AuthenticationWorkflowStage::Credentials,
                    action: AuthenticationWorkflowAction::UsePasskey,
                    current_step: 1.into(),
                    total_steps: 3.into(),
                    approval_requirement: AuthenticationApprovalRequirement::ExplicitUserApproval,
                    saved_login_capability: AuthenticationSavedLoginCapability::FillSavedLogin,
                    observation_index: 0.into(),
                },
            },
            login_matches: LoginMatchesFixture {
                kind: WebsiteLoginMatchAvailabilityKind::Ready,
                count: 2,
            },
            selected_facts: AuthenticationWorkflowSelectedFacts::Selected {
                facts: Box::default(),
            },
        };
        let js_input = serde_wasm_bindgen::to_value(&fixture).map_err(WasmValueError::serialize)?;
        let wire = Ts::new_unchecked(js_input);
        let decoded = super::decode_authentication_workflow_runtime_response(&wire)?;
        let js_output = decoded.js_value();
        let result: RuntimeResponseResult =
            serde_wasm_bindgen::from_value(js_output).map_err(WasmValueError::deserialize)?;
        assert_eq!(
            result.login_matches.kind,
            WebsiteLoginMatchAvailabilityKind::Ready
        );
        assert_eq!(result.login_matches.count, 2);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn backup_code_classifier_round_trips_both_typed_wasm_variants() -> Result<(), WasmValueError> {
        for (text, expected) in [
            (
                "Use a backup code instead",
                AuthenticationBackupCodesObservation::Absent,
            ),
            (
                "Save your recovery codes in a secure place",
                AuthenticationBackupCodesObservation::Present,
            ),
            (
                "Save your backup codes in a secure place",
                AuthenticationBackupCodesObservation::Present,
            ),
        ] {
            let classified =
                AuthenticationBackupCodesObservation::from(AuthenticationBackupCodesEvidence {
                    text,
                    candidate_presence: BackupCodeCandidatePresence::Absent,
                });
            let js_value =
                serde_wasm_bindgen::to_value(&classified).map_err(WasmValueError::serialize)?;
            let decoded: AuthenticationBackupCodesObservation =
                serde_wasm_bindgen::from_value(js_value).map_err(WasmValueError::deserialize)?;
            assert_eq!(classified, expected);
            assert_eq!(decoded, expected);
        }
        Ok(())
    }
}

mod browser_material_admission;
pub use browser_material_admission::*;

mod bridge_coverage;

#[cfg(all(test, target_arch = "wasm32"))]
mod ingress_tests {
    use super::*;
    use nook_companion_core::{
        AuthenticationOutcomeClassification, AuthenticationOutcomeObservation,
        AuthenticationOutcomeVerdict, AuthenticationUsernameEvidence, PageInputType,
        PageSecondFactorRoute,
    };
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use tsify::{Ts, Tsify};
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;
    #[wasm_bindgen_test]
    fn username_exports_preserve_field_evidence_and_reject_invalid_vector_members()
    -> Result<(), JsError> {
        let field = NookPageInputFieldObservation::new(
            PageInputType::Email,
            false,
            false,
            vec!["email".into()],
            "account email".into(),
            true,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert_eq!(
            authentication_username_evidence(&field)?
                .to_rust()
                .map_err(WasmValueError::decode)?,
            AuthenticationUsernameEvidence::Strong
        );
        let strong = AuthenticationUsernameEvidence::Strong;
        let explicit = AuthenticationUsernameEvidence::Explicit;
        assert_eq!(
            strongest_authentication_username_evidence(vec![
                strong.into_ts().map_err(WasmValueError::encode)?,
                explicit.into_ts().map_err(WasmValueError::encode)?
            ])?
            .to_rust()
            .map_err(WasmValueError::decode)?,
            explicit
        );
        assert!(
            strongest_authentication_username_evidence(vec![
                strong.into_ts().map_err(WasmValueError::encode)?,
                Ts::new_unchecked(JsValue::NULL)
            ])
            .is_err()
        );
        Ok(())
    }
    #[wasm_bindgen_test]
    fn outcome_exports_preserve_success_and_reject_contradictory_external_decisions()
    -> Result<(), JsError> {
        let observation = AuthenticationOutcomeObservation {
            success_marker_present: true,
            ..Default::default()
        };
        let classification = AuthenticationOutcomeClassification {
            observation,
            timeout_ms: 1000u32.into(),
        };
        let decision = classify_companion_authentication_outcome(
            &classification.into_ts().map_err(WasmValueError::encode)?,
        )?
        .to_rust()
        .map_err(WasmValueError::decode)?;
        assert_eq!(decision.verdict, AuthenticationOutcomeVerdict::Sufficient);
        assert!(decision.allows_credential_commit);
        assert_eq!(
            classify_companion_authentication_outcome_with_default_timeout(
                &observation.into_ts().map_err(WasmValueError::encode)?
            )?
            .to_rust()
            .map_err(WasmValueError::decode)?,
            decision
        );
        assert_eq!(
            validate_companion_authentication_outcome_decision(
                &decision.into_ts().map_err(WasmValueError::encode)?
            )?
            .to_rust()
            .map_err(WasmValueError::decode)?,
            decision
        );
        assert!(
            classify_companion_authentication_outcome(&Ts::new_unchecked(JsValue::NULL)).is_err()
        );
        assert!(
            classify_companion_authentication_outcome_with_default_timeout(&Ts::new_unchecked(
                JsValue::TRUE
            ))
            .is_err()
        );
        let contradictory = serde_json::json!({"verdict": AuthenticationOutcomeVerdict::Sufficient,"allowsCredentialCommit":false});
        let raw = contradictory
            .serialize(&Serializer::json_compatible())
            .map_err(WasmValueError::serialize)?;
        assert!(
            validate_companion_authentication_outcome_decision(&Ts::new_unchecked(raw)).is_err()
        );
        assert!(decision.allows_credential_commit);
        Ok(())
    }
}
