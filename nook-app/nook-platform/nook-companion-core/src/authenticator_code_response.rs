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
use zeroize::Zeroizing;

const MAX_SAFE_JAVASCRIPT_INTEGER: f64 = 9_007_199_254_740_991.0;

/// JavaScript numbers are untrusted until the response has been admitted.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(transparent)]
pub(crate) struct AuthenticatorCodeExpiryWire(f64);

/// A positive integral Unix millisecond that JavaScript can represent exactly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct AuthenticatorCodeExpiryEpochMilliseconds(f64);

impl TryFrom<AuthenticatorCodeExpiryWire> for AuthenticatorCodeExpiryEpochMilliseconds {
    type Error = AuthenticatorCodeResponseDecodeError;

    fn try_from(wire: AuthenticatorCodeExpiryWire) -> Result<Self, Self::Error> {
        let AuthenticatorCodeExpiryWire(value) = wire;
        if value.is_finite()
            && value > 0.0
            && value.fract() == 0.0
            && value <= MAX_SAFE_JAVASCRIPT_INTEGER
        {
            Ok(Self(value))
        } else {
            Err(AuthenticatorCodeResponseDecodeError)
        }
    }
}

/// Own untrusted code bytes under redaction and zeroization during admission.
#[derive(Deserialize)]
#[serde(transparent)]
pub(crate) struct AuthenticatorCodeWire(Zeroizing<String>);

impl zeroize::Zeroize for AuthenticatorCodeWire {
    fn zeroize(&mut self) {
        let Self(code) = self;
        zeroize::Zeroize::zeroize(code);
    }
}

impl fmt::Debug for AuthenticatorCodeWire {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

#[derive(Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct AuthenticatorCodeSecret(Zeroizing<String>);

impl fmt::Debug for AuthenticatorCodeSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

impl TryFrom<AuthenticatorCodeWire> for AuthenticatorCodeSecret {
    type Error = AuthenticatorCodeResponseDecodeError;

    fn try_from(wire: AuthenticatorCodeWire) -> Result<Self, Self::Error> {
        let AuthenticatorCodeWire(code) = wire;
        if (6..=8).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_digit()) {
            Ok(Self(code))
        } else {
            Err(AuthenticatorCodeResponseDecodeError)
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatorCodeReadyWire {
    ok: bool,
    #[tsify(type = "AuthenticatorCodeSecret")]
    code: AuthenticatorCodeWire,
    #[serde(rename = "expiresAt")]
    #[tsify(type = "AuthenticatorCodeExpiryEpochMilliseconds")]
    expires_at: AuthenticatorCodeExpiryWire,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticatorCodeResponseKind {
    Ready,
    Rejected,
}

impl Serialize for AuthenticatorCodeResponseKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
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

impl TryFrom<AuthenticatorCodeResponseWire> for AuthenticatorCodeResponse {
    type Error = AuthenticatorCodeResponseDecodeError;
    fn try_from(wire: AuthenticatorCodeResponseWire) -> Result<Self, Self::Error> {
        match wire {
            AuthenticatorCodeResponseWire::Ready(AuthenticatorCodeReadyWire {
                ok: true,
                code,
                expires_at,
            }) => Ok(AuthenticatorCodeResponse::Ready {
                kind: AuthenticatorCodeResponseKind::Ready,
                code: code.try_into()?,
                expires_at: expires_at.try_into()?,
            }),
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
        let wire = AuthenticatorCodeWire(Zeroizing::new("819260".to_owned()));
        assert_eq!(format!("{wire:?}"), "[REDACTED]");
        let secret = AuthenticatorCodeSecret::try_from(wire)?;
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(
            serde_json::to_string(&secret)?.cmp(&serde_json::to_string("819260")?),
            Ordering::Equal
        );
        let mut discarded = AuthenticatorCodeWire(Zeroizing::new("819260".to_owned()));
        zeroize::Zeroize::zeroize(&mut discarded);
        assert!(AuthenticatorCodeSecret::try_from(discarded).is_err());
        Ok(())
    }

    #[test]
    fn decodes_six_to_eight_digit_totp_codes() {
        for code in ["123456", "1234567", "12345678"] {
            let wire = AuthenticatorCodeResponseWire::Ready(AuthenticatorCodeReadyWire {
                ok: true,
                code: AuthenticatorCodeWire(Zeroizing::new(code.to_owned())),
                expires_at: AuthenticatorCodeExpiryWire(1_725_000_030_000.0),
            });
            assert!(matches!(
                AuthenticatorCodeResponse::try_from(wire),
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
            assert!(AuthenticatorCodeResponse::try_from(wire).is_err());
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
