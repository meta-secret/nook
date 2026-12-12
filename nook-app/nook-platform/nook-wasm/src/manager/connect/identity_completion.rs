//! Identity adoption and verified epoch reconciliation at connect completion.
use super::{
    EventGraphAuthorizationProjection, EventId, IdentityDbEnsureLocalIdentityForAppKey,
    IdentityVaultDekEpoch, IdentityVaultEventId, NookDatabase, NookError, NookVaultManager,
    SimpleGenesisCompletion, SimpleGenesisProgress, StoreId, VaultNameState, VerifiedPreviousEpoch,
};
use crate::manager::EventLogSessionState;
use crate::storage::identity_record::LegacyVaultIdentityInput;
use nook_core::{EventGraph, EventLookup, VaultMetaState, VaultStoreIdentityRef};

/// Keep the checkpoint evidence and its source together until we know whether
/// this device has an envelope to reconcile.
enum ConnectedIdentityEvidence<'a> {
    Legacy(&'a VaultMetaState),
    Events(EventEvidence),
}

struct EventEvidence {
    graph: EventGraph,
    key_epoch: IdentityVaultEventId,
    checkpoint: IdentityVaultEventId,
    committed_event_ids: Vec<IdentityVaultEventId>,
    checkpoint_ancestors: Vec<IdentityVaultEventId>,
    verified_previous_key_epoch: VerifiedPreviousEpoch,
}

impl NookVaultManager {
    pub(super) async fn complete_connected_identity(
        &mut self,
        identity: &nook_core::DeviceIdentity,
        pending_cleanup: SimpleGenesisProgress,
    ) -> Result<(), NookError> {
        self.ensure_identity_after_connect(identity).await?;
        let SimpleGenesisProgress::Pending(completed) = pending_cleanup else {
            return Ok(());
        };
        SimpleGenesisCompletion {
            pending: &completed,
        }
        .clear_pending()
        .await
    }

    /// Persist a first-class Identity after connect, synthesizing from vault auth when needed.
    pub(in crate::manager) async fn ensure_identity_after_connect(
        &mut self,
        identity: &nook_core::DeviceIdentity,
    ) -> Result<(), NookError> {
        let label = match &self.vault.vault_name {
            VaultNameState::Named(name) if !name.trim().is_empty() => name.clone(),
            VaultNameState::Unnamed | VaultNameState::Named(_) => "Personal".to_owned(),
        };
        let local_identity = IdentityDbEnsureLocalIdentityForAppKey {
            app_key: identity,
            label: &label,
        };
        let VaultStoreIdentityRef::Assigned(assigned) = self.vault.store_identity() else {
            NookDatabase::ensure_local_identity_for_app_key(local_identity).await?;
            return Ok(());
        };
        let store_id = StoreId::parse(assigned)?;
        let evidence = match self.event_log {
            EventLogSessionState { enabled: false, .. } => {
                ConnectedIdentityEvidence::Legacy(&self.vault.meta)
            }
            EventLogSessionState { enabled: true, .. } => {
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
                        IdentityVaultEventId::parse(event.body.key_epoch.as_str())?,
                    ),
                };
                let committed_event_ids = ordered_event_ids
                    .iter()
                    .map(|event_id| IdentityVaultEventId::parse(event_id.as_str()))
                    .collect::<Result<Vec<_>, _>>()?;
                let checkpoint_ancestors = ordered_event_ids
                    .iter()
                    .filter(|event_id| graph.is_ancestor(event_id, &checkpoint_event_id))
                    .map(|event_id| IdentityVaultEventId::parse(event_id.as_str()))
                    .collect::<Result<Vec<_>, _>>()?;
                ConnectedIdentityEvidence::Events(EventEvidence {
                    graph,
                    key_epoch: IdentityVaultEventId::parse(&key_epoch)?,
                    checkpoint: IdentityVaultEventId::parse(&checkpoint)?,
                    committed_event_ids,
                    checkpoint_ancestors,
                    verified_previous_key_epoch,
                })
            }
        };
        let Some(envelopes) = self.vault.meta.auth.get(&identity.auth_id()) else {
            drop(evidence);
            NookDatabase::ensure_local_identity_for_app_key(local_identity).await?;
            return Ok(());
        };
        let input = match evidence {
            ConnectedIdentityEvidence::Legacy(metadata) => LegacyVaultIdentityInput {
                app_key: identity,
                store_id: &store_id,
                secrets_envelope: envelopes.secrets_key.clone(),
                members_envelope: envelopes.members_key.clone(),
                key_epoch: IdentityVaultDekEpoch::LegacyUnknown,
                verified_previous_key_epoch: VerifiedPreviousEpoch::Unverified,
                committed_event_ids: Vec::new(),
                checkpoint_ancestors: Vec::new(),
                authorized_auth_ids: metadata.auth.keys().cloned().collect(),
                label: &label,
            },
            ConnectedIdentityEvidence::Events(events) => LegacyVaultIdentityInput {
                app_key: identity,
                store_id: &store_id,
                secrets_envelope: envelopes.secrets_key.clone(),
                members_envelope: envelopes.members_key.clone(),
                key_epoch: IdentityVaultDekEpoch::Known {
                    key_epoch: events.key_epoch,
                    checkpoint: events.checkpoint,
                },
                verified_previous_key_epoch: events.verified_previous_key_epoch,
                committed_event_ids: events.committed_event_ids,
                checkpoint_ancestors: events.checkpoint_ancestors,
                authorized_auth_ids: EventGraphAuthorizationProjection::new(&events.graph)
                    .active_auth_ids()?,
                label: &label,
            },
        };
        NookDatabase::ensure_identity_from_legacy_vault(input).await?;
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
    async fn identity_completion_binds_the_active_recipient_to_the_latest_checkpoint()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.set_test_device_identity(&identity);
        manager.initialize_genesis_vault(&identity)?;
        manager.initialize_empty().await?;
        manager.ensure_identity_after_connect(&identity).await?;

        let checkpoint = manager.append_vault_operations(Vec::new()).await?;
        manager.ensure_identity_after_connect(&identity).await?;
        let store_id = StoreId::parse(&manager.vault.store_id)?;
        let directory = NookDatabase::load_identity_directory().await?;
        let [record] = directory.identities() else {
            return Err(NookError::invariant("expected one connected identity").into());
        };
        let nook_core::IdentityVaultBinding::Bound(dek) = record.vault_dek(&store_id) else {
            return Err(NookError::invariant("expected a vault binding").into());
        };
        assert_eq!(
            dek.key_epoch,
            IdentityVaultDekEpoch::Known {
                key_epoch: IdentityVaultEventId::parse(&manager.event_log.key_epoch)?,
                checkpoint: IdentityVaultEventId::parse(checkpoint.as_str())?,
            }
        );
        assert!(matches!(
            dek.app_envelopes(identity.app_id()),
            nook_auth2::IdentityVaultAppEnvelopes::Granted { .. }
        ));
        manager.delete_local_browser_data().await?;
        Ok(())
    }
}
