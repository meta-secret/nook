//! JavaScript projections for a keyring-directory snapshot.

use super::snapshot_scope::SelectedVaultContext;
use super::{
    NookKeyringDirectorySelectionKind, NookKeyringDirectorySnapshot, NookKeyringSnapshot,
    NookSelectedVaultKeyringContextKind,
};
use crate::device_access::NookDeviceAccessSnapshot;
use crate::{NookError, TypedBoundaryError, TypedOutput};
use js_sys::JsString;
use nook_core::{KeyringId, KeyringSelection};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

/// The getter returns the same scalar as the stored transparent identifier.
#[derive(serde::Serialize, tsify::Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
struct SelectedKeyringOutput<'a>(&'a KeyringId);

#[wasm_bindgen]
impl NookKeyringDirectorySnapshot {
    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `length` count through a JavaScript Number scalar"
        )
    )]
    pub fn length(&self) -> usize {
        self.keyrings.len()
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: accepts the keyring-array index as a JavaScript Number scalar"
        )
    )]
    pub fn keyring(&self, index: usize) -> Result<NookKeyringSnapshot, crate::NookRejection> {
        self.keyrings
            .get(index)
            .map(<&NookKeyringSnapshot>::from)
            .cloned()
            .ok_or_else(|| NookError::invariant("Keyring index is out of bounds"))
            .map_err(Into::into)
    }

    #[wasm_bindgen(getter, js_name = selectedVaultContextKind)]
    pub fn selected_vault_context_kind(&self) -> NookSelectedVaultKeyringContextKind {
        SelectedVaultContext::from(self.keyrings.as_slice()).into()
    }

    pub fn current_browser_keyring(&self) -> Result<NookKeyringSnapshot, crate::NookRejection> {
        let context = SelectedVaultContext::from(self.keyrings.as_slice());
        Ok(<&NookKeyringSnapshot>::try_from(context)?.clone())
    }

    /// Return access evidence captured from the same protected app ID as the
    /// directory selection and current-browser ownership flags.
    pub fn device_access(&self) -> NookDeviceAccessSnapshot {
        self.access.clone()
    }

    #[wasm_bindgen(getter, js_name = selectionKind)]
    pub fn selection_kind(&self) -> NookKeyringDirectorySelectionKind {
        match self.selection {
            KeyringSelection::Empty => NookKeyringDirectorySelectionKind::Empty,
            KeyringSelection::Selected(_) => NookKeyringDirectorySelectionKind::Selected,
        }
    }

    #[wasm_bindgen(getter, js_name = selectedKeyringId)]
    pub fn selected_keyring_id(&self) -> Result<JsString, crate::NookRejection> {
        match &self.selection {
            KeyringSelection::Empty => {
                Err(NookError::invariant("Keyring directory has no selection").into())
            }
            KeyringSelection::Selected(keyring_id) => Ok(SelectedKeyringOutput(keyring_id)
                .encode()?
                .js_value()
                .dyn_into()
                .map_err(|_| TypedBoundaryError::Output)?),
        }
    }
}
