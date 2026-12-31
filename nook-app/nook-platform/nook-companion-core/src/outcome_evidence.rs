#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed, non-secret authentication outcome evidence for Nook Pilot.
//!
//! Content scripts report bounded DOM/navigation signals with no secrets.
//! This module owns whether those signals are sufficient to treat a workflow
//! as complete before durably creating or replacing credentials.

use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::{AuthenticationOutcomeElapsedMilliseconds, AuthenticationOutcomeTimeoutMilliseconds};

/// Default wall-clock budget while waiting for success evidence after submit.
pub const DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS: AuthenticationOutcomeTimeoutMilliseconds =
    AuthenticationOutcomeTimeoutMilliseconds::DEFAULT_TIMEOUT;

/// Bounded, non-secret observation collected after an authentication act.
///
/// Independent boolean sensors are intentional: content scripts report each
/// signal separately and Rust owns the composition policy.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationOutcomeObservation {
    /// Document URL left a login/signup/password-change-like path.
    pub navigated_away_from_auth_path: bool,
    /// Username/password/OTP fields are still visible in the active document.
    pub auth_fields_present: bool,
    /// Explicit success marker present (`data-nook-auth-outcome="success"` or equivalent).
    pub success_marker_present: bool,
    /// Explicit error/alert marker present.
    pub error_marker_present: bool,
    /// Same-document SPA mutation observed after the act (not a full navigation).
    pub same_document_mutation: bool,
    /// Observation was collected from an iframe document.
    pub in_iframe: bool,
    /// Milliseconds since the authentication act (submit/fill).
    pub elapsed_ms: AuthenticationOutcomeElapsedMilliseconds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationOutcomeClassification {
    pub observation: AuthenticationOutcomeObservation,
    pub timeout_ms: AuthenticationOutcomeTimeoutMilliseconds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Tsify, Deserialize)]
#[serde(try_from = "DecisionWire")]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationOutcomeDecision {
    pub verdict: AuthenticationOutcomeVerdict,
    pub allows_credential_commit: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DecisionWire {
    verdict: AuthenticationOutcomeVerdict,
    allows_credential_commit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthenticationOutcomeError {
    #[error("authentication outcome decision contradicts its verdict")]
    ContradictoryDecision,
    #[error("invalid authentication outcome verdict")]
    InvalidVerdict,
}

impl TryFrom<DecisionWire> for AuthenticationOutcomeDecision {
    type Error = AuthenticationOutcomeError;
    fn try_from(wire: DecisionWire) -> Result<Self, Self::Error> {
        if wire.allows_credential_commit != wire.verdict.allows_credential_commit() {
            return Err(AuthenticationOutcomeError::ContradictoryDecision);
        }
        Ok(Self {
            verdict: wire.verdict,
            allows_credential_commit: wire.allows_credential_commit,
        })
    }
}

impl AuthenticationOutcomeDecision {
    #[must_use]
    pub const fn classify(
        observation: AuthenticationOutcomeObservation,
        timeout_ms: AuthenticationOutcomeTimeoutMilliseconds,
    ) -> Self {
        let verdict = (observation).classify_authentication_outcome(timeout_ms);
        Self {
            verdict,
            allows_credential_commit: verdict.allows_credential_commit(),
        }
    }
}

/// Classification of collected outcome evidence.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum AuthenticationOutcomeVerdict {
    Sufficient,
    Insufficient,
    Conflicting,
    Timeout,
}

impl From<AuthenticationOutcomeVerdict> for &'static str {
    fn from(verdict: AuthenticationOutcomeVerdict) -> Self {
        match verdict {
            AuthenticationOutcomeVerdict::Sufficient => "sufficient",
            AuthenticationOutcomeVerdict::Insufficient => "insufficient",
            AuthenticationOutcomeVerdict::Conflicting => "conflicting",
            AuthenticationOutcomeVerdict::Timeout => "timeout",
        }
    }
}

