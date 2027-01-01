//! Multi-device flows.
//!
//! Wraps the join / approve / enroll choreography that the `auth:` /
//! `joins:` / `members:` sections of a vault use.

mod approval;

use super::NookVaultManager;
use crate::BrowserTimestamp;
use crate::NookError;
use crate::conversion::ExtensionApplicant;
use crate::{NookJoinRequest, NookVaultMember};
use approval::{ApprovalSession, JoinApproval};
use nook_core::{
    AppId, DevicePublicKey, DeviceSigningPublicKey, MemberLabel, MultiDeviceError, VaultMetaState,
    VaultOperation, VaultType,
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
        let signing_pk = DeviceSigningPublicKey::from(&signing);
        let record =
            nook_core::JoinRequestIssuance::with_signing_key(&identity, &requested_at, &signing_pk)
                .issue()?;
        self.vault.meta.apply_record(&record)?;
        self.persist_vault_change(vec![VaultOperation::JoinRequested {
            device_id: identity.app_id().clone(),
            encryption_public_key: identity.public_key().clone(),
            signing_public_key: signing_pk,
            label: MemberLabel::from(String::new()),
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
        let session = ApprovalSession::try_from(self)?;
        session
            .pending(&AppId::parse(&join_device_id)?)
            .await?
            .commit()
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
        let session = ApprovalSession::try_from(self)?;
        let applicant = ExtensionApplicant {
            device_id: AppId::parse(&join_device_id)?,
            public_key: DevicePublicKey::try_from(join_public_key)?,
            signing_public_key: DeviceSigningPublicKey::parse(&join_signing_public_key)?,
        };
        session
            .stage(JoinApproval::Extension {
                join: BrowserTimestamp::now().stamp_join(applicant),
                label: MemberLabel::from(label),
            })
            .await?
            .commit()
            .await?;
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
        self.vault.meta = VaultMetaState::try_from(updated.as_slice())?;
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
    use crate::NookDatabase;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{AppKey, EventId, JoinRequest, SigningIdentity};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    impl NookVaultManager {
        async fn approval_fixture() -> anyhow::Result<Self> {
            let mut manager = Self::new();
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            WasmFixture::js(manager.protect_passkey_fixture().await)?;
            let identity = manager.device_identity()?;
            manager.initialize_genesis_vault(&identity)?;
            manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
            manager.bootstrap_event_log_genesis().await?;
            Ok(manager)
        }

        async fn other_approval_tab(&self) -> anyhow::Result<Self> {
            let mut other = Self::new();
            other.set_test_app_key(&self.device_identity()?);
            WasmFixture::js(other.begin_vault_session(&self.vault.store_id))?;
            other.apply_vault_keys(self.vault.crypto.keys()?.clone())?;
            other.apply_event_projection_to_session().await?;
            Ok(other)
        }

        async fn signed_applicant(&mut self) -> anyhow::Result<Self> {
            let mut applicant = Self::new();
            WasmFixture::js(applicant.begin_local_keyring_creation("New device").await)?;
            WasmFixture::js(applicant.protect_passkey_fixture().await)?;
            WasmFixture::js(applicant.begin_vault_session(&self.vault.store_id))?;
            WasmFixture::js(
                applicant
                    .create_join_request("2026-09-07T00:01:00Z".to_owned())
                    .await,
            )?;
            self.apply_event_projection_to_session().await?;
            Ok(applicant)
        }

        async fn approval_event_ids(&self) -> anyhow::Result<Vec<EventId>> {
            Ok(
                NookDatabase::load_local_event_store_strict(&self.vault.store_id)
                    .await?
                    .event_ids(),
            )
        }
    }

    #[wasm_bindgen_test]
    fn empty_multi_device_queries_are_safe() -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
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
        let mut manager = NookVaultManager::approval_fixture().await?;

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

        let joiner = manager.signed_applicant().await?;
        assert_eq!(WasmFixture::js(manager.list_pending_joins())?.len(), 1);

        manager
            .approve_join_request(joiner.device.id.clone())
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert!(WasmFixture::js(manager.list_pending_joins())?.is_empty());
        let members = WasmFixture::js(manager.list_vault_members())?;
        assert_eq!(members.len(), 2);
        assert!(
            members
                .iter()
                .any(|member| member.device_id() == joiner.device.id)
        );
        manager
            .rename_vault_member(owner_auth_id.clone(), "Work laptop".to_owned())
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let renamed = WasmFixture::js(manager.list_vault_members())?
            .into_iter()
            .find(|member| member.auth_id() == owner_auth_id)
            .ok_or_else(|| anyhow::anyhow!("renamed owner is missing from roster"))?;
        assert_eq!(WasmFixture::js(renamed.label())?.js_value(), "Work laptop");

        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn simple_member_mutations_preserve_the_approved_extension() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::approval_fixture().await?;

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
                    String::from(joiner.public_key()),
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
        assert_eq!(
            WasmFixture::js(extension_member.label())?.js_value(),
            "Browser extension"
        );
        assert!(
            WasmFixture::js(manager.list_vault_members())?
                .into_iter()
                .any(|member| member.auth_id() == owner_auth_id)
        );

        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn another_tab_can_deny_or_replace_a_staged_join() -> anyhow::Result<()> {
        let mut owner = NookVaultManager::approval_fixture().await?;
        let applicant = owner.signed_applicant().await?;
        let app_key = applicant.device_identity()?;
        let device_id = app_key.app_id();
        let mut other = owner.other_approval_tab().await?;
        let before = owner.vault.meta.clone();
        let heads = owner.event_log.heads.clone();
        let request = before
            .joins
            .get(device_id)
            .ok_or_else(|| anyhow::anyhow!("signed application is missing"))?;
        let staged = ApprovalSession::try_from(&mut owner)?
            .pending(device_id)
            .await?;

        WasmFixture::js(other.deny_join_request(applicant.device.id.clone()).await)?;
        let denied = other.approval_event_ids().await?;
        assert!(
            matches!(staged.commit().await, Err(NookError::Database(reason))
            if reason == "Vault changed before the event could commit.")
        );
        assert!(
            owner
                .approve_join_request(applicant.device.id.clone())
                .await
                .is_err()
        );
        assert_eq!(owner.approval_event_ids().await?, denied);

        let signer = other.ensure_signing_identity().await?;
        other
            .append_vault_operations(vec![VaultOperation::JoinRequested {
                device_id: device_id.clone(),
                encryption_public_key: app_key.public_key(),
                signing_public_key: (&signer).into(),
                label: MemberLabel::from("Replacement".to_owned()),
            }])
            .await?;
        let replaced = other.approval_event_ids().await?;
        let replacement = other
            .vault
            .meta
            .joins
            .get(device_id)
            .ok_or_else(|| anyhow::anyhow!("replacement application is missing"))?;
        assert_ne!(replacement.signing_public_key, request.signing_public_key);
        assert!(
            owner
                .approve_join_request(applicant.device.id.clone())
                .await
                .is_err()
        );
        assert_eq!(owner.approval_event_ids().await?, replaced);
        assert_eq!(owner.event_log.heads, heads);
        assert!(
            owner.vault.meta.eq(&before),
            "rejecting a replaced join request changed vault metadata"
        );
        WasmFixture::js(owner.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn only_the_first_extension_grant_commits_across_tabs() -> anyhow::Result<()> {
        let mut owner = NookVaultManager::approval_fixture().await?;
        let mut other = owner.other_approval_tab().await?;
        let before = owner.vault.meta.clone();
        let candidate = AppKey::generate()?;
        let extension = |signer: &SigningIdentity| JoinApproval::Extension {
            join: JoinRequest {
                device_id: candidate.app_id().clone(),
                public_key: candidate.public_key(),
                signing_public_key: signer.into(),
                requested_at: "2026-09-07T00:03:00Z".to_owned(),
            },
            label: MemberLabel::from("Extension".to_owned()),
        };
        let (late, _) = SigningIdentity::generate()?;
        let (first, _) = SigningIdentity::generate()?;
        let staged = ApprovalSession::try_from(&mut owner)?
            .stage(extension(&late))
            .await?;
        ApprovalSession::try_from(&mut other)?
            .stage(extension(&first))
            .await?
            .commit()
            .await?;
        let committed = other.approval_event_ids().await?;
        assert!(
            matches!(staged.commit().await, Err(NookError::Database(reason))
            if reason == "Vault changed before the event could commit.")
        );
        assert!(matches!(
            ApprovalSession::try_from(&mut owner)?
                .stage(extension(&late))
                .await,
            Err(NookError::MultiDevice(MultiDeviceError::InvalidMemberId))
        ));
        assert_eq!(owner.approval_event_ids().await?, committed);
        assert!(
            owner.vault.meta.eq(&before),
            "rejecting a stale grant changed vault metadata"
        );
        owner.apply_event_projection_to_session().await?;
        let installed = owner
            .vault
            .meta
            .enrolled_devices
            .get(candidate.app_id())
            .ok_or_else(|| anyhow::anyhow!("committed extension is missing"))?;
        assert_eq!(
            installed.signing_public_key,
            nook_core::DeviceSigningPublicKey::from(&first)
        );
        WasmFixture::js(owner.delete_local_browser_data().await)?;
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
        let (candidate_signer, _) = nook_core::SigningIdentity::generate()?;
        let request = nook_core::JoinRequestIssuance::with_signing_key(
            &candidate,
            "2026-09-07T00:01:00Z",
            &nook_core::DeviceSigningPublicKey::from(&candidate_signer),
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
