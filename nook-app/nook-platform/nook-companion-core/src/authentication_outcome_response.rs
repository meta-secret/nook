#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed runtime response boundary for authentication outcome classification.

use crate::AuthenticationOutcomeDecision;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationOutcomeCompletedWire {
    ok: bool,
    verdict: AuthenticationOutcomeDecision,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationOutcomeRejectedWire {
    ok: bool,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticationOutcomeResponseWire {
    Completed(AuthenticationOutcomeCompletedWire),
    Rejected(AuthenticationOutcomeRejectedWire),
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
pub enum AuthenticationOutcomeResponseKind {
    Completed,
    Rejected,
}

impl From<AuthenticationOutcomeResponseKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the authentication outcome response tag for JavaScript"
        )
    )]
    fn from(value: AuthenticationOutcomeResponseKind) -> Self {
        value as u8
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticationOutcomeResponse {
    Completed {
        kind: AuthenticationOutcomeResponseKind,
        verdict: AuthenticationOutcomeDecision,
    },
    Rejected {
        kind: AuthenticationOutcomeResponseKind,
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("authentication outcome response is malformed")]
pub struct AuthenticationOutcomeResponseDecodeError;

impl TryFrom<AuthenticationOutcomeResponseWire> for AuthenticationOutcomeResponse {
    type Error = AuthenticationOutcomeResponseDecodeError;

    fn try_from(wire: AuthenticationOutcomeResponseWire) -> Result<Self, Self::Error> {
        match wire {
            AuthenticationOutcomeResponseWire::Completed(AuthenticationOutcomeCompletedWire {
                ok: true,
                verdict,
            }) => Ok(Self::Completed {
                kind: AuthenticationOutcomeResponseKind::Completed,
                verdict,
            }),
            AuthenticationOutcomeResponseWire::Rejected(AuthenticationOutcomeRejectedWire {
                ok: false,
                reason,
            }) if !reason.trim().is_empty() => Ok(Self::Rejected {
                kind: AuthenticationOutcomeResponseKind::Rejected,
                reason,
            }),
            AuthenticationOutcomeResponseWire::Completed(_)
            | AuthenticationOutcomeResponseWire::Rejected(_) => {
                Err(AuthenticationOutcomeResponseDecodeError)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_closed_outcome_variants() -> anyhow::Result<()> {
        for serialized in [
            r#"{"ok":true,"verdict":{"verdict":0,"allowsCredentialCommit":true}}"#,
            r#"{"ok":false,"reason":"outcome-classify-failed"}"#,
        ] {
            let wire = serde_json::from_str::<AuthenticationOutcomeResponseWire>(serialized)?;
            assert!(AuthenticationOutcomeResponse::try_from(wire).is_ok());
        }
        Ok(())
    }

    #[test]
    fn rejects_contradictory_and_foreign_outcome_fields() -> serde_json::Result<()> {
        for serialized in [
            r#"{"ok":true,"verdict":{"verdict":0,"allowsCredentialCommit":true},"reason":"outcome-classify-failed"}"#,
            r#"{"ok":false,"reason":"outcome-classify-failed","verdict":{"verdict":0,"allowsCredentialCommit":true}}"#,
        ] {
            assert!(
                serde_json::from_str::<AuthenticationOutcomeResponseWire>(serialized).is_err(),
                "accepted {serialized}"
            );
        }
        for serialized in [
            r#"{"ok":false,"reason":" "}"#,
            r#"{"ok":false,"verdict":{"verdict":0,"allowsCredentialCommit":true}}"#,
        ] {
            let wire = serde_json::from_str::<AuthenticationOutcomeResponseWire>(serialized)?;
            assert!(
                matches!(
                    AuthenticationOutcomeResponse::try_from(wire),
                    Err(AuthenticationOutcomeResponseDecodeError)
                ),
                "accepted {serialized}"
            );
        }
        Ok(())
    }
}
