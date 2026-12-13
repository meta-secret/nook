//! Self-enrollment of a key holder into a Simple vault's log.
//!
//! An identity-approved installation already holds the vault keys from its
//! identity envelope, so it writes its own membership directly instead of
//! leaving a pending `JoinRequested` for an owner to approve.

use super::NookVaultManager;
use crate::BrowserTimestamp;
use crate::NookDatabase;
use crate::NookError;
use nook_core::{
    BuildMembersRecordsRequest, DeviceSigningPublicKey, MemberFromIdentityRequest, MemberLabel,
    MultiDeviceError, ResolveMemberRosterRequest, RosterAddMemberRequest, StorageMode, VaultMember,
    VaultMetaGraphProjection, VaultMetaState, VaultOperation, VaultType,
};

impl NookVaultManager {
    /// Load only the current vault's provider event log before opening it.
    pub(super) async fn load_provider_vault_records(
        &mut self,
        members_key: &nook_core::SymmetricKey,
    ) -> Result<Vec<nook_core::StoredSecretRecord>, NookError> {
        if self.storage.mode() == StorageMode::Local {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultNotAtProvider,
            ));
        }
        self.sync_events_from_current_provider().await?;
        if self.vault.store_id.is_empty() || !self.event_log_has_events().await? {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ));
        }
        self.project_local_event_log(members_key).await
    }

    /// Project the open vault from the event log stored here: its secrets
    /// and metadata.
    pub(in crate::manager) async fn project_local_event_log(
        &mut self,
        members_key: &nook_core::SymmetricKey,
    ) -> Result<Vec<nook_core::StoredSecretRecord>, NookError> {
        let store = NookDatabase::load_local_event_store(&self.vault.store_id).await?;
        let graph = store.load_graph(&self.vault.store_id)?;
        let projection = nook_core::VaultProjection::from_graph(&graph, &self.vault.store_id)?;
        let user_records: Vec<nook_core::StoredSecretRecord> =
            projection.live_secrets(&graph).into_values().collect();
        let mut meta = VaultMetaState::from_stored_records(&user_records)?;
        VaultMetaGraphProjection::new(&graph).materialize_unlocked(&mut meta, members_key)?;
        self.vault.meta = meta;
        Ok(self.vault.meta.to_stored_records())
    }

    /// Write this key holder's membership into the vault log in one step.
    pub(in crate::manager) async fn persist_self_enrolled_membership(
        &mut self,
        records: &[nook_core::StoredSecretRecord],
        identity: &nook_core::AppKey,
        keys: &nook_core::VaultKeys,
    ) -> Result<(), NookError> {
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            return Err(MultiDeviceError::SentinelCeremonyRequired.into());
        }
        if !self.event_log_has_events().await? {
            return Err(NookError::Database(
                "Vault event log is required.".to_owned(),
            ));
        }
        let signing = self.ensure_signing_identity().await?;
        let signing_pk =
            DeviceSigningPublicKey::from_trusted(hex::encode(signing.verifying_key().as_bytes()));
        let existing_roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records,
            members_key: &keys.members_key,
        })?;
        let updated_roster = VaultMember::roster_add_member(RosterAddMemberRequest {
            roster: existing_roster,
            member: VaultMember::member_from_identity(MemberFromIdentityRequest {
                identity,
                enrolled_at: &BrowserTimestamp::now().into_iso_string(),
            }),
        });
        let member_records = VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster: updated_roster,
            members_key: &keys.members_key,
        })?;
        for record in &member_records {
            self.vault.meta.apply_record(record)?;
        }

        let auth_record = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
        let envelopes = nook_core::AuthEnvelopes::parse(auth_record.value.as_str())?;
        self.vault.meta.apply_record(&auth_record)?;
        self.append_vault_operations(vec![VaultOperation::JoinApproved {
            device_id: identity.app_id().clone(),
            encryption_public_key: identity.public_key().clone(),
            signing_public_key: signing_pk,
            label: MemberLabel::from_trusted(String::new()),
            secrets_key_ciphertext: envelopes.secrets_key,
            members_key_ciphertext: envelopes.members_key,
        }])
        .await?;
        self.flush_event_outbox().await?;
        self.persist_projection_cache().await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;

    use nook_core::AppKey;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn self_enrolled_membership_adds_an_authorized_member() -> anyhow::Result<()> {
        let keys = nook_core::VaultKeys::generate()?;
        let owner_identity = AppKey::generate()?;
        let joiner_identity = AppKey::generate()?;
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.protect_test_identity(&owner_identity).await?;
        manager.apply_genesis_vault_keys(&owner_identity, &keys)?;
        manager.bootstrap_event_log_genesis().await?;
        let records = manager.vault.meta.to_stored_records();

        manager
            .persist_self_enrolled_membership(&records, &joiner_identity, &keys)
            .await
            .map_err(|error| anyhow::anyhow!("membership persistence failed: {error:?}"))?;
        let graph = NookDatabase::load_local_event_store(&manager.vault.store_id)
            .await?
            .load_graph(&manager.vault.store_id)?;
        let approvals = graph
            .events()
            .flat_map(|(_, event)| event.body.operations.iter())
            .filter(|operation| {
                matches!(
                    operation,
                    nook_core::VaultOperation::JoinApproved { device_id, .. }
                        if device_id == joiner_identity.app_id()
                )
            })
            .count();
        assert_eq!(approvals, 1);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn self_enrolled_membership_requires_an_event_log() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        let identity = AppKey::generate()?;
        let keys = nook_core::VaultKeys::generate()?;
        let result = manager
            .persist_self_enrolled_membership(&[], &identity, &keys)
            .await;
        assert!(
            result.is_err(),
            "membership persistence without an event log must fail"
        );
        Ok(())
    }
}
