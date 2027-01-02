//! Typed admission for paired-vault encrypted event delivery.

use crate::WasmValueError;
use nook_companion_core::ExtensionVaultEventLogResponse;
pub use nook_companion_core::{
    ExtensionVaultEventLogResponseAdmission, ExtensionVaultEventLogResponseDecodeRequest,
};
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_vault_event_log_response(
    request: &Ts<ExtensionVaultEventLogResponseDecodeRequest>,
) -> Result<Ts<ExtensionVaultEventLogResponse>, JsError> {
    let request = request
        .to_rust()
        .map_err(|_: tsify::Error| WasmValueError::EventLogResponse)?;
    let result = ExtensionVaultEventLogResponse::try_from(request)?;
    Tsify::into_ts(&result).map_err(WasmValueError::output)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_vault_event_log_grant(
    request: &Ts<nook_companion_core::ExtensionVaultEventLogGrantDecodeRequest>,
) -> Result<Ts<nook_companion_core::ExtensionVaultEventLogGrantDecision>, JsError> {
    let request = request
        .to_rust()
        .map_err(|_: tsify::Error| WasmValueError::GrantResponse)?;
    let result = nook_companion_core::ExtensionVaultEventLogGrantDecision::try_from(request)?;
    Tsify::into_ts(&result).map_err(WasmValueError::output)
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use nook_companion_core::{ExtensionVaultEventLogFailure, StoreId};
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Serialize)]
    struct ResponseFixture {
        response: ExtensionVaultEventLogResponse,
        vault_store_id: StoreId,
    }

    impl TryFrom<ResponseFixture> for Ts<ExtensionVaultEventLogResponseDecodeRequest> {
        type Error = WasmValueError;

        fn try_from(fixture: ResponseFixture) -> Result<Self, Self::Error> {
            Ok(Ts::new_unchecked(
                fixture
                    .serialize(&Serializer::json_compatible())
                    .map_err(WasmValueError::serialize)?,
            ))
        }
    }

    #[wasm_bindgen_test]
    fn exported_decoder_preserves_rejection_and_not_paired() -> Result<(), JsError> {
        for response in [
            ExtensionVaultEventLogResponse::NotPaired,
            ExtensionVaultEventLogResponse::Rejected {
                reason: ExtensionVaultEventLogFailure::Locked,
            },
        ] {
            let fixture = ResponseFixture {
                response: response.clone(),
                vault_store_id: StoreId::before_genesis_placeholder(),
            };
            assert_eq!(
                decode_extension_vault_event_log_response(&Ts::try_from(fixture)?)?
                    .to_rust()
                    .map_err(WasmValueError::decode)?,
                response
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn exported_decoder_rejects_foreign_vault_and_malformed_response() -> Result<(), JsError> {
        let fixture = ResponseFixture {
            response: ExtensionVaultEventLogResponse::Exported {
                vault_store_id: StoreId::parse("store_lmnopqrstuv")?,
                event_log_records: Vec::new(),
            },
            vault_store_id: StoreId::before_genesis_placeholder(),
        };
        assert!(decode_extension_vault_event_log_response(&Ts::try_from(fixture)?).is_err());
        assert!(
            decode_extension_vault_event_log_response(&Ts::new_unchecked(
                serde_wasm_bindgen::to_value(&()).map_err(WasmValueError::serialize)?
            ))
            .is_err()
        );
        Ok(())
    }

    #[derive(Serialize)]
    struct GrantFixture {
        authority_response: nook_companion_core::GrantAuthorityResponseJson,
        vault_store_id: StoreId,
    }

    #[wasm_bindgen_test]
    fn exported_grant_decoder_distinguishes_absent_and_broken_authority() -> Result<(), JsError> {
        use nook_companion_core::{ExtensionGrantAuthority, ExtensionVaultEventLogGrantDecision};
        for authority in [
            ExtensionGrantAuthority::NoMatchingAuthority,
            ExtensionGrantAuthority::MissingActiveAuthority,
            ExtensionGrantAuthority::InvalidStoredAuthority,
        ] {
            let fixture = GrantFixture {
                authority_response: serde_json::to_string(&authority)?.into(),
                vault_store_id: StoreId::before_genesis_placeholder(),
            };
            let request = Ts::new_unchecked(
                fixture
                    .serialize(&Serializer::json_compatible())
                    .map_err(WasmValueError::serialize)?,
            );
            let actual = decode_extension_vault_event_log_grant(&request)?;
            assert_eq!(
                serde_wasm_bindgen::from_value::<serde_json::Value>(actual.js_value())
                    .map_err(WasmValueError::deserialize)?,
                serde_json::to_value(ExtensionVaultEventLogGrantDecision::from(authority))?
            );
        }
        Ok(())
    }
}
