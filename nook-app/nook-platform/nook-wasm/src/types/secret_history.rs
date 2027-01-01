#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::{TypedBoundaryError, TypedOutput};
use js_sys::JsString;
use nook_core::{SecretHistory, SecretOriginDevice, SecretRevision};
use nook_i18n::{CatalogMessage, keys};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

/// Whether the item's origin names the device that created it.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookSecretOriginDeviceState {
    /// Imported or carried-forward items have no creating device row.
    NotApplicable,
    /// The origin device getters carry the creating device.
    Recorded,
}

/// Whether the item changed after its first recorded version.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookSecretRevisionState {
    /// The first recorded version is current; no modification rows apply.
    Original,
    /// The modification getters carry the current version's time and device.
    Revised,
}

/// One vault item's origin and last modification, for its detail panel.
///
/// Label getters return Rust-owned translation keys; a device value is the
/// `{device}` replacement for its key (empty when the key takes none). The
/// state getters say which rows apply; text getters of rows that do not apply
/// return empty strings.
#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookSecretHistory {
    history: SecretHistory,
}

#[wasm_bindgen]
impl NookSecretHistory {
    #[wasm_bindgen(getter, js_name = originLabelKey)]
    pub fn origin_label_key(&self) -> Result<tsify::Ts<CatalogMessage>, crate::NookRejection> {
        Ok(CatalogMessage::from(keys::VaultKey::from(&self.history.origin)).encode()?)
    }

    /// RFC 3339 time of the item's first recorded version.
    #[wasm_bindgen(getter, js_name = originAt)]
    pub fn origin_at(&self) -> Result<tsify::Ts<nook_core::IsoTimestamp>, crate::NookRejection> {
        Ok(self.history.origin.at().encode()?)
    }

    #[wasm_bindgen(getter, js_name = originDeviceState)]
    #[must_use]
    pub fn origin_device_state(&self) -> NookSecretOriginDeviceState {
        match SecretOriginDevice::from(&self.history.origin) {
            SecretOriginDevice::Recorded(_) => NookSecretOriginDeviceState::Recorded,
            SecretOriginDevice::NotApplicable => NookSecretOriginDeviceState::NotApplicable,
        }
    }

    #[wasm_bindgen(getter, js_name = originDeviceLabelKey)]
    pub fn origin_device_label_key(&self) -> Result<JsString, crate::NookRejection> {
        let SecretOriginDevice::Recorded(device) = SecretOriginDevice::from(&self.history.origin)
        else {
            return Ok(JsString::from(""));
        };
        Ok(CatalogMessage::from(keys::VaultKey::from(device))
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = originDeviceValue)]
    #[must_use]
    pub fn origin_device_value(&self) -> String {
        match SecretOriginDevice::from(&self.history.origin) {
            SecretOriginDevice::Recorded(device) => device.display_value(),
            SecretOriginDevice::NotApplicable => String::new(),
        }
    }

    #[wasm_bindgen(getter, js_name = revisionState)]
    #[must_use]
    pub fn revision_state(&self) -> NookSecretRevisionState {
        match &self.history.revision {
            SecretRevision::Original => NookSecretRevisionState::Original,
            SecretRevision::Revised { .. } => NookSecretRevisionState::Revised,
        }
    }

    /// RFC 3339 time of the current version when `Revised`.
    #[wasm_bindgen(getter, js_name = modifiedAt)]
    pub fn modified_at(&self) -> Result<JsString, crate::NookRejection> {
        let SecretRevision::Revised { at, .. } = &self.history.revision else {
            return Ok(JsString::from(""));
        };
        Ok(at
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = modifiedDeviceLabelKey)]
    pub fn modified_device_label_key(&self) -> Result<JsString, crate::NookRejection> {
        let SecretRevision::Revised { device, .. } = &self.history.revision else {
            return Ok(JsString::from(""));
        };
        Ok(CatalogMessage::from(keys::VaultKey::from(device))
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = modifiedDeviceValue)]
    #[must_use]
    pub fn modified_device_value(&self) -> String {
        match &self.history.revision {
            SecretRevision::Original => String::new(),
            SecretRevision::Revised { device, .. } => device.display_value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{IsoTimestamp, SecretHistoryDevice, SecretHistoryOrigin};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn history_wrapper_projects_origin_and_revision_rows() -> Result<(), crate::NookRejection> {
        let created = NookSecretHistory::from(SecretHistory {
            origin: SecretHistoryOrigin::Created {
                at: IsoTimestamp::try_from("2026-01-02T03:04:05Z".to_owned())?,
                device: SecretHistoryDevice::ThisDevice,
            },
            revision: SecretRevision::Revised {
                at: IsoTimestamp::try_from("2026-03-01T00:00:00Z".to_owned())?,
                device: SecretHistoryDevice::Unrecorded,
            },
        });
        assert_eq!(
            created.origin_label_key()?.to_rust()?,
            CatalogMessage::from(keys::VaultKey::FieldsHistoryCreated)
        );
        assert_eq!(created.origin_at()?.js_value(), "2026-01-02T03:04:05Z");
        assert_eq!(
            created.origin_device_state(),
            NookSecretOriginDeviceState::Recorded
        );
        assert_eq!(
            serde_wasm_bindgen::from_value::<CatalogMessage>(
                created.origin_device_label_key()?.into()
            )?,
            CatalogMessage::from(keys::VaultKey::FieldsHistoryDeviceThis)
        );
        assert_eq!(created.revision_state(), NookSecretRevisionState::Revised);
        assert_eq!(created.modified_at()?, "2026-03-01T00:00:00Z");
        assert_eq!(
            serde_wasm_bindgen::from_value::<CatalogMessage>(
                created.modified_device_label_key()?.into()
            )?,
            CatalogMessage::from(keys::VaultKey::FieldsHistoryDeviceUnrecorded)
        );
        assert_eq!(created.modified_device_value(), "");

        let carried = NookSecretHistory::from(SecretHistory {
            origin: SecretHistoryOrigin::CarriedForwardSince {
                at: IsoTimestamp::try_from("2026-05-05T00:00:00Z".to_owned())?,
            },
            revision: SecretRevision::Original,
        });
        assert_eq!(
            carried.origin_label_key()?.to_rust()?,
            CatalogMessage::from(keys::VaultKey::FieldsHistoryInVaultSince)
        );
        assert_eq!(
            carried.origin_device_state(),
            NookSecretOriginDeviceState::NotApplicable
        );
        assert_eq!(carried.origin_device_label_key()?, "");
        assert_eq!(carried.origin_device_value(), "");
        assert_eq!(carried.revision_state(), NookSecretRevisionState::Original);
        assert_eq!(carried.modified_at()?, "");
        assert_eq!(carried.modified_device_label_key()?, "");
        Ok(())
    }
}
