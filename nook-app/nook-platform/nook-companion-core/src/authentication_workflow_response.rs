#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed runtime response boundary for authentication workflow snapshots.

use crate::authentication_workflow::{
    AuthenticationApprovalRequirement, AuthenticationSavedLoginCapability,
    AuthenticationWorkflowAction, AuthenticationWorkflowKind, AuthenticationWorkflowSnapshot,
    AuthenticationWorkflowStage,
};
use crate::{
    AuthenticationObservationBindingToken, AuthenticationPageObservationFacts,
    AuthenticationPageObservationFactsBatch, AuthenticationSavedLoginAccountCount,
    AuthenticationWorkflowCurrentStep, AuthenticationWorkflowObservationIndex,
    AuthenticationWorkflowTotalSteps,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticationWorkflowSnapshotWire {
    kind: AuthenticationWorkflowKind,
    stage: AuthenticationWorkflowStage,
    action: AuthenticationWorkflowAction,
    #[tsify(type = "number")]
    current_step: AuthenticationWorkflowCurrentStep,
    #[tsify(type = "number")]
    total_steps: AuthenticationWorkflowTotalSteps,
    approval_requirement: AuthenticationApprovalRequirement,
    saved_login_capability: AuthenticationSavedLoginCapability,
    #[tsify(type = "number")]
    observation_index: AuthenticationWorkflowObservationIndex,
}

impl TryFrom<AuthenticationWorkflowSnapshotWire> for AuthenticationWorkflowSnapshot {
    type Error = AuthenticationWorkflowSnapshotResponseDecodeError;
    fn try_from(wire: AuthenticationWorkflowSnapshotWire) -> Result<Self, Self::Error> {
        let snapshot = AuthenticationWorkflowSnapshot {
            kind: wire.kind,
            stage: wire.stage,
            action: wire.action,
            current_step: wire.current_step,
            total_steps: wire.total_steps,
            approval_requirement: wire.approval_requirement,
            saved_login_capability: wire.saved_login_capability,
            observation_index: wire.observation_index,
        };
        snapshot.validate_classifier_contract()?;
        Ok(snapshot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticationWorkflowMatchedResponseWire {
    ok: bool,
    snapshot: AuthenticationWorkflowSnapshotWire,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationWorkflowNoMatchResponseWire {
    ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationWorkflowRejectedResponseWire {
    ok: bool,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum AuthenticationWorkflowSnapshotResponseWire {
    Matched(AuthenticationWorkflowMatchedResponseWire),
    Rejected(AuthenticationWorkflowRejectedResponseWire),
    NoMatch(AuthenticationWorkflowNoMatchResponseWire),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticationWorkflowSnapshotResponse {
    Matched {
        kind: AuthenticationWorkflowSnapshotResponseKind,
        snapshot: AuthenticationWorkflowSnapshot,
    },
    NoMatch {
        kind: AuthenticationWorkflowSnapshotResponseKind,
    },
    Rejected {
        kind: AuthenticationWorkflowSnapshotResponseKind,
        reason: String,
    },
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum AuthenticationWorkflowSnapshotResponseKind {
    Matched,
    NoMatch,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum WebsiteLoginMatchAvailabilityKind {
    Ready,
    Locked,
    Unavailable,
}

/// Omission is distinct from a supplied zero. An explicit null is malformed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(from = "AuthenticationSavedLoginAccountCount")]
#[tsify(type = "number")]
pub enum WebsiteLoginMatchCountWire {
    #[default]
    Omitted,
    Reported(AuthenticationSavedLoginAccountCount),
}

impl From<AuthenticationSavedLoginAccountCount> for WebsiteLoginMatchCountWire {
    fn from(count: AuthenticationSavedLoginAccountCount) -> Self {
        Self::Reported(count)
    }
}

/// Keep contradictory count reports visible to the admission policy so that
/// presentation requests can decline them without throwing a JavaScript error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WebsiteLoginMatchAvailabilityWire {
    Ready {
        #[serde(default)]
        #[tsify(optional)]
        count: WebsiteLoginMatchCountWire,
    },
    Locked {
        #[serde(default)]
        #[tsify(optional)]
        count: WebsiteLoginMatchCountWire,
    },
    Unavailable {
        #[serde(default)]
        #[tsify(optional)]
        count: WebsiteLoginMatchCountWire,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WebsiteLoginMatchAvailability {
    Ready {
        count: AuthenticationSavedLoginAccountCount,
    },
    Locked,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticationWorkflowRuntimeResponseWire {
    workflow: AuthenticationWorkflowSnapshotResponseWire,
    login_matches: WebsiteLoginMatchAvailabilityWire,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationWorkflowRuntimeResponse {
    pub workflow: AuthenticationWorkflowSnapshotResponse,
    pub login_matches: WebsiteLoginMatchAvailability,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AuthenticationWorkflowSelectedFactsWire {
    Selected {
        facts: Box<AuthenticationPageObservationFacts>,
    },
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AuthenticationWorkflowSelectedFacts {
    Selected {
        facts: Box<AuthenticationPageObservationFacts>,
    },
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticationWorkflowRoutingResponseWire {
    workflow: AuthenticationWorkflowSnapshotResponseWire,
    login_matches: WebsiteLoginMatchAvailabilityWire,
    selected_facts: AuthenticationWorkflowSelectedFactsWire,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationWorkflowRoutingResponse {
    pub workflow: AuthenticationWorkflowSnapshotResponse,
    pub login_matches: WidgetLoginMatches,
    pub selected_facts: AuthenticationWorkflowSelectedFacts,
}

/// Ready matches carry the Chrome message identifier selected by the offscreen runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WidgetLoginMatches {
    Ready {
        count: AuthenticationSavedLoginAccountCount,
        description: WidgetLoginDescription,
    },
    Locked,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify)]
pub enum WidgetLoginDescription {
    #[serde(rename = "widgetLoginNoMatchDescription")]
    NoMatch,
    #[serde(rename = "widgetLoginSingleDescription")]
    Single,
    #[serde(rename = "widgetLoginMultipleDescription")]
    Multiple,
}

impl From<WebsiteLoginMatchAvailability> for WidgetLoginMatches {
    fn from(availability: WebsiteLoginMatchAvailability) -> Self {
        match availability {
            WebsiteLoginMatchAvailability::Ready { count } => {
                let description = if count.is_zero() {
                    WidgetLoginDescription::NoMatch
                } else if count == 1.into() {
                    WidgetLoginDescription::Single
                } else {
                    WidgetLoginDescription::Multiple
                };
                Self::Ready { count, description }
            }
            WebsiteLoginMatchAvailability::Locked => Self::Locked,
            WebsiteLoginMatchAvailability::Unavailable => Self::Unavailable,
        }
    }
}

impl From<AuthenticationWorkflowSnapshotResponseKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the workflow snapshot response tag for JavaScript"
        )
    )]
    fn from(value: AuthenticationWorkflowSnapshotResponseKind) -> Self {
        value as u8
    }
}

impl TryFrom<u8> for AuthenticationWorkflowSnapshotResponseKind {
    type Error = AuthenticationWorkflowSnapshotResponseDecodeError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Matched),
            1 => Ok(Self::NoMatch),
            2 => Ok(Self::Rejected),
            _ => Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("authentication workflow snapshot response is malformed")]
pub enum AuthenticationWorkflowSnapshotResponseDecodeError {
    Malformed,
    Progress(#[from] crate::InvalidWorkflowProgress),
}

#[derive(Debug, thiserror::Error)]
#[error("authentication workflow runtime response is malformed")]
pub enum AuthenticationWorkflowRuntimeResponseDecodeError {
    Inconsistent,
    Workflow(#[from] AuthenticationWorkflowSnapshotResponseDecodeError),
    SelectedFacts(#[from] crate::AuthenticationObservationBindingError),
}

impl TryFrom<AuthenticationWorkflowSnapshotResponseWire>
    for AuthenticationWorkflowSnapshotResponse
{
    type Error = AuthenticationWorkflowSnapshotResponseDecodeError;

    fn try_from(wire: AuthenticationWorkflowSnapshotResponseWire) -> Result<Self, Self::Error> {
        match wire {
            AuthenticationWorkflowSnapshotResponseWire::Matched(
                AuthenticationWorkflowMatchedResponseWire { ok: true, snapshot },
            ) => {
                let snapshot = AuthenticationWorkflowSnapshot::try_from(snapshot)?;
                Ok(Self::Matched {
                    kind: AuthenticationWorkflowSnapshotResponseKind::Matched,
                    snapshot,
                })
            }
            AuthenticationWorkflowSnapshotResponseWire::NoMatch(
                AuthenticationWorkflowNoMatchResponseWire { ok: true },
            ) => Ok(Self::NoMatch {
                kind: AuthenticationWorkflowSnapshotResponseKind::NoMatch,
            }),
            AuthenticationWorkflowSnapshotResponseWire::Rejected(
                AuthenticationWorkflowRejectedResponseWire { ok: false, reason },
            ) if !reason.trim().is_empty() => Ok(Self::Rejected {
                kind: AuthenticationWorkflowSnapshotResponseKind::Rejected,
                reason,
            }),
            AuthenticationWorkflowSnapshotResponseWire::Matched(_)
            | AuthenticationWorkflowSnapshotResponseWire::NoMatch(_)
            | AuthenticationWorkflowSnapshotResponseWire::Rejected(_) => {
                Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
            }
        }
    }
}

impl TryFrom<AuthenticationWorkflowRuntimeResponseWire> for AuthenticationWorkflowRuntimeResponse {
    type Error = AuthenticationWorkflowRuntimeResponseDecodeError;

    fn try_from(wire: AuthenticationWorkflowRuntimeResponseWire) -> Result<Self, Self::Error> {
        let workflow = AuthenticationWorkflowSnapshotResponse::try_from(wire.workflow)?;
        let login_matches = WebsiteLoginMatchAvailability::try_from(wire.login_matches)?;
        let login_matches_match_workflow = match (login_matches, &workflow) {
            (
                WebsiteLoginMatchAvailability::Ready {
                    count: AuthenticationSavedLoginAccountCount::ZERO,
                }
                | WebsiteLoginMatchAvailability::Unavailable,
                _,
            ) => true,
            (
                WebsiteLoginMatchAvailability::Ready { .. } | WebsiteLoginMatchAvailability::Locked,
                AuthenticationWorkflowSnapshotResponse::Matched { snapshot, .. },
            ) => {
                snapshot.saved_login_capability()
                    == AuthenticationSavedLoginCapability::FillSavedLogin
            }
            (
                WebsiteLoginMatchAvailability::Ready { .. } | WebsiteLoginMatchAvailability::Locked,
                _,
            ) => false,
        };
        if !login_matches_match_workflow {
            return Err(AuthenticationWorkflowRuntimeResponseDecodeError::Inconsistent);
        }
        Ok(Self {
            workflow,
            login_matches,
        })
    }
}

impl TryFrom<AuthenticationWorkflowRoutingResponseWire> for AuthenticationWorkflowRoutingResponse {
    type Error = AuthenticationWorkflowRuntimeResponseDecodeError;

    fn try_from(wire: AuthenticationWorkflowRoutingResponseWire) -> Result<Self, Self::Error> {
        let AuthenticationWorkflowRoutingResponseWire {
            workflow,
            login_matches,
            selected_facts,
        } = wire;
        let runtime = AuthenticationWorkflowRuntimeResponse::try_from(
            AuthenticationWorkflowRuntimeResponseWire {
                workflow,
                login_matches,
            },
        )?;
        let selected_facts = match (&runtime.workflow, selected_facts) {
            (
                AuthenticationWorkflowSnapshotResponse::Matched { .. },
                AuthenticationWorkflowSelectedFactsWire::Selected { facts },
            ) => {
                AuthenticationObservationBindingToken::try_from(
                    &AuthenticationPageObservationFactsBatch {
                        observations: vec![facts.as_ref().clone()],
                    },
                )?;
                AuthenticationWorkflowSelectedFacts::Selected { facts }
            }
            (
                AuthenticationWorkflowSnapshotResponse::NoMatch { .. }
                | AuthenticationWorkflowSnapshotResponse::Rejected { .. },
                AuthenticationWorkflowSelectedFactsWire::NotApplicable,
            ) => AuthenticationWorkflowSelectedFacts::NotApplicable,
            (
                AuthenticationWorkflowSnapshotResponse::Matched { .. }
                | AuthenticationWorkflowSnapshotResponse::NoMatch { .. }
                | AuthenticationWorkflowSnapshotResponse::Rejected { .. },
                _,
            ) => return Err(AuthenticationWorkflowRuntimeResponseDecodeError::Inconsistent),
        };
        Ok(Self {
            workflow: runtime.workflow,
            login_matches: runtime.login_matches.into(),
            selected_facts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_descriptions_distinguish_no_match_one_and_multiple() -> anyhow::Result<()> {
        for (count, key) in [
            (0, "widgetLoginNoMatchDescription"),
            (1, "widgetLoginSingleDescription"),
            (2, "widgetLoginMultipleDescription"),
            (21, "widgetLoginMultipleDescription"),
        ] {
            let output = WidgetLoginMatches::from(WebsiteLoginMatchAvailability::Ready {
                count: count.into(),
            });
            assert_eq!(
                serde_json::to_value(output)?,
                serde_json::json!({"kind":"ready", "count":count, "description":key})
            );
        }
        Ok(())
    }

    #[test]
    fn routing_response_atomically_requires_bounded_selected_facts() -> anyhow::Result<()> {
        let selected_facts = AuthenticationPageObservationFacts::default();
        let response = serde_json::json!({
            "workflow": {
                "ok": true,
                "snapshot": {
                    "kind": 0,
                    "stage": 0,
                    "action": 0,
                    "currentStep": 1,
                    "totalSteps": 3,
                    "approvalRequirement": "explicit-user-approval",
                    "savedLoginCapability": "fill-saved-login",
                    "observationIndex": 0
                }
            },
            "loginMatches": { "kind": "ready", "count": 1 },
            "selectedFacts": { "state": "selected", "facts": selected_facts }
        });
        let wire =
            serde_json::from_value::<AuthenticationWorkflowRoutingResponseWire>(response.clone())?;
        let decoded = AuthenticationWorkflowRoutingResponse::try_from(wire)?;
        assert_eq!(
            decoded.selected_facts,
            AuthenticationWorkflowSelectedFacts::Selected {
                facts: Box::new(selected_facts)
            }
        );

        let mut missing_facts = response;
        missing_facts
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("routing fixture must be an object"))?
            .remove("selectedFacts");
        assert!(
            serde_json::from_value::<AuthenticationWorkflowRoutingResponseWire>(missing_facts)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn enforces_closed_approval_requirements() -> anyhow::Result<()> {
        for mismatched in [
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"takeover-required","savedLoginCapability":"unavailable","observationIndex":0}}"#,
            r#"{"ok":true,"snapshot":{"kind":0,"stage":5,"action":6,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"unavailable","observationIndex":0}}"#,
        ] {
            let wire =
                serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(mismatched)?;
            assert_eq!(
                AuthenticationWorkflowSnapshotResponse::try_from(wire),
                Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
            );
        }

        let takeover = serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":5,"action":6,"currentStep":1,"totalSteps":3,"approvalRequirement":"takeover-required","savedLoginCapability":"unavailable","observationIndex":0}}"#,
        )?;
        assert!(matches!(
            AuthenticationWorkflowSnapshotResponse::try_from(takeover)?,
            AuthenticationWorkflowSnapshotResponse::Matched {
                snapshot: AuthenticationWorkflowSnapshot {
                    approval_requirement: AuthenticationApprovalRequirement::TakeoverRequired,
                    ..
                },
                ..
            }
        ));

        for legacy_or_unknown in [
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"requiresHumanApproval":true,"savedLoginCapability":"fill-saved-login","observationIndex":0}}"#,
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"automatic","savedLoginCapability":"fill-saved-login","observationIndex":0}}"#,
        ] {
            assert!(
                serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
                    legacy_or_unknown
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn saved_login_workflows_retain_locked_and_zero_match_availability() -> anyhow::Result<()> {
        let snapshot = r#"{
            "kind":0,
            "stage":0,
            "action":0,
            "currentStep":1,
            "totalSteps":3,
            "approvalRequirement":"explicit-user-approval",
            "savedLoginCapability":"fill-saved-login",
            "observationIndex":0
        }"#;

        for availability in [r#"{"kind":"locked"}"#, r#"{"kind":"ready","count":0}"#] {
            let json = format!(
                r#"{{"workflow":{{"ok":true,"snapshot":{snapshot}}},"loginMatches":{availability}}}"#
            );
            let wire = serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(&json)?;
            let response = AuthenticationWorkflowRuntimeResponse::try_from(wire)?;
            let AuthenticationWorkflowSnapshotResponse::Matched { snapshot, .. } =
                response.workflow
            else {
                return Err(anyhow::anyhow!("saved-login workflow must be matched"));
            };
            assert!(snapshot.requires_login_match_availability());
        }
        Ok(())
    }

    #[test]
    fn inconsistent_progress_retains_the_workflow_error() -> serde_json::Result<()> {
        let invalid_progress = serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":2,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":0}}"#,
        )?;
        assert!(matches!(
            AuthenticationWorkflowSnapshotResponse::try_from(invalid_progress),
            Err(AuthenticationWorkflowSnapshotResponseDecodeError::Progress(
                crate::InvalidWorkflowProgress
            ))
        ));
        Ok(())
    }

    #[test]
    fn enforces_the_rust_snapshot_contract() -> anyhow::Result<()> {
        let valid = serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":0}}"#,
        )?;
        assert!(matches!(
            AuthenticationWorkflowSnapshotResponse::try_from(valid)?,
            AuthenticationWorkflowSnapshotResponse::Matched { .. }
        ));

        let continue_without_saved_login = serde_json::from_str::<
            AuthenticationWorkflowSnapshotResponseWire,
        >(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"unavailable","observationIndex":0}}"#,
        )?;
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(continue_without_saved_login),
            Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
        );

        assert!(
            serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
                r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":-1,"totalSteps":300,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":-1}}"#,
            )
            .is_err()
        );

        let no_match = AuthenticationWorkflowSnapshotResponseWire::NoMatch(
            AuthenticationWorkflowNoMatchResponseWire { ok: true },
        );
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(no_match)?,
            AuthenticationWorkflowSnapshotResponse::NoMatch {
                kind: AuthenticationWorkflowSnapshotResponseKind::NoMatch,
            }
        );

        let rejected = AuthenticationWorkflowSnapshotResponseWire::Rejected(
            AuthenticationWorkflowRejectedResponseWire {
                ok: false,
                reason: "vault-locked".to_owned(),
            },
        );
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(rejected)?,
            AuthenticationWorkflowSnapshotResponse::Rejected {
                kind: AuthenticationWorkflowSnapshotResponseKind::Rejected,
                reason: "vault-locked".to_owned(),
            }
        );

        let contradictory_matched = serde_json::from_str::<
            AuthenticationWorkflowSnapshotResponseWire,
        >(
            r#"{"ok":false,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":0}}"#,
        )?;
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(contradictory_matched),
            Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
        );

        let impossible_snapshot = serde_json::from_str::<AuthenticationWorkflowSnapshotResponseWire>(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":6,"currentStep":1,"totalSteps":3,"approvalRequirement":"takeover-required","savedLoginCapability":"unavailable","observationIndex":0}}"#,
        )?;
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(impossible_snapshot),
            Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
        );

        let out_of_bounds_observation = serde_json::from_str::<
            AuthenticationWorkflowSnapshotResponseWire,
        >(
            r#"{"ok":true,"snapshot":{"kind":0,"stage":0,"action":0,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":20}}"#,
        )?;
        assert_eq!(
            AuthenticationWorkflowSnapshotResponse::try_from(out_of_bounds_observation),
            Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
        );

        for malformed in [
            AuthenticationWorkflowSnapshotResponseWire::NoMatch(
                AuthenticationWorkflowNoMatchResponseWire { ok: false },
            ),
            AuthenticationWorkflowSnapshotResponseWire::Rejected(
                AuthenticationWorkflowRejectedResponseWire {
                    ok: true,
                    reason: "vault-locked".to_owned(),
                },
            ),
            AuthenticationWorkflowSnapshotResponseWire::Rejected(
                AuthenticationWorkflowRejectedResponseWire {
                    ok: false,
                    reason: " ".to_owned(),
                },
            ),
        ] {
            assert_eq!(
                AuthenticationWorkflowSnapshotResponse::try_from(malformed),
                Err(AuthenticationWorkflowSnapshotResponseDecodeError::Malformed)
            );
        }
        Ok(())
    }

    #[test]
    fn snapshot_kinds_keep_the_numeric_bridge_contract() -> anyhow::Result<()> {
        use AuthenticationWorkflowSnapshotResponseKind as Kind;
        for (kind, wire) in [
            (Kind::Matched, 0_u8),
            (Kind::NoMatch, 1),
            (Kind::Rejected, 2),
        ] {
            let encoded = serde_json::to_string(&kind)?;
            assert_eq!(serde_json::from_str::<u8>(&encoded)?, wire);
            assert_eq!(serde_json::from_str::<Kind>(&encoded)?, kind);
        }
        assert!(serde_json::from_str::<Kind>("3").is_err());
        Ok(())
    }

    #[test]
    fn inconsistent_count_reports_decline_presentation() -> anyhow::Result<()> {
        for invalid in [
            r#"{"action":4,"loginMatches":{"kind":"ready"}}"#,
            r#"{"action":4,"loginMatches":{"kind":"locked","count":0}}"#,
            r#"{"action":4,"loginMatches":{"kind":"unavailable","count":1}}"#,
        ] {
            let request = serde_json::from_str::<SavedLoginActionPresentationRequest>(invalid)?;
            assert!(!request.is_available());
        }
        Ok(())
    }

    #[test]
    fn runtime_preserves_snapshot_rejection_without_exposing_its_reason() -> anyhow::Result<()> {
        use std::error::Error;
        let invalid = r#"{"workflow":{"ok":true,"reason":"private-marker"},"loginMatches":{"kind":"unavailable"}}"#;
        let wire = serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(invalid)?;
        let Err(error) = AuthenticationWorkflowRuntimeResponse::try_from(wire) else {
            anyhow::bail!("inconsistent workflow accepted");
        };
        assert!(error.source().is_some_and(
            <dyn Error + 'static>::is::<AuthenticationWorkflowSnapshotResponseDecodeError>
        ));
        assert!(!format!("{error} {error:?}").contains("private-marker"));
        Ok(())
    }

    #[test]
    fn enforces_the_closed_runtime_login_match_envelope() -> anyhow::Result<()> {
        for availability in [r#"{"kind":"ready","count":0}"#, r#"{"kind":"unavailable"}"#] {
            let json = format!(r#"{{"workflow":{{"ok":true}},"loginMatches":{availability}}}"#);
            let wire = serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(&json)?;
            assert!(AuthenticationWorkflowRuntimeResponse::try_from(wire).is_ok());
        }

        for malformed in [
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"ready"}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"locked","count":0}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"unavailable","count":0}}"#,
        ] {
            let wire =
                serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(malformed)?;
            assert!(matches!(
                AuthenticationWorkflowRuntimeResponse::try_from(wire),
                Err(AuthenticationWorkflowRuntimeResponseDecodeError::Inconsistent)
            ));
        }

        for malformed in [
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"ready","count":-1}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"other"}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"locked","count":null}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"ready","count":1,"extra":1}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"ready","count":1,"count":2}}"#,
        ] {
            assert!(
                serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(malformed)
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn unavailable_login_match_constructor_preserves_the_generated_contract() -> anyhow::Result<()>
    {
        let availability = WebsiteLoginMatchAvailability::unavailable();

        assert_eq!(availability, WebsiteLoginMatchAvailability::Unavailable);
        assert_eq!(
            serde_json::to_string(&availability)?,
            r#"{"kind":"unavailable"}"#
        );
        Ok(())
    }

    #[test]
    fn rejects_authorizing_login_matches_without_a_saved_login_capability() -> anyhow::Result<()> {
        for contradictory in [
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"ready","count":1}}"#,
            r#"{"workflow":{"ok":true,"snapshot":{"kind":0,"stage":0,"action":4,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"unavailable","observationIndex":0}},"loginMatches":{"kind":"ready","count":1}}"#,
            r#"{"workflow":{"ok":true},"loginMatches":{"kind":"locked"}}"#,
            r#"{"workflow":{"ok":true,"snapshot":{"kind":0,"stage":0,"action":4,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"unavailable","observationIndex":0}},"loginMatches":{"kind":"locked"}}"#,
        ] {
            let wire =
                serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(contradictory)?;
            assert!(matches!(
                AuthenticationWorkflowRuntimeResponse::try_from(wire),
                Err(AuthenticationWorkflowRuntimeResponseDecodeError::Inconsistent)
            ));
        }

        for availability in [r#"{"kind":"ready","count":1}"#, r#"{"kind":"locked"}"#] {
            let json = format!(
                r#"{{"workflow":{{"ok":true,"snapshot":{{"kind":0,"stage":0,"action":4,"currentStep":1,"totalSteps":3,"approvalRequirement":"explicit-user-approval","savedLoginCapability":"fill-saved-login","observationIndex":0}}}},"loginMatches":{availability}}}"#
            );
            let consistent =
                serde_json::from_str::<AuthenticationWorkflowRuntimeResponseWire>(&json)?;
            assert!(AuthenticationWorkflowRuntimeResponse::try_from(consistent).is_ok());
        }
        Ok(())
    }
}

