//! Unknown extension messages enter typed passkey schemas at this JS boundary.
use crate::NookError;
use crate::{TypedInput, TypedOutput};
use nook_auth2::DevicePassphraseDisplay;
use nook_companion_core::{
    DevicePassphraseDisplayError, ExtensionSessionDeviceResponse, ExtensionSessionOperationError,
    ExtensionSessionStatus, PasskeyByteMaterial, PasskeySetupAvailability, PasskeySetupMaterial,
    PasskeySetupMaterialResponse, PasskeyUnlockAvailability, PasskeyUnlockMaterial,
    PasskeyUnlockMaterialResponse,
};
use serde::Deserialize;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// Typed admission boundary for an untrusted Chrome setup response.
#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct PasskeySetupMaterialAdmission(PasskeySetupMaterialResponse);

/// Typed admission boundary for an untrusted Chrome unlock response.
#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct PasskeyUnlockMaterialAdmission(PasskeyUnlockMaterialResponse);

/// Typed admission boundary for an untrusted Chrome session response.
#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct ExtensionSessionOperationAdmission(
    nook_companion_core::ExtensionSessionOperationResponseWire,
);

impl TryFrom<PasskeySetupMaterialAdmission> for PasskeySetupMaterial {
    type Error = NookError;

    fn try_from(
        PasskeySetupMaterialAdmission(response): PasskeySetupMaterialAdmission,
    ) -> Result<Self, Self::Error> {
        match response.setup {
            PasskeySetupAvailability::Available(material) => Ok(material),
            PasskeySetupAvailability::Unavailable => Err(NookError::invariant(
                "Extension session returned a malformed setup response.",
            )),
        }
    }
}

impl TryFrom<PasskeyUnlockMaterialAdmission> for PasskeyUnlockMaterial {
    type Error = NookError;

    fn try_from(
        PasskeyUnlockMaterialAdmission(response): PasskeyUnlockMaterialAdmission,
    ) -> Result<Self, Self::Error> {
        match response.material {
            PasskeyUnlockAvailability::Available(material) => Ok(material),
            PasskeyUnlockAvailability::Unavailable => Err(NookError::invariant(
                "Extension session returned a malformed unlock response.",
            )),
        }
    }
}

impl TryFrom<ExtensionSessionOperationAdmission> for ExtensionSessionDeviceResponse {
    type Error = ExtensionSessionOperationError;

    fn try_from(
        ExtensionSessionOperationAdmission(response): ExtensionSessionOperationAdmission,
    ) -> Result<Self, Self::Error> {
        response.try_into()
    }
}

impl TryFrom<ExtensionSessionOperationAdmission> for ExtensionSessionStatus {
    type Error = ExtensionSessionOperationError;

