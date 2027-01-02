use crate::WasmValueError;
use nook_companion_core::StoreId;
use nook_companion_core::{ExtensionGrantAuthority, ExtensionGrantAuthorityRequest};
use tsify::Tsify;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[derive(Debug, Clone)]
pub struct NookPairingVaultId {
    store_id: StoreId,
}

impl<'a> From<&'a NookPairingVaultId> for &'a StoreId {
    fn from(id: &'a NookPairingVaultId) -> Self {
        &id.store_id
    }
}

#[wasm_bindgen]
impl NookPairingVaultId {
    #[wasm_bindgen(constructor)]
    pub fn new(value: &str) -> Result<Self, JsError> {
        StoreId::try_from(value.to_owned())
            .map(|store_id| Self { store_id })
            .map_err(JsError::from)
    }

    #[wasm_bindgen(getter)]
    pub fn value(&self) -> Result<tsify::Ts<StoreId>, JsError> {
        self.store_id.into_ts().map_err(WasmValueError::output)
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_grant_authority_response(
    response: &tsify::Ts<nook_companion_core::GrantAuthorityResponseJson>,
    requested: &NookPairingVaultId,
) -> Result<tsify::Ts<ExtensionGrantAuthority>, wasm_bindgen::JsError> {
    let response = response.to_rust().map_err(WasmValueError::decode)?;

    let result = response.decode(requested.into())?;
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn classify_extension_grant_authority(
    request: &tsify::Ts<ExtensionGrantAuthorityRequest>,
) -> Result<tsify::Ts<ExtensionGrantAuthority>, wasm_bindgen::JsError> {
    let request = request.to_rust().map_err(WasmValueError::decode)?;
    let result = { request.classify() };
    Tsify::into_ts(&result).map_err(WasmValueError::encode)
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use nook_companion_core::{ActiveExtensionVault, ExtensionActiveVaultScope, StoreId};
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use tsify::Ts;
    use wasm_bindgen::{JsError, JsValue};
    use wasm_bindgen_test::wasm_bindgen_test;

    struct GrantAuthorityFixture;

    impl GrantAuthorityFixture {
        fn assert_missing(
            result: Ts<ExtensionGrantAuthority>,
        ) -> Result<(), crate::BridgeTestError> {
            // This output intentionally has no Deserialize implementation: inspect its wire.
            assert_eq!(
                serde_wasm_bindgen::from_value::<serde_json::Value>(result.js_value())
                    .map_err(WasmValueError::deserialize)?,
                serde_json::to_value(ExtensionGrantAuthority::MissingActiveAuthority)?,
            );
            Ok(())
        }

        fn active_request() -> Result<Ts<ExtensionGrantAuthorityRequest>, WasmValueError> {
            // Deserialize-only input remains an untrusted JS fixture at the export edge.
            Ok(Ts::new_unchecked(
                serde_json::json!({
                    "stored_json": "{}",
                    "vault_store_id": StoreId::before_genesis_placeholder(),
                    "active_vault": ExtensionActiveVaultScope::Active(ActiveExtensionVault {
                        vault_store_id: StoreId::before_genesis_placeholder(),
                    }),
                })
                .serialize(&Serializer::json_compatible())
                .map_err(WasmValueError::serialize)?,
            ))
        }
    }

    #[wasm_bindgen_test]
    fn generated_decoder_preserves_missing_active_authority() -> Result<(), JsError> {
        let response = serde_json::to_string(&ExtensionGrantAuthority::MissingActiveAuthority)?;
        let result = decode_extension_grant_authority_response(
            &Ts::new_unchecked(JsValue::from_str(&response)),
            &NookPairingVaultId::new("store_abcdefghijk")?,
        )?;
        GrantAuthorityFixture::assert_missing(result)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    fn generated_pairing_vault_id_validates_and_projects_its_string_edge() -> Result<(), JsError> {
        let vault_id = NookPairingVaultId::new("store_abcdefghijk")?;
        assert_eq!(
            vault_id.value()?.js_value(),
            JsValue::from_str("store_abcdefghijk")
        );
        assert!(NookPairingVaultId::new("vault").is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn generated_decoder_rejects_unknown_authority() -> Result<(), JsError> {
        let requested = NookPairingVaultId::new("store_abcdefghijk")?;
        assert!(
            decode_extension_grant_authority_response(
                &Ts::new_unchecked(JsValue::from_str(r#"{"kind":"Unknown"}"#)),
                &requested,
            )
            .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn generated_classifier_admission_validates_store_ids() -> Result<(), JsError> {
        let request = GrantAuthorityFixture::active_request()?;
        // Keep direct decoder admission as well as the actual exported classification.
        request.to_rust().map_err(WasmValueError::decode)?;
        GrantAuthorityFixture::assert_missing(classify_extension_grant_authority(&request)?)?;
        let malformed: Ts<ExtensionGrantAuthorityRequest> = Ts::new_unchecked(
            serde_json::json!({
                "stored_json": "{}",
                "vault_store_id": "not-a-store-id",
                "active_vault": { "kind": "NoActiveVault" },
            })
            .serialize(&Serializer::json_compatible())
            .map_err(WasmValueError::serialize)?,
        );
        assert!(malformed.to_rust().is_err());
        assert!(classify_extension_grant_authority(&malformed).is_err());
        Ok(())
    }
}
