#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Typed runtime response boundary for generated authenticator codes.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use std::fmt;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::{Zeroize, Zeroizing};

const MAX_SAFE_JAVASCRIPT_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Absolute expiry for an ephemeral TOTP value, expressed in Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct AuthenticatorCodeExpiryEpochMilliseconds(f64);

impl AuthenticatorCodeExpiryEpochMilliseconds {
    pub(crate) fn is_valid(self) -> bool {
        self.0.is_finite()
            && self.0 > 0.0
            && self.0.fract() == 0.0
            && self.0 <= MAX_SAFE_JAVASCRIPT_INTEGER
    }
}

#[derive(Deserialize, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct AuthenticatorCodeSecret(String);

impl fmt::Debug for AuthenticatorCodeSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

impl AuthenticatorCodeSecret {
    fn is_valid(&self) -> bool {
        let code = self.as_str();
        (6..=8).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_digit())
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

impl Zeroize for AuthenticatorCodeSecret {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for AuthenticatorCodeSecret {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatorCodeReadyWire {
    ok: bool,
    code: AuthenticatorCodeSecret,
    #[serde(rename = "expiresAt")]
    expires_at: AuthenticatorCodeExpiryEpochMilliseconds,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatorCodeRejectedWire {
    ok: bool,
    #[tsify(type = "string")]
    reason: Zeroizing<String>,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(untagged)]
pub enum AuthenticatorCodeResponseWire {
    Ready(AuthenticatorCodeReadyWire),
    Rejected(AuthenticatorCodeRejectedWire),
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u8")]
pub enum AuthenticatorCodeResponseKind {
    Ready,
    Rejected,
}

impl From<AuthenticatorCodeResponseKind> for u8 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the authenticator code response tag for JavaScript"
        )
    )]
    fn from(value: AuthenticatorCodeResponseKind) -> Self {
        value as u8
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum AuthenticatorCodeResponse {
    Ready {
        kind: AuthenticatorCodeResponseKind,
        code: AuthenticatorCodeSecret,
        expires_at: AuthenticatorCodeExpiryEpochMilliseconds,
    },
    Rejected {
        kind: AuthenticatorCodeResponseKind,
        #[tsify(type = "string")]
        reason: Zeroizing<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("authenticator code response is malformed")]
pub struct AuthenticatorCodeResponseDecodeError;

impl AuthenticatorCodeResponse {
    pub fn from_wire(
        wire: AuthenticatorCodeResponseWire,
    ) -> Result<AuthenticatorCodeResponse, AuthenticatorCodeResponseDecodeError> {
        match wire {
            AuthenticatorCodeResponseWire::Ready(AuthenticatorCodeReadyWire {
                ok: true,
                code,
                expires_at,
            }) if code.is_valid() && expires_at.is_valid() => {
                Ok(AuthenticatorCodeResponse::Ready {
                    kind: AuthenticatorCodeResponseKind::Ready,
                    code,
                    expires_at,
                })
            }
            AuthenticatorCodeResponseWire::Rejected(AuthenticatorCodeRejectedWire {
                ok: false,
                reason,
            }) if !reason.trim().is_empty() => Ok(AuthenticatorCodeResponse::Rejected {
                kind: AuthenticatorCodeResponseKind::Rejected,
                reason,
            }),
            AuthenticatorCodeResponseWire::Ready(_)
            | AuthenticatorCodeResponseWire::Rejected(_) => {
                Err(AuthenticatorCodeResponseDecodeError)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn browser_secret_preserves_wire_and_redacts_diagnostics() -> anyhow::Result<()> {
        let mut secret = AuthenticatorCodeSecret("819260".to_owned());
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(
            serde_json::to_string(&secret)?.cmp(&serde_json::to_string("819260")?),
            Ordering::Equal
        );
        secret.zeroize();
        assert!(secret.0.is_empty());
        Ok(())
    }

    #[test]
    fn decodes_six_to_eight_digit_totp_codes() {
        for code in ["123456", "1234567", "12345678"] {
            let wire = AuthenticatorCodeResponseWire::Ready(AuthenticatorCodeReadyWire {
                ok: true,
                code: AuthenticatorCodeSecret(code.to_owned()),
                expires_at: AuthenticatorCodeExpiryEpochMilliseconds(1_725_000_030_000.0),
            });
            assert!(matches!(
                AuthenticatorCodeResponse::from_wire(wire),
                Ok(AuthenticatorCodeResponse::Ready { expires_at, .. })
                    if expires_at == AuthenticatorCodeExpiryEpochMilliseconds(1_725_000_030_000.0)
            ));
        }
    }

    #[test]
    fn rejects_non_totp_contradictory_and_foreign_code_values() -> anyhow::Result<()> {
        for serialized in [
            r#"{"ok":true,"code":"12345","expiresAt":1725000030000}"#,
            r#"{"ok":true,"code":"123456789","expiresAt":1725000030000}"#,
            r#"{"ok":true,"code":"12a456","expiresAt":1725000030000}"#,
            r#"{"ok":false,"code":"123456","expiresAt":1725000030000}"#,
            r#"{"ok":true,"reason":"failed"}"#,
            r#"{"ok":false,"reason":" "}"#,
            r#"{"ok":true,"code":"123456","expiresAt":0}"#,
            r#"{"ok":true,"code":"123456","expiresAt":1.5}"#,
            r#"{"ok":true,"code":"123456","expiresAt":9007199254740992}"#,
        ] {
            let wire = serde_json::from_str::<AuthenticatorCodeResponseWire>(serialized)?;
            assert!(AuthenticatorCodeResponse::from_wire(wire).is_err());
        }
        assert!(
            serde_json::from_str::<AuthenticatorCodeResponseWire>(
                r#"{"ok":true,"code":"123456","expiresAt":1725000030000,"reason":"contradiction"}"#,
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<AuthenticatorCodeResponseWire>(
                r#"{"ok":true,"code":"123456"}"#,
            )
            .is_err()
        );
        Ok(())
    }
}
