#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use nook_core::{SecretHistory, SecretOriginDevice, SecretRevision};
use nook_i18n::keys;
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
    #[must_use]
    pub fn origin_label_key(&self) -> String {
        keys::VaultKey::from(&self.history.origin).to_string()
    }

    /// RFC 3339 time of the item's first recorded version.
    #[wasm_bindgen(getter, js_name = originAt)]
    #[must_use]
    pub fn origin_at(&self) -> String {
        self.history.origin.at().to_string()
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
    #[must_use]
    pub fn origin_device_label_key(&self) -> String {
        match SecretOriginDevice::from(&self.history.origin) {
            SecretOriginDevice::Recorded(device) => keys::VaultKey::from(device).to_string(),
            SecretOriginDevice::NotApplicable => String::new(),
        }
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
    #[must_use]
    pub fn modified_at(&self) -> String {
        match &self.history.revision {
            SecretRevision::Original => String::new(),
            SecretRevision::Revised { at, .. } => at.to_string(),
        }
    }

    #[wasm_bindgen(getter, js_name = modifiedDeviceLabelKey)]
    #[must_use]
    pub fn modified_device_label_key(&self) -> String {
        match &self.history.revision {
            SecretRevision::Original => String::new(),
            SecretRevision::Revised { device, .. } => keys::VaultKey::from(device).to_string(),
        }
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
    fn history_wrapper_projects_origin_and_revision_rows() {
        let created = NookSecretHistory::from(SecretHistory {
            origin: SecretHistoryOrigin::Created {
                at: IsoTimestamp::from_trusted("2026-01-02T03:04:05Z".to_owned()),
                device: SecretHistoryDevice::ThisDevice,
            },
            revision: SecretRevision::Revised {
                at: IsoTimestamp::from_trusted("2026-03-01T00:00:00Z".to_owned()),
                device: SecretHistoryDevice::Unrecorded,
            },
        });
        assert_eq!(
            created.origin_label_key(),
            keys::VaultKey::FieldsHistoryCreated.as_str()
        );
        assert_eq!(created.origin_at(), "2026-01-02T03:04:05Z");
        assert_eq!(
            created.origin_device_state(),
            NookSecretOriginDeviceState::Recorded
        );
        assert_eq!(
            created.origin_device_label_key(),
            keys::VaultKey::FieldsHistoryDeviceThis.as_str()
        );
        assert_eq!(created.revision_state(), NookSecretRevisionState::Revised);
        assert_eq!(created.modified_at(), "2026-03-01T00:00:00Z");
        assert_eq!(
            created.modified_device_label_key(),
            keys::VaultKey::FieldsHistoryDeviceUnrecorded.as_str()
        );
        assert_eq!(created.modified_device_value(), "");

        let carried = NookSecretHistory::from(SecretHistory {
            origin: SecretHistoryOrigin::CarriedForwardSince {
                at: IsoTimestamp::from_trusted("2026-05-05T00:00:00Z".to_owned()),
            },
            revision: SecretRevision::Original,
        });
        assert_eq!(
            carried.origin_label_key(),
            keys::VaultKey::FieldsHistoryInVaultSince.as_str()
        );
        assert_eq!(
            carried.origin_device_state(),
            NookSecretOriginDeviceState::NotApplicable
        );
        assert_eq!(carried.origin_device_label_key(), "");
        assert_eq!(carried.origin_device_value(), "");
        assert_eq!(carried.revision_state(), NookSecretRevisionState::Original);
        assert_eq!(carried.modified_at(), "");
    }
}