impl TryFrom<WebsiteLoginMatchAvailabilityWire> for WebsiteLoginMatchAvailability {
    type Error = AuthenticationWorkflowRuntimeResponseDecodeError;
    fn try_from(wire: WebsiteLoginMatchAvailabilityWire) -> Result<Self, Self::Error> {
        use WebsiteLoginMatchAvailabilityWire as Wire;
        use WebsiteLoginMatchCountWire::{Omitted, Reported};
        match wire {
            Wire::Ready {
                count: Reported(count),
            } => Ok(Self::Ready { count }),
            Wire::Locked { count: Omitted } => Ok(Self::Locked),
            Wire::Unavailable { count: Omitted } => Ok(Self::Unavailable),
            Wire::Ready { count: Omitted }
            | Wire::Locked { count: Reported(_) }
            | Wire::Unavailable { count: Reported(_) } => {
                Err(AuthenticationWorkflowRuntimeResponseDecodeError::Inconsistent)
            }
        }
    }
}
impl WebsiteLoginMatchAvailability {
    #[must_use]
    pub const fn unavailable() -> Self {
        Self::Unavailable
    }

    #[must_use]
    pub fn supports_alternative_saved_login(self, action: AuthenticationWorkflowAction) -> bool {
        matches!(
            action,
            AuthenticationWorkflowAction::UsePasskey | AuthenticationWorkflowAction::CreatePasskey
        ) && match self {
            Self::Ready { count } => count.is_nonzero(),
            Self::Locked => true,
            Self::Unavailable => false,
        }
    }
}
#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SavedLoginActionPresentationRequest {
    pub action: AuthenticationWorkflowAction,
    pub login_matches: WebsiteLoginMatchAvailabilityWire,
}
impl SavedLoginActionPresentationRequest {
    #[must_use]
    pub fn is_available(self) -> bool {
        WebsiteLoginMatchAvailability::try_from(self.login_matches)
            .is_ok_and(|availability| availability.supports_alternative_saved_login(self.action))
    }
}
