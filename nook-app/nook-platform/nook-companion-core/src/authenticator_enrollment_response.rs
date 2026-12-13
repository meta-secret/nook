#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed runtime response boundaries for authenticator enrollment.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticatorEnrollmentStagedWire {
    ok: bool,
    stage_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatorEnrollmentRejectedWire {
    ok: bool,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticatorEnrollmentStageResponseWire {
    Staged(AuthenticatorEnrollmentStagedWire),
    Rejected(AuthenticatorEnrollmentRejectedWire),
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
pub enum AuthenticatorEnrollmentStageResponseKind {
    Staged,
    Rejected,
}

impl From<AuthenticatorEnrollmentStageResponseKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the authenticator enrollment staging response tag for JavaScript"
        )
    )]
    fn from(value: AuthenticatorEnrollmentStageResponseKind) -> Self {
        value as u8
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum AuthenticatorEnrollmentStageResponse {
    Staged {
        kind: AuthenticatorEnrollmentStageResponseKind,
        stage_id: String,
    },
    Rejected {
        kind: AuthenticatorEnrollmentStageResponseKind,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AuthenticatorEnrollmentCompletedWire {
    ok: bool,
    secret_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticatorEnrollmentConfirmResponseWire {
    Completed(AuthenticatorEnrollmentCompletedWire),
    Rejected(AuthenticatorEnrollmentRejectedWire),
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
pub enum AuthenticatorEnrollmentConfirmResponseKind {
    Completed,
    Rejected,
}

impl From<AuthenticatorEnrollmentConfirmResponseKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the authenticator enrollment confirmation response tag for JavaScript"
        )
    )]
    fn from(value: AuthenticatorEnrollmentConfirmResponseKind) -> Self {
        value as u8
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum AuthenticatorEnrollmentConfirmResponse {
    Completed {
        kind: AuthenticatorEnrollmentConfirmResponseKind,
        secret_id: String,
    },
    Rejected {
        kind: AuthenticatorEnrollmentConfirmResponseKind,
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("authenticator enrollment response is malformed")]
pub struct AuthenticatorEnrollmentResponseDecodeError;

impl AuthenticatorEnrollmentStageResponse {
    pub fn from_wire(
        wire: AuthenticatorEnrollmentStageResponseWire,
    ) -> Result<AuthenticatorEnrollmentStageResponse, AuthenticatorEnrollmentResponseDecodeError>
    {
        match wire {
            AuthenticatorEnrollmentStageResponseWire::Staged(
                AuthenticatorEnrollmentStagedWire { ok: true, stage_id },
            ) if !stage_id.trim().is_empty() => Ok(AuthenticatorEnrollmentStageResponse::Staged {
                kind: AuthenticatorEnrollmentStageResponseKind::Staged,
                stage_id,
            }),
            AuthenticatorEnrollmentStageResponseWire::Rejected(
                AuthenticatorEnrollmentRejectedWire { ok: false, reason },
            ) if !reason.trim().is_empty() => Ok(AuthenticatorEnrollmentStageResponse::Rejected {
                kind: AuthenticatorEnrollmentStageResponseKind::Rejected,
                reason,
            }),
            AuthenticatorEnrollmentStageResponseWire::Staged(_)
            | AuthenticatorEnrollmentStageResponseWire::Rejected(_) => {
                Err(AuthenticatorEnrollmentResponseDecodeError)
            }
        }
    }
}

impl AuthenticatorEnrollmentConfirmResponse {
    pub fn from_wire(
        wire: AuthenticatorEnrollmentConfirmResponseWire,
    ) -> Result<AuthenticatorEnrollmentConfirmResponse, AuthenticatorEnrollmentResponseDecodeError>
    {
        match wire {
            AuthenticatorEnrollmentConfirmResponseWire::Completed(
                AuthenticatorEnrollmentCompletedWire {
                    ok: true,
                    secret_id,
                },
            ) if !secret_id.trim().is_empty() => {
                Ok(AuthenticatorEnrollmentConfirmResponse::Completed {
                    kind: AuthenticatorEnrollmentConfirmResponseKind::Completed,
                    secret_id,
                })
            }
            AuthenticatorEnrollmentConfirmResponseWire::Rejected(
                AuthenticatorEnrollmentRejectedWire { ok: false, reason },
            ) if !reason.trim().is_empty() => {
                Ok(AuthenticatorEnrollmentConfirmResponse::Rejected {
                    kind: AuthenticatorEnrollmentConfirmResponseKind::Rejected,
                    reason,
                })
            }
            AuthenticatorEnrollmentConfirmResponseWire::Completed(_)
            | AuthenticatorEnrollmentConfirmResponseWire::Rejected(_) => {
                Err(AuthenticatorEnrollmentResponseDecodeError)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_enrollment_domain_outcomes() -> anyhow::Result<()> {
        let staged = serde_json::from_str::<AuthenticatorEnrollmentStageResponseWire>(
            r#"{"ok":true,"stageId":"stage-1"}"#,
        )?;
        assert_eq!(
            AuthenticatorEnrollmentStageResponse::from_wire(staged)?,
            AuthenticatorEnrollmentStageResponse::Staged {
                kind: AuthenticatorEnrollmentStageResponseKind::Staged,
                stage_id: "stage-1".to_owned(),
            }
        );

        let completed = serde_json::from_str::<AuthenticatorEnrollmentConfirmResponseWire>(
            r#"{"ok":true,"secretId":"secret-1"}"#,
        )?;
        assert_eq!(
            AuthenticatorEnrollmentConfirmResponse::from_wire(completed)?,
            AuthenticatorEnrollmentConfirmResponse::Completed {
                kind: AuthenticatorEnrollmentConfirmResponseKind::Completed,
                secret_id: "secret-1".to_owned(),
            }
        );
        Ok(())
    }

    #[test]
    fn rejects_blank_contradictory_and_foreign_enrollment_values() -> anyhow::Result<()> {
        for serialized in [
            r#"{"ok":true,"stageId":" "}"#,
            r#"{"ok":false,"stageId":"stage-1"}"#,
            r#"{"ok":false,"reason":" "}"#,
        ] {
            let wire =
                serde_json::from_str::<AuthenticatorEnrollmentStageResponseWire>(serialized)?;
            assert!(AuthenticatorEnrollmentStageResponse::from_wire(wire).is_err());
        }
        for serialized in [
            r#"{"ok":true,"secretId":" "}"#,
            r#"{"ok":false,"secretId":"secret-1"}"#,
            r#"{"ok":true,"reason":"authenticator-locked"}"#,
        ] {
            let wire =
                serde_json::from_str::<AuthenticatorEnrollmentConfirmResponseWire>(serialized)?;
            assert!(AuthenticatorEnrollmentConfirmResponse::from_wire(wire).is_err());
        }
        assert!(
            serde_json::from_str::<AuthenticatorEnrollmentConfirmResponseWire>(
                r#"{"ok":true,"secretId":"secret-1","reason":"contradiction"}"#,
            )
            .is_err()
        );
        Ok(())
    }
}
