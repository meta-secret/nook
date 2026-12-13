//! Multi-device flows.
//!
//! Wraps the join / approve / enroll choreography that the `auth:` /
//! `joins:` / `members:` sections of a vault use.

use super::NookVaultManager;
use crate::BrowserTimestamp;
use crate::NookError;
use crate::{NookJoinRequest, NookVaultMember};
use nook_core::{
    AppId, DevicePublicKey, DeviceSigningPublicKey, MemberLabel, MultiDeviceError, SymmetricKey,
    VaultMetaState, VaultOperation, VaultType,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookVaultManager {
    /// Verify that passkey authorization loaded this browser's device identity.
    pub fn init_device(&mut self) -> Result<(), crate::NookRejection> {
        self.unlocked_app_key()?;
        Ok(())
    }

    pub fn list_pending_joins(&self) -> Result<Vec<NookJoinRequest>, crate::NookRejection> {
        Ok(self.pending_joins()?)
    }

    /// Pull the latest vault file from storage when it changed; update the active session.
    pub fn list_vault_members(&self) -> Result<Vec<NookVaultMember>, crate::NookRejection> {
        Ok(self.vault_members()?)
    }

    /// Rebuild missing roster rows from signed approvals and the active checkpoint.
    #[wasm_bindgen]
    pub async fn ensure_vault_roster_hydrated_js(&mut self) -> Result<bool, crate::NookRejection> {
        Ok(self.ensure_vault_roster_hydrated().await?)
    }

    /// Device B publishes a join request record with its public key.
    pub async fn create_join_request(
        &mut self,
        requested_at: String,
    ) -> Result<(), crate::NookRejection> {
        let identity = self.device_identity()?;
        let signing = self.ensure_signing_identity().await?;
        let signing_pk =
            DeviceSigningPublicKey::from_trusted(hex::encode(signing.verifying_key().as_bytes()));
        let record =
            nook_core::JoinRequestIssuance::with_signing_key(&identity, &requested_at, &signing_pk)
                .issue()?;
        self.vault.meta.apply_record(&record)?;
        self.persist_vault_change(vec![VaultOperation::JoinRequested {
            device_id: identity.app_id().clone(),
            encryption_public_key: identity.public_key().clone(),
            signing_public_key: signing_pk,
            label: MemberLabel::from_trusted(String::new()),
        }])
        .await?;
        Ok(())
    }

    /// Approve a Simple vault join by encrypting the vault keys for the requester.
    pub async fn approve_join_request(
        &mut self,
        join_device_id: String,
    ) -> Result<(), crate::NookRejection> {
        self.application
            .validate_session_access(self.vault.architecture.vault_type)?;
        // Sentinel commits its entire roster and shares at genesis.
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            return Err(MultiDeviceError::SentinelGenesisRosterFull.into());
        }
        let identity = self.device_identity()?;
        let records = self.stored_records_snapshot();
        let pending = nook_core::VaultRecordView::new(&records).list_join_requests()?;
        let join_device = AppId::parse(&join_device_id)?;
        let join = pending
            .into_iter()
            .find(|entry| entry.device_id == join_device)
            .ok_or_else(|| NookError::Database("Join request not found.".to_owned()))?;
        // The signed event and encrypted roster each retain this public identity tuple.
        let event_device_id = join.device_id.clone();
        let event_public_key = join.public_key.clone();
        let event_signing_public_key = join.signing_public_key.clone();
        let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
        let members_key = SymmetricKey::parse(&self.vault.members_key)?;
        let (auth_record, join_key, member_records) = nook_core::JoinRequestApproval::new(
            &secrets_key,
            &members_key,
            join,
            &identity,
            &records,
        )
        .approve()?;
        self.vault.meta.remove_key(&join_key);
        self.vault.meta.apply_record(&auth_record)?;
        self.vault.meta.replace_member_records(&member_records)?;
        let envelopes: nook_core::AuthEnvelopes = serde_json::from_str(auth_record.value.as_str())
            .map_err(|e| NookError::Serialization(e.to_string()))?;
        self.persist_vault_change(vec![VaultOperation::JoinApproved {
            device_id: event_device_id,
            encryption_public_key: event_public_key,
            signing_public_key: event_signing_public_key,
            label: MemberLabel::from_trusted(String::new()),
            secrets_key_ciphertext: envelopes.secrets_key,
            members_key_ciphertext: envelopes.members_key,
        }])
        .await?;
        Ok(())
    }
}

