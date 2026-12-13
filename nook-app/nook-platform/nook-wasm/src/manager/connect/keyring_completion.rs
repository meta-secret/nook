//! Keyring adoption and verified epoch reconciliation at connect completion.
use super::{
    EventGraphAuthorizationProjection, EventId, KeyringDbEnsureLocalKeyringForAppKey,
    KeyringVaultDekEpoch, KeyringVaultEventId, NookDatabase, NookError, NookVaultManager,
    SimpleGenesisCompletion, SimpleGenesisProgress, StoreId, VaultNameState, VerifiedPreviousEpoch,
};
use crate::storage::keyring::VaultKeyringInput;
use nook_core::{EventLookup, VaultStoreIdentityRef};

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
        let VaultStoreIdentityRef::Assigned(assigned) = self.vault.store_identity() else {
            NookDatabase::ensure_local_keyring_for_app_key(local_keyring).await?;
            return Ok(());
        };
        let store_id = StoreId::parse(assigned)?;
        if !self.event_log.enabled {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ));
        }
        let key_epoch = self.ensure_key_epoch().await?;
        let checkpoint = self.ensure_causal_event_checkpoint().await?;
        // Creating the checkpoint can append a merge event. Load after
        // that write and derive ancestry and recipients from one graph.
        let event_store = NookDatabase::load_local_event_store(store_id.as_str()).await?;
        let graph = event_store.load_graph(store_id.as_str())?;
        let checkpoint_event_id = EventId::parse(&checkpoint)?;
        let ordered_event_ids = graph.topological_order()?;
        let key_epoch_event_id = EventId::parse(&key_epoch)?;
        let verified_previous_key_epoch = match graph.get(&key_epoch_event_id) {
            EventLookup::UnknownEvent => VerifiedPreviousEpoch::Unverified,
            EventLookup::Recorded(event) if event.body.key_epoch == key_epoch_event_id => {
                VerifiedPreviousEpoch::Unverified
            }
            EventLookup::Recorded(event) => VerifiedPreviousEpoch::Verified(
                KeyringVaultEventId::parse(event.body.key_epoch.as_str())?,
            ),
        };
        let committed_event_ids = ordered_event_ids
            .iter()
            .map(|event_id| KeyringVaultEventId::parse(event_id.as_str()))
            .collect::<Result<Vec<_>, _>>()?;
        let checkpoint_ancestors = ordered_event_ids
            .iter()
            .filter(|event_id| graph.is_ancestor(event_id, &checkpoint_event_id))
            .map(|event_id| KeyringVaultEventId::parse(event_id.as_str()))
            .collect::<Result<Vec<_>, _>>()?;
        let Some(envelopes) = self.vault.meta.auth.get(&identity.auth_id()) else {
            NookDatabase::ensure_local_keyring_for_app_key(local_keyring).await?;
            return Ok(());
        };
        let input = VaultKeyringInput {
            app_key: identity,
            store_id: &store_id,
            secrets_envelope: envelopes.secrets_key.clone(),
            members_envelope: envelopes.members_key.clone(),
            key_epoch: KeyringVaultDekEpoch::Known {
                key_epoch: KeyringVaultEventId::parse(&key_epoch)?,
                checkpoint: KeyringVaultEventId::parse(&checkpoint)?,
            },
            verified_previous_key_epoch,
            committed_event_ids,
            checkpoint_ancestors,
            authorized_auth_ids: EventGraphAuthorizationProjection::new(&graph)
                .active_auth_ids()?,
        };
        NookDatabase::ensure_keyring_from_vault(input).await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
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
                checkpoint: KeyringVaultEventId::parse(checkpoint.as_str())?,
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
