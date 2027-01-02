use crate::WasmValueError;
use nook_companion_core::AuthenticatorCodeResponse;
use serde::Deserialize;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct AuthenticatorCodeAdmission(nook_companion_core::AuthenticatorCodeResponseWire);

/// Decode the complete ephemeral authenticator-code response contract.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_authenticator_code_response(
    response: &tsify::Ts<AuthenticatorCodeAdmission>,
) -> Result<tsify::Ts<nook_companion_core::AuthenticatorCodeResponse>, wasm_bindgen::JsError> {
    let response = response.to_rust().map_err(WasmValueError::decode)?;

    let AuthenticatorCodeAdmission(response) = response;
    let result = AuthenticatorCodeResponse::try_from(response)?;
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[cfg(test)]
mod admission_tests {
    use super::*;

    #[test]
    fn authenticator_code_admission_is_unknown_but_rust_decoded() {
        assert!(AuthenticatorCodeAdmission::DECL.ends_with(" = unknown;"));
        assert!(serde_json::from_str::<AuthenticatorCodeAdmission>("null").is_err());
        assert!(
            serde_json::from_str::<AuthenticatorCodeAdmission>(
                r#"{"ok":true,"code":"123456","expiresAt":1725000030000}"#,
            )
            .is_ok()
        );
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use crate::WasmValueError;
    use serde::{Deserialize, Serialize};
    use std::error::Error;
    use tsify::Ts;
    use wasm_bindgen::JsError;
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct AuthenticatorCodeFixture {
        ok: bool,
        code: &'static str,
        expires_at: f64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AuthenticatorCodeResult {
        expires_at: f64,
    }

    #[wasm_bindgen_test]
    fn bridge_requires_and_returns_expiry() -> Result<(), JsError> {
        let expires_at = 1_725_000_030_000.0;
        let input = serde_wasm_bindgen::to_value(&AuthenticatorCodeFixture {
            ok: true,
            code: "123456",
            expires_at,
        })
        .map_err(WasmValueError::serialize)?;
        let wire = Ts::new_unchecked(input);
        let response = super::decode_authenticator_code_response(&wire)?;
        let output = response.js_value();
        let result: AuthenticatorCodeResult =
            serde_wasm_bindgen::from_value(output).map_err(WasmValueError::deserialize)?;
        assert_eq!(result.expires_at, expires_at);
        let invalid = Ts::new_unchecked(JsValue::from_str("private-marker"));
        assert!(super::decode_authenticator_code_response(&invalid).is_err());
        let Err(reason) = invalid.to_rust().map_err(WasmValueError::decode) else {
            return Err(JsError::new("expected a malformed code response"));
        };
        assert!(matches!(reason, WasmValueError::Decode));
        assert_eq!(
            reason.to_string(),
            "Typed WASM value could not be converted."
        );
        assert!(!format!("{reason:?}").contains("private-marker"));
        assert!(reason.source().is_none());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn bridge_rejects_a_non_numeric_authenticator_code() -> Result<(), JsError> {
        let input = serde_wasm_bindgen::to_value(&AuthenticatorCodeFixture {
            ok: true,
            code: "invalid",
            expires_at: 1_725_000_030_000.0,
        })
        .map_err(WasmValueError::serialize)?;
        let wire = Ts::new_unchecked(input);
        assert!(super::decode_authenticator_code_response(&wire).is_err());
        Ok(())
    }
}
