//! Shared vault-package boundary for paired encrypted event-log admission.

use crate::NookError;
use crate::{TypedInput, TypedOutput};
use nook_companion_core::{
    ExtensionVaultEventLogResponse, ExtensionVaultEventLogResponseDecodeRequest,
};
use tsify::Ts;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_vault_event_log_response(
    request: &Ts<ExtensionVaultEventLogResponseDecodeRequest>,
) -> Result<Ts<ExtensionVaultEventLogResponse>, crate::NookRejection> {
    let request = request.decode()?;
    let response = ExtensionVaultEventLogResponse::try_from(request).map_err(NookError::from)?;
    Ok(response.encode()?)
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
        type Error = NookError;

        fn try_from(fixture: ResponseFixture) -> Result<Self, Self::Error> {
            Ok(Ts::new_unchecked(
                fixture.serialize(&Serializer::json_compatible())?,
            ))
        }
    }

    #[wasm_bindgen_test]
    fn vault_package_decoder_preserves_typed_rejection_and_rejects_foreign_store()
    -> Result<(), crate::NookRejection> {
        let response = ExtensionVaultEventLogResponse::Rejected {
            reason: ExtensionVaultEventLogFailure::Locked,
        };
        let fixture = ResponseFixture {
            response: response.clone(),
            vault_store_id: StoreId::before_genesis_placeholder(),
        };
        assert_eq!(
            decode_extension_vault_event_log_response(&Ts::try_from(fixture)?)?.to_rust()?,
            response
        );
        let fixture = ResponseFixture {
            response: ExtensionVaultEventLogResponse::Exported {
                vault_store_id: StoreId::parse("store_lmnopqrstuv").map_err(NookError::from)?,
                event_log_records: Vec::new(),
            },
            vault_store_id: StoreId::before_genesis_placeholder(),
        };
        assert!(decode_extension_vault_event_log_response(&Ts::try_from(fixture)?).is_err());
        assert!(
            decode_extension_vault_event_log_response(&Ts::new_unchecked(
                serde_wasm_bindgen::to_value(&())?
            ))
            .is_err()
        );
        Ok(())
    }
}