impl NookVaultManager {
    /// Approve an extension only when this manager was configured for the
    /// Simple app (or the unified development harness) and owns a Simple vault.
    pub async fn approve_extension_device(
        &mut self,
        join_device_id: String,
        join_public_key: String,
        join_signing_public_key: String,
        label: String,
    ) -> Result<(), crate::NookRejection> {
        self.application
            .validate_extension_approval(self.vault.architecture.vault_type)?;
        let identity = self.device_identity()?;
        let records = self.stored_records_snapshot();
        let join = nook_core::JoinRequest {
            device_id: AppId::parse(&join_device_id)?,
            public_key: DevicePublicKey::parse(&join_public_key)?,
            signing_public_key: DeviceSigningPublicKey::parse(&join_signing_public_key)?,
            requested_at: BrowserTimestamp::now().into_iso_string(),
        };
        // The signed event and encrypted roster each retain this public identity tuple.
        let event_device_id = join.device_id.clone();
        let event_public_key = join.public_key.clone();
        let event_signing_public_key = join.signing_public_key.clone();
        let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
        let members_key = SymmetricKey::parse(&self.vault.members_key)?;
        let (auth_record, _join_key, member_records) = nook_core::JoinRequestApproval::new(
            &secrets_key,
            &members_key,
            join,
            &identity,
            &records,
        )
        .approve()?;
        self.vault.meta.apply_record(&auth_record)?;
        self.vault.meta.replace_member_records(&member_records)?;
        let envelopes: nook_core::AuthEnvelopes = serde_json::from_str(auth_record.value.as_str())
            .map_err(|e| NookError::Serialization(e.to_string()))?;
        let operations = vec![VaultOperation::JoinApproved {
            device_id: event_device_id,
            encryption_public_key: event_public_key,
            signing_public_key: event_signing_public_key,
            label: MemberLabel::from_trusted(label),
            secrets_key_ciphertext: envelopes.secrets_key,
            members_key_ciphertext: envelopes.members_key,
        }];
        self.persist_vault_change(operations).await?;
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn device_signing_public_key_js(&mut self) -> Result<String, crate::NookRejection> {
        let signing = self.ensure_signing_identity().await?;
        Ok(hex::encode(signing.verifying_key().as_bytes()))
    }

    pub async fn deny_join_request(
        &mut self,
        join_device_id: String,
    ) -> Result<(), crate::NookRejection> {
        let records = self.stored_records_snapshot();
        let join_device = AppId::parse(&join_device_id)?;
        if !records.iter().any(|record| {
            nook_core::JoinRequest::parse_json(record.value.as_str())
                .is_ok_and(|join| join.device_id == join_device)
        }) {
            return Err(NookError::Database("Join request not found.".to_owned()).into());
        }
        let updated = nook_core::JoinRequestDenial::new(&records, &join_device).apply();
        self.vault.meta = VaultMetaState::from_stored_records(&updated)?;
        self.persist_vault_change(vec![VaultOperation::JoinDenied {
            device_id: join_device,
        }])
        .await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn empty_multi_device_queries_are_safe() -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.vault.members_key = nook_core::VaultKeys::generate()?
            .members_key
            .as_str()
            .to_owned()
            .into();
        assert!(manager.init_device().is_err());
        assert!(manager.list_pending_joins()?.is_empty());
        assert!(manager.list_vault_members()?.is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn guarded_multi_device_operations_fail_closed() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        assert!(
            manager
                .deny_join_request("not-a-device".to_owned())
                .await
                .is_err()
        );
        assert!(
            manager
                .rename_vault_member("not-an-auth-id".to_owned(), "x".to_owned())
                .await
                .is_err()
        );

        manager.vault.architecture = nook_core::VaultArchitecture::sentinel_personal(
            nook_core::DeviceMode::Standard,
            nook_core::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 0.into(),
            },
        );
        assert!(
            manager
                .revoke_vault_member("key_invalid".to_owned())
                .await
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn multi_device_identity_and_join_guards_fail_closed() -> Result<(), NookError> {
        let mut manager = NookVaultManager::new();
        assert!(manager.device_signing_public_key_js().await.is_err());
        assert!(
            manager
                .create_join_request("2026-09-06T00:00:00Z".to_owned())
                .await
                .is_err()
        );
        assert!(
            manager
                .approve_join_request("not-a-device".to_owned())
                .await
                .is_err()
        );
        assert!(
            manager
                .approve_extension_device(
                    "not-a-device".to_owned(),
                    "not-a-public-key".to_owned(),
                    "not-a-signing-key".to_owned(),
                    "label".to_owned(),
                )
                .await
                .is_err()
        );
        assert!(manager.ensure_vault_roster_hydrated_js().await.is_ok());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn simple_keys_join_lifecycle_updates_pending_requests_and_roster() -> anyhow::Result<()>
    {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let identity = manager.device_identity()?;
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;

        assert!(manager.init_device().is_ok());
        assert!(WasmFixture::js(manager.device_signing_public_key_js().await)?.len() > 10);
        assert!(WasmFixture::js(manager.list_pending_joins())?.is_empty());
        let owner_auth_id = WasmFixture::js(manager.list_vault_members())?
            .into_iter()
            .next()
            .map(|member| member.auth_id())
            .ok_or_else(|| anyhow::anyhow!("genesis owner is missing from roster"))?;

        manager
            .create_join_request("2026-09-07T00:00:00Z".to_owned())
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let pending = WasmFixture::js(manager.list_pending_joins())?;
        assert_eq!(pending.len(), 1);
        let owner_join_device = pending[0].device_id();
        manager
            .deny_join_request(owner_join_device)
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert!(WasmFixture::js(manager.list_pending_joins())?.is_empty());

        let joiner = nook_core::AppKey::generate()?;
        let join_record = nook_core::JoinRequestIssuance::with_signing_key(
            &joiner,
            "2026-09-07T00:01:00Z",
            &nook_core::SigningIdentity::generate()?.0.public_key(),
        )
        .issue()?;
        manager.vault.meta.apply_record(&join_record)?;
        assert_eq!(WasmFixture::js(manager.list_pending_joins())?.len(), 1);

        manager
            .approve_join_request(joiner.app_id().to_string())
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert!(WasmFixture::js(manager.list_pending_joins())?.is_empty());
        let members = WasmFixture::js(manager.list_vault_members())?;
        assert_eq!(members.len(), 2);
        assert!(
            members
                .iter()
                .any(|member| member.device_id() == joiner.app_id().to_string())
        );
        manager
            .rename_vault_member(owner_auth_id.clone(), "Work laptop".to_owned())
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert!(
            WasmFixture::js(manager.list_vault_members())?
                .iter()
                .any(|member| member.auth_id() == owner_auth_id && member.label() == "Work laptop")
        );

        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn simple_member_mutations_preserve_the_approved_extension() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let owner_identity = manager.device_identity()?;
        manager.initialize_genesis_vault(&owner_identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;

        let owner_auth_id = WasmFixture::js(manager.list_vault_members())?
            .into_iter()
            .next()
            .map(|member| member.auth_id())
            .ok_or_else(|| anyhow::anyhow!("genesis owner is missing from roster"))?;
        let owner_signing_key = WasmFixture::js(manager.device_signing_public_key_js().await)?;
        let joiner = nook_core::AppKey::generate()?;
        WasmFixture::js(
            manager
                .approve_extension_device(
                    joiner.app_id().to_string(),
                    joiner.public_key().to_string(),
                    owner_signing_key,
                    "Browser extension".to_owned(),
                )
                .await,
        )?;
        assert!(manager.vault.meta.secrets.is_empty());

        let extension_member = WasmFixture::js(manager.list_vault_members())?
            .into_iter()
            .find(|member| member.device_id() == joiner.app_id().to_string())
            .ok_or_else(|| anyhow::anyhow!("approved extension is missing from roster"))?;
        assert_eq!(extension_member.label(), "Browser extension");
        assert!(
            WasmFixture::js(manager.list_vault_members())?
                .into_iter()
                .any(|member| member.auth_id() == owner_auth_id)
        );

        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn sentinel_vaults_reject_late_join_approval_without_mutating_the_roster()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let identity = nook_core::AppKey::generate()?;
        manager.device.id = identity.app_id().to_string();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();

        manager.vault.architecture = nook_core::VaultArchitecture::sentinel_personal(
            nook_core::DeviceMode::Standard,
            nook_core::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 0.into(),
            },
        );
        let candidate = nook_core::AppKey::generate()?;
        let request = nook_core::JoinRequestIssuance::with_signing_key(
            &candidate,
            "2026-09-07T00:01:00Z",
            &nook_core::SigningIdentity::generate()?.0.public_key(),
        )
        .issue()?;
        manager.vault.meta.apply_record(&request)?;
        assert!(
            manager
                .approve_join_request(candidate.app_id().to_string())
                .await
                .is_err()
        );
        assert!(manager.vault.meta.sentinel_shares.is_empty());
        assert!(manager.vault.meta.joins.contains_key(candidate.app_id()));
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
