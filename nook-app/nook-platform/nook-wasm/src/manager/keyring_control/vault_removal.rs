//! Deleting a vault everywhere: the keyring log records its removal, and
//! every device (this one first) drops its local copy.

use crate::TypedInput;
use crate::manager::ManagerError;
use nook_core::{
    EventLogLocation, KeyringControlOperation, StorageMode, StoreId, VaultDeletionPlan,
    VaultDeletionRequest,
};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::storage::local_folder::LocalFolderHandles;
use crate::{NookDatabase, NookError};

#[wasm_bindgen]
impl NookVaultManager {
    /// Delete a vault from the keyring on every device. The removal is
    /// recorded in the keyring log, which replicates it; this browser drops
    /// its copy at once. The vault open in this session is refused.
    #[wasm_bindgen]
    pub async fn delete_vault_everywhere(
        &mut self,
        store_id: String,
    ) -> Result<(), crate::NookRejection> {
        let store_id = StoreId::parse(&store_id)?;
        let state = self.current_keyring_state().await?;
        let open_store_id = if self.vault.store_id.is_empty() {
            None
        } else {
            Some(StoreId::parse(&self.vault.store_id)?)
        };
        match (VaultDeletionRequest {
            state: &state,
            store_id: &store_id,
            open_store_id: open_store_id.as_ref(),
        })
        .plan()
        {
            VaultDeletionPlan::RefuseOpen => {
                Err(NookError::Database("Close this vault before deleting it.".to_owned()).into())
            }
            VaultDeletionPlan::RecordRemoval => {
                // Applying the new state locally drops this browser's copy.
                self.append_keyring_operations(vec![KeyringControlOperation::VaultRemoved {
                    store_id,
                }])
                .await?;
                Ok(())
            }
            VaultDeletionPlan::LocalOnly => {
                NookDatabase::forget_vault_removed_from_keyring(store_id.as_str()).await?;
                Ok(())
            }
        }
    }

    /// Delete a removed vault's files at one keyring mount. Only a vault the
    /// keyring log records as removed qualifies; its encrypted events would
    /// otherwise stay readable to anyone holding the keyring.
    #[wasm_bindgen]
    pub async fn delete_removed_vault_at_provider(
        &mut self,
        store_id: String,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        let store_id = StoreId::parse(&store_id)?;
        let state = self.current_keyring_state().await?;
        if !state.removed_vaults.contains(&store_id) {
            return Err(NookError::Database(
                "Only a vault deleted from the keyring is deleted at its providers.".to_owned(),
            )
            .into());
        }
        let restore_local = StorageMode::from(&self.storage) == StorageMode::Local;
        let result = async {
            self.prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            self.delete_provider_namespace_at(&EventLogLocation::Vault(store_id))
                .await
        }
        .await;
        if restore_local
            && let Err(restore) = self
                .prepare_storage_preserving_vault_metadata(&nook_core::StorageConnection::Local)
                .await
        {
            return Err(match result {
                Ok(()) => restore,
                Err(operation) => ManagerError::ProviderRestore {
                    restore: Box::new(restore),
                    operation: Box::new(operation),
                }
                .into(),
            }
            .into());
        }
        Ok(result?)
    }

    /// Delete a removed vault's files in one local-folder mount.
    #[wasm_bindgen]
    pub async fn delete_removed_vault_at_local_folder(
        &mut self,
        store_id: String,
        handle_id: String,
    ) -> Result<(), crate::NookRejection> {
        let store_id = StoreId::parse(&store_id)?;
        let state = self.current_keyring_state().await?;
        if !state.removed_vaults.contains(&store_id) {
            return Err(NookError::Database(
                "Only a vault deleted from the keyring is deleted at its providers.".to_owned(),
            )
            .into());
        }
        let folder = LocalFolderHandles::current()
            .open_folder(&handle_id)
            .await?;
        let nook_core::VaultPlacement::Filed(placed) =
            folder.placement(&EventLogLocation::Vault(store_id)).await?
        else {
            return Ok(());
        };
        Ok(folder.delete_namespace(&placed).await?)
    }
}
