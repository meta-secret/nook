//! JavaScript projections for a keyring-directory snapshot.

use super::{
    NookKeyringDirectorySelection, NookKeyringDirectorySelectionKind, NookKeyringDirectorySnapshot,
    NookKeyringSnapshot, NookSelectedVaultKeyringContextKind,
};
use crate::BrowserSelectedVaultContextKind;
use crate::NookError;
use crate::device_access::NookDeviceAccessSnapshot;
use wasm_bindgen::prelude::wasm_bindgen;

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
            .cloned()
            .ok_or_else(|| NookError::invariant("Keyring index is out of bounds"))
            .map_err(Into::into)
    }

    #[wasm_bindgen(getter, js_name = selectedVaultContextKind)]
    pub fn selected_vault_context_kind(&self) -> NookSelectedVaultKeyringContextKind {
        NookSelectedVaultKeyringContextKind::selected_vault_context_kind(
            BrowserSelectedVaultContextKind {
                keyrings: &self.keyrings,
                current_app_granted: self.selected_vault_current_app_granted,
            },
        )
    }

    pub fn current_browser_keyring(&self) -> Result<NookKeyringSnapshot, crate::NookRejection> {
        if self.selected_vault_context_kind()
            != NookSelectedVaultKeyringContextKind::LinkedWithCurrent
        {
            return Err(NookError::invariant(
                "No linked keyring grants this browser access to the selected vault",
            )
            .into());
        }
        NookKeyringSnapshot::current_browser_keyring(&self.keyrings)
            .cloned()
            .map_err(Into::into)
    }

    /// Return access evidence captured from the same protected app ID as the
    /// directory selection and current-browser ownership flags.
    pub fn device_access(&self) -> NookDeviceAccessSnapshot {
        self.access.clone()
    }

    #[wasm_bindgen(getter, js_name = selectionKind)]
    pub fn selection_kind(&self) -> NookKeyringDirectorySelectionKind {
        match self.selection {
            NookKeyringDirectorySelection::Empty => NookKeyringDirectorySelectionKind::Empty,
            NookKeyringDirectorySelection::Selected(_) => {
                NookKeyringDirectorySelectionKind::Selected
            }
        }
    }

    #[wasm_bindgen(getter, js_name = selectedKeyringId)]
    pub fn selected_keyring_id(&self) -> Result<String, crate::NookRejection> {
        match &self.selection {
            NookKeyringDirectorySelection::Empty => {
                Err(NookError::invariant("Keyring directory has no selection").into())
            }
            NookKeyringDirectorySelection::Selected(keyring_id) => Ok(keyring_id.clone()),
        }
    }
}