    fn try_from(
        ExtensionSessionOperationAdmission(response): ExtensionSessionOperationAdmission,
    ) -> Result<Self, Self::Error> {
        response.try_into()
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_passkey_setup_material_response(
    value: &tsify::Ts<PasskeySetupMaterialAdmission>,
) -> Result<tsify::Ts<PasskeySetupMaterial>, crate::NookRejection> {
    Ok(PasskeySetupMaterial::try_from(value.decode()?)?.encode()?)
}
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_passkey_unlock_material_response(
    value: &tsify::Ts<PasskeyUnlockMaterialAdmission>,
) -> Result<tsify::Ts<PasskeyUnlockMaterial>, crate::NookRejection> {
    Ok(PasskeyUnlockMaterial::try_from(value.decode()?)?.encode()?)
}
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn admit_passkey_byte_material(
    value: &tsify::Ts<PasskeyByteMaterial>,
) -> Result<tsify::Ts<PasskeyByteMaterial>, crate::NookRejection> {
    Ok(value.decode()?.encode()?)
}

/// Admit the full session device response at the unknown Chrome message boundary.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_session_device_response(
    value: &tsify::Ts<ExtensionSessionOperationAdmission>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionSessionDeviceResponse>, crate::NookRejection> {
    Ok(ExtensionSessionDeviceResponse::try_from(value.decode()?)?.encode()?)
}
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_session_status_details(
    value: &tsify::Ts<ExtensionSessionOperationAdmission>,
) -> Result<tsify::Ts<nook_companion_core::ExtensionSessionStatus>, crate::NookRejection> {
    Ok(ExtensionSessionStatus::try_from(value.decode()?)?.encode()?)
}

/// Full configurations, not the identity-only metadata request projection.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn admit_extension_storage_providers(
    value: Vec<tsify::Ts<nook_core::StorageProvider>>,
) -> Result<Vec<tsify::Ts<nook_core::StorageProvider>>, crate::NookRejection> {
    let value = value
        .into_iter()
        .map(|value| value.decode())
        .collect::<Result<Vec<_>, _>>()?;
    Ok(value
        .iter()
        .map(TypedOutput::encode)
        .collect::<Result<Vec<_>, _>>()?)
}

/// Only a successful, well-formed session response may supply display words.
#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct DevicePassphraseSetupAdmission(nook_companion_core::DevicePassphraseSetupResponse);

impl From<DevicePassphraseDisplayError> for NookError {
    fn from(error: DevicePassphraseDisplayError) -> Self {
        match error {
            DevicePassphraseDisplayError::Rejected => {
                Self::invariant("Extension session rejected device passphrase setup.")
            }
            DevicePassphraseDisplayError::InvalidWords(cause) => Self::DeviceKeyProtection(cause),
        }
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_device_passphrase_setup_response(
    value: &tsify::Ts<DevicePassphraseSetupAdmission>,
) -> Result<tsify::Ts<DevicePassphraseDisplay>, crate::NookRejection> {
    let DevicePassphraseSetupAdmission(response) = value.decode()?;
    Ok(DevicePassphraseDisplay::try_from(response)?.encode()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_admissions_declare_unknown_inputs_with_real_rust_decoders() {
        assert!(
            PasskeySetupMaterialAdmission::DECL
                .ends_with("export type PasskeySetupMaterialAdmission = unknown;")
        );
        assert!(
            PasskeyUnlockMaterialAdmission::DECL
                .ends_with("export type PasskeyUnlockMaterialAdmission = unknown;")
        );
        assert!(
            ExtensionSessionOperationAdmission::DECL
                .ends_with("export type ExtensionSessionOperationAdmission = unknown;")
        );
    }

    #[test]
    fn chrome_admissions_accept_complete_typed_responses() -> anyhow::Result<()> {
        let setup = serde_json::from_str::<PasskeySetupMaterialAdmission>(
            r#"{"setup":{"userHandle":[1],"prfInput":[2]}}"#,
        )?;
        let setup = PasskeySetupMaterial::try_from(setup)?;
        assert_eq!(
            setup.user_handle,
            serde_json::from_str::<PasskeyByteMaterial>("[1]")?
        );
        assert_eq!(
            setup.prf_input,
            serde_json::from_str::<PasskeyByteMaterial>("[2]")?
        );

        let unlock = serde_json::from_str::<PasskeyUnlockMaterialAdmission>(
            r#"{"material":{"credentialId":[3],"prfInput":[4]}}"#,
        )?;
        let unlock = PasskeyUnlockMaterial::try_from(unlock)?;
        assert_eq!(
            unlock.credential_id,
            serde_json::from_str::<PasskeyByteMaterial>("[3]")?
        );
        assert_eq!(
            unlock.prf_input,
            serde_json::from_str::<PasskeyByteMaterial>("[4]")?
        );

        let ExtensionSessionOperationAdmission(status) = serde_json::from_str::<
            ExtensionSessionOperationAdmission,
        >(r#"{"ok":true,"status":1}"#)?;
        assert!(matches!(
            ExtensionSessionStatus::try_from(status)?,
            ExtensionSessionStatus::Inactive { .. }
        ));
        Ok(())
    }

    #[test]
    fn chrome_admissions_reject_malformed_nested_values() -> anyhow::Result<()> {
        let absent = serde_json::from_str::<PasskeySetupMaterialAdmission>("{}")?;
        assert!(PasskeySetupMaterial::try_from(absent).is_err());
        let missing = serde_json::from_str::<PasskeyUnlockMaterialAdmission>("{}")?;
        assert!(PasskeyUnlockMaterial::try_from(missing).is_err());
        assert!(
            serde_json::from_str::<PasskeySetupMaterialAdmission>(
                r#"{"setup":{"userHandle":[256],"prfInput":[2]}}"#,
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<PasskeyUnlockMaterialAdmission>(
                r#"{"material":{"credentialId":[3],"prfInput":["4"]}}"#,
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<ExtensionSessionOperationAdmission>(
                r#"{"ok":true,"status":99}"#,
            )
            .is_err()
        );
        Ok(())
    }
}
