//! Glue between `nook_core` data structures and typed wasm exports.

use crate::NookError;
use js_sys::Date;
use nook_core::{UnlockedVaultMaterial, VaultContent};

/// One browser clock observation, kept typed until the JS/storage text edge.
pub(crate) struct BrowserTimestamp {
    value: js_sys::JsString,
}
impl BrowserTimestamp {
    pub(crate) fn now() -> Self {
        Self {
            value: Date::new_0().to_iso_string(),
        }
    }
}

impl From<BrowserTimestamp> for String {
    fn from(timestamp: BrowserTimestamp) -> Self {
        timestamp.value.into()
    }
}

impl TryFrom<BrowserTimestamp> for nook_core::IsoTimestamp {
    type Error = nook_core::ValidationError;

    fn try_from(timestamp: BrowserTimestamp) -> Result<Self, Self::Error> {
        Self::try_from(String::from(timestamp))
    }
}

pub(crate) struct LoadedVault {
    pub(crate) meta: nook_core::VaultMetaState,
    pub(crate) secrets_key: nook_core::SymmetricKey,
    pub(crate) members_key: nook_core::SymmetricKey,
}

/// Named values required by `LoadedVault::unlock`.
#[derive(Clone, Copy)]
pub(crate) struct LoadedVaultUnlockRequest<'a> {
    pub(crate) content: &'a str,
    pub(crate) identity: &'a nook_core::AppKey,
}

impl LoadedVault {
    pub(crate) fn unlock(request: LoadedVaultUnlockRequest<'_>) -> Result<Self, NookError> {
        let LoadedVaultUnlockRequest { content, identity } = request;
        let loaded = UnlockedVaultMaterial::from(VaultContent::from(content).unlock(identity)?);
        Ok(Self {
            meta: loaded.meta,
            secrets_key: loaded.secrets_key,
            members_key: loaded.members_key,
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::NookVaultSyncResult;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn conversion_helpers_cover_content_and_empty_projection_paths() -> Result<(), NookError> {
        assert!(
            VaultContent::from("not yaml")
                .requires_genesis(nook_core::VaultGenesisIntent::DetectExisting)
                .is_err()
        );
        assert!(!NookVaultSyncResult::unchanged().changed());
        assert!(NookVaultSyncResult::from(nook_core::VaultAccessStatus::Ready).changed());
        assert!(String::from(BrowserTimestamp::now()).ends_with('Z'));
        assert!(
            nook_core::VaultRecordView::from([].as_slice())
                .list_join_requests()?
                .is_empty()
        );
        assert!(crate::NookVaultManager::new().pending_joins()?.is_empty());
        assert!(matches!(
            crate::NookVaultManager::new().vault_members(),
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked
            ))
        ));
        Ok(())
    }
}
