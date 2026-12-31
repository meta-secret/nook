//! Keyring adoption and verified epoch reconciliation at connect completion.
use super::{
    KeyringDbEnsureLocalKeyringForAppKey, NookDatabase, NookError, NookVaultManager,
    SimpleGenesisCompletion, SimpleGenesisProgress, VaultNameState,
};
use crate::storage::keyring::{ConnectedVaultReconciliation, KeyringReconciliationProgress};
use nook_core::{EventId, StoreId, VaultStoreIdentityRef};

impl NookVaultManager {
    pub(super) async fn complete_connected_keyring(
        &mut self,
        identity: &nook_core::AppKey,
        pending_cleanup: SimpleGenesisProgress,
    ) -> Result<(), NookError> {
        self.ensure_keyring_after_connect(identity).await?;
        let SimpleGenesisProgress::Pending(completed) = pending_cleanup else {
            return Ok(());
        };
        SimpleGenesisCompletion {
            pending: &completed,
        }
        .clear_pending()
        .await
    }

    /// Bind an existing keyring to the current, verified vault checkpoint.
    pub(in crate::manager) async fn ensure_keyring_after_connect(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<(), NookError> {
        let label = match &self.vault.vault_name {
            VaultNameState::Named(name) if !name.trim().is_empty() => name.clone(),
            VaultNameState::Unnamed | VaultNameState::Named(_) => "Personal".to_owned(),
        };
        let local_keyring = KeyringDbEnsureLocalKeyringForAppKey {
            app_key: identity,
            label: &label,
        };
        let VaultStoreIdentityRef::Assigned(assigned) = VaultStoreIdentityRef::from(&self.vault)
        else {
            NookDatabase::ensure_local_keyring_for_app_key(local_keyring).await?;
            return Ok(());
        };
        let store_id = StoreId::try_from(assigned.to_owned())?;
        if !self.event_log.enabled {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ));
        }
        let key_epoch = EventId::try_from(self.ensure_key_epoch().await?)?;
        let reconciliation = ConnectedVaultReconciliation {
            store_id: &store_id,
            app_key: identity,
            label: &label,
            key_epoch: &key_epoch,
        };
        if let KeyringReconciliationProgress::MergeRequired { parents } =
            reconciliation.reconcile().await?
        {
            let checkpoint = self.append_observed_operations(Vec::new(), parents).await?;
            reconciliation.complete_merge(&checkpoint).await?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{KeyringVaultDekEpoch, KeyringVaultEventId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn keyring_completion_binds_the_active_recipient_to_the_latest_checkpoint()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::AppKey::generate()?;
        manager.protect_test_identity(&identity).await?;
        manager.initialize_genesis_vault(&identity)?;
        manager.initialize_empty().await?;
        manager.ensure_keyring_after_connect(&identity).await?;

        let checkpoint = manager.append_vault_operations(Vec::new()).await?;
        // Mutating a session cache must not hide the grant in the durable signed graph.
        manager.vault.meta.auth.clear();
        manager.ensure_keyring_after_connect(&identity).await?;
        let store_id = StoreId::parse(&manager.vault.store_id)?;
        let directory = NookDatabase::load_keyring_directory().await?;
        let [record] = directory.keyrings() else {
            return Err(NookError::invariant("expected one connected keyring").into());
        };
        let nook_core::KeyringVaultBinding::Bound(dek) = record.vault_dek(&store_id) else {
            return Err(NookError::invariant("expected a vault binding").into());
        };
        assert_eq!(
            dek.key_epoch,
            KeyringVaultDekEpoch::Known {
                key_epoch: KeyringVaultEventId::parse(&manager.event_log.key_epoch)?,
                checkpoint: KeyringVaultEventId::try_from(&checkpoint)?,
            }
        );
        assert!(matches!(
            dek.app_envelopes(identity.app_id()),
            nook_auth2::KeyringVaultAppEnvelopes::Granted { .. }
        ));
        manager.delete_local_browser_data().await?;
        Ok(())
    }
}
