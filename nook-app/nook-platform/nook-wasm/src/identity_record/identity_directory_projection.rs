//! JavaScript projections for an identity-directory snapshot.

use super::{
    NookIdentityDirectorySelection, NookIdentityDirectorySelectionKind,
    NookIdentityDirectorySnapshot, NookIdentitySnapshot, NookSelectedVaultIdentityContextKind,
};
use crate::BrowserSelectedVaultContextKind;
use crate::NookError;
use crate::device_access::NookDeviceAccessSnapshot;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookIdentityDirectorySnapshot {
    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `length` count through a JavaScript Number scalar"
        )
    )]
    pub fn length(&self) -> usize {
        self.identities.len()
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: accepts the identity-array index as a JavaScript Number scalar"
        )
    )]
    pub fn identity(&self, index: usize) -> Result<NookIdentitySnapshot, crate::NookRejection> {
        self.identities
            .get(index)
            .cloned()
            .ok_or_else(|| NookError::invariant("Identity index is out of bounds"))
            .map_err(Into::into)
    }

    #[wasm_bindgen(getter, js_name = selectedVaultContextKind)]
    pub fn selected_vault_context_kind(&self) -> NookSelectedVaultIdentityContextKind {
        NookSelectedVaultIdentityContextKind::selected_vault_context_kind(
            BrowserSelectedVaultContextKind {
                identities: &self.identities,
                current_app_granted: self.selected_vault_current_app_granted,
            },
        )
    }

    pub fn current_browser_identity(&self) -> Result<NookIdentitySnapshot, crate::NookRejection> {
        if self.selected_vault_context_kind()
            != NookSelectedVaultIdentityContextKind::LinkedWithCurrent
        {
            return Err(NookError::invariant(
                "No linked identity grants this browser access to the selected vault",
            )
            .into());
        }
        NookIdentitySnapshot::current_browser_identity(&self.identities)
            .cloned()
            .map_err(Into::into)
    }

    /// Return access evidence captured from the same protected app ID as the
    /// directory selection and current-browser ownership flags.
    pub fn device_access(&self) -> NookDeviceAccessSnapshot {
        self.access.clone()
    }

    #[wasm_bindgen(getter, js_name = selectionKind)]
    pub fn selection_kind(&self) -> NookIdentityDirectorySelectionKind {
        match self.selection {
            NookIdentityDirectorySelection::Empty => NookIdentityDirectorySelectionKind::Empty,
            NookIdentityDirectorySelection::Selected(_) => {
                NookIdentityDirectorySelectionKind::Selected
            }
        }
    }

    #[wasm_bindgen(getter, js_name = selectedIdentityId)]
    pub fn selected_identity_id(&self) -> Result<String, crate::NookRejection> {
        match &self.selection {
            NookIdentityDirectorySelection::Empty => {
                Err(NookError::invariant("Identity directory has no selection").into())
            }
            NookIdentityDirectorySelection::Selected(identity_id) => Ok(identity_id.clone()),
        }
    }
}
