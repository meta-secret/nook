//! Live in-memory vault scope for queued extension authority checks.
use super::{NookVaultManager, VaultCryptoState};
use crate::TypedOutput;
use nook_companion_core::{ActiveExtensionVault, ExtensionActiveVaultScope};
use nook_core::StoreId;
use wasm_bindgen::prelude::wasm_bindgen;
use crate::NookError;

#[wasm_bindgen]
impl NookVaultManager {
    pub fn active_extension_vault_scope(
        &self,
    ) -> Result<tsify::Ts<ExtensionActiveVaultScope>, crate::NookRejection> {
        let VaultCryptoState::Unlocked(_) = &self.vault.crypto else {
            return Ok(ExtensionActiveVaultScope::NoActiveVault.encode()?);
        };
        if self.vault.store_id.trim().is_empty() {
            return Err(NookError::invariant(
                "Active extension vault identity is unavailable",
            ).into());
        }
        let result = ExtensionActiveVaultScope::Active(ActiveExtensionVault {
            vault_store_id: StoreId::parse(&self.vault.store_id)
                .map_err(NookError::from)?,
        });
        Ok(result.encode()?)
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use crate::TypedInput;
    use nook_core::StoreId;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn scope_tracks_decrypted_manager_state_and_reset() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = StoreId::before_genesis_placeholder().into_inner();
        assert_eq!(
            manager.active_extension_vault_scope()?.decode()?,
            ExtensionActiveVaultScope::NoActiveVault
        );
        manager.apply_vault_keys(&"a".repeat(64), &"b".repeat(64))?;
        assert_eq!(
            manager.active_extension_vault_scope()?.decode()?,
            ExtensionActiveVaultScope::Active(ActiveExtensionVault {
                vault_store_id: StoreId::before_genesis_placeholder()
            })
        );
        manager.reset_vault_session();
        assert_eq!(
            manager.active_extension_vault_scope()?.decode()?,
            ExtensionActiveVaultScope::NoActiveVault
        );
        manager.apply_vault_keys(&"a".repeat(64), &"b".repeat(64))?;
        assert!(manager.active_extension_vault_scope().is_err());
        Ok(())
    }
}