impl AuthenticationOutcomeVerdict {
    /// Durable credential create/replace is allowed only for Sufficient.
    #[must_use]
    pub const fn allows_credential_commit(self) -> bool {
        matches!(self, Self::Sufficient)
    }
}

impl From<AuthenticationOutcomeVerdict> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the numeric authentication verdict consumed by the browser"
        )
    )]
    fn from(value: AuthenticationOutcomeVerdict) -> Self {
        value as u32
    }
}

impl TryFrom<u32> for AuthenticationOutcomeVerdict {
    type Error = AuthenticationOutcomeError;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Sufficient),
            1 => Ok(Self::Insufficient),
            2 => Ok(Self::Conflicting),
            3 => Ok(Self::Timeout),
            _ => Err(AuthenticationOutcomeError::InvalidVerdict),
        }
    }
}

/// Classify bounded outcome evidence.
///
/// Navigation alone is never Sufficient. Error and success together are
/// Conflicting. Without an explicit success marker the verdict stays
/// Insufficient until the timeout budget elapses.
impl AuthenticationOutcomeObservation {
    #[must_use]
    pub const fn classify_authentication_outcome(
        self,
        timeout_ms: AuthenticationOutcomeTimeoutMilliseconds,
    ) -> AuthenticationOutcomeVerdict {
        let observation = self;
        if observation.success_marker_present && observation.error_marker_present {
            return AuthenticationOutcomeVerdict::Conflicting;
        }

        if observation.error_marker_present {
            return AuthenticationOutcomeVerdict::Insufficient;
        }

        if observation.success_marker_present {
            return AuthenticationOutcomeVerdict::Sufficient;
        }

        // Explicit policy: leaving the auth path, clearing fields, SPA mutation,
        // or iframe context without a success marker is never enough to commit.
        let _ = (
            observation.navigated_away_from_auth_path,
            observation.auth_fields_present,
            observation.same_document_mutation,
            observation.in_iframe,
        );

        if observation.elapsed_ms.has_reached(timeout_ms) {
            return AuthenticationOutcomeVerdict::Timeout;
        }

        AuthenticationOutcomeVerdict::Insufficient
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> AuthenticationOutcomeObservation {
        AuthenticationOutcomeObservation::default()
    }

    #[test]
    fn wasm_decision_roundtrips_generated_numeric_verdict() -> anyhow::Result<()> {
        let decision = AuthenticationOutcomeDecision {
            verdict: AuthenticationOutcomeVerdict::Conflicting,
            allows_credential_commit: false,
        };
        let serialized = serde_json::to_string(&decision)?;
        let roundtrip: AuthenticationOutcomeDecision = serde_json::from_str(&serialized)?;
        assert_eq!(roundtrip, decision);
        for (expected, value) in [
            AuthenticationOutcomeVerdict::Sufficient,
            AuthenticationOutcomeVerdict::Insufficient,
            AuthenticationOutcomeVerdict::Conflicting,
            AuthenticationOutcomeVerdict::Timeout,
        ]
        .into_iter()
        .enumerate()
        {
            let serialized = serde_json::to_string(&value)?;
            assert_eq!(serialized, expected.to_string());
            assert_eq!(
                serde_json::from_str::<AuthenticationOutcomeVerdict>(&serialized)?,
                value
            );
        }
        Ok(())
    }

    #[test]
    fn decision_wire_rejects_a_commit_permission_that_contradicts_the_verdict() -> anyhow::Result<()>
    {
        let result = serde_json::from_str::<AuthenticationOutcomeDecision>(
            r#"{"verdict":1,"allowsCredentialCommit":true}"#,
        );
        let Err(error) = result else {
            anyhow::bail!("insufficient evidence must never permit a credential commit")
        };

        assert!(
            error
                .to_string()
                .contains("authentication outcome decision contradicts its verdict")
        );
        Ok(())
    }

    #[test]
    fn navigation_alone_is_never_sufficient() {
        let observation = AuthenticationOutcomeObservation {
            navigated_away_from_auth_path: true,
            auth_fields_present: false,
            elapsed_ms: 500.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Insufficient
        );
    }

    #[test]
    fn success_marker_is_sufficient() {
        let observation = AuthenticationOutcomeObservation {
            success_marker_present: true,
            auth_fields_present: false,
            navigated_away_from_auth_path: true,
            elapsed_ms: 300.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Sufficient
        );
        assert!(AuthenticationOutcomeVerdict::Sufficient.allows_credential_commit());
        assert_eq!(
            AuthenticationOutcomeDecision::classify(
                observation,
                DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS
            ),
            AuthenticationOutcomeDecision {
                verdict: AuthenticationOutcomeVerdict::Sufficient,
                allows_credential_commit: true,
            }
        );
    }

    #[test]
    fn error_marker_is_insufficient() {
        let observation = AuthenticationOutcomeObservation {
            error_marker_present: true,
            auth_fields_present: true,
            elapsed_ms: 200.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Insufficient
        );
        assert!(!AuthenticationOutcomeVerdict::Insufficient.allows_credential_commit());
    }

    #[test]
    fn error_and_success_conflict() {
        let observation = AuthenticationOutcomeObservation {
            success_marker_present: true,
            error_marker_present: true,
            elapsed_ms: 100.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Conflicting
        );
    }

    #[test]
    fn spa_mutation_without_success_is_insufficient() {
        let observation = AuthenticationOutcomeObservation {
            same_document_mutation: true,
            auth_fields_present: false,
            elapsed_ms: 400.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Insufficient
        );
    }

    #[test]
    fn spa_success_marker_is_sufficient() {
        let observation = AuthenticationOutcomeObservation {
            same_document_mutation: true,
            success_marker_present: true,
            auth_fields_present: false,
            elapsed_ms: 250.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Sufficient
        );
    }

    #[test]
    fn iframe_success_requires_explicit_marker() {
        let navigated_only = AuthenticationOutcomeObservation {
            in_iframe: true,
            navigated_away_from_auth_path: true,
            auth_fields_present: false,
            elapsed_ms: 300.into(),
            ..base()
        };
        assert_eq!(
            (navigated_only).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Insufficient
        );

        let with_marker = AuthenticationOutcomeObservation {
            in_iframe: true,
            success_marker_present: true,
            elapsed_ms: 300.into(),
            ..base()
        };
        assert_eq!(
            (with_marker).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Sufficient
        );
    }

    #[test]
    fn timeout_when_budget_elapses_without_success() {
        let observation = AuthenticationOutcomeObservation {
            navigated_away_from_auth_path: true,
            auth_fields_present: false,
            elapsed_ms: 8_000.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Timeout
        );
        assert!(!AuthenticationOutcomeVerdict::Timeout.allows_credential_commit());
    }

    #[test]
    fn multi_page_redirect_still_needs_success_marker() {
        let observation = AuthenticationOutcomeObservation {
            navigated_away_from_auth_path: true,
            auth_fields_present: false,
            same_document_mutation: false,
            elapsed_ms: 1_200.into(),
            ..base()
        };
        assert_eq!(
            (observation).classify_authentication_outcome(DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS),
            AuthenticationOutcomeVerdict::Insufficient
        );
    }

    #[test]
    fn verdict_names_are_stable() {
        assert_eq!(
            <&str>::from(AuthenticationOutcomeVerdict::Sufficient),
            "sufficient"
        );
        assert_eq!(
            <&str>::from(AuthenticationOutcomeVerdict::Insufficient),
            "insufficient"
        );
        assert_eq!(
            <&str>::from(AuthenticationOutcomeVerdict::Conflicting),
            "conflicting"
        );
        assert_eq!(
            <&str>::from(AuthenticationOutcomeVerdict::Timeout),
            "timeout"
        );
    }
}
