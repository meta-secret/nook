//! Vault member rename and revocation effects for an unlocked manager.

use super::NookVaultManager;
use super::event_log::EpochRevocation;
use crate::NookError;
use nook_core::{
    AuthKeyId, MemberLabel, MultiDeviceError, RenameVaultMemberRequest, ResolveMemberRosterRequest,
    RevokeVaultMemberRequest, VaultMember, VaultMetaState, VaultOperation, VaultType,
};
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
impl NookVaultManager {
    pub async fn rename_vault_member(
        &mut self,
        auth_id: String,
        label: String,
    ) -> Result<(), crate::NookRejection> {
        let records = self.stored_records_snapshot()?;
        let parsed_auth_id = AuthKeyId::parse(&auth_id)?;
        let members_key = &self.vault.crypto.keys()?.members_key;
        let member_records = VaultMember::rename_vault_member(RenameVaultMemberRequest {
            records: &records,
            members_key,
            auth_id: &parsed_auth_id,
            label: &label,
        })?;
        self.vault.meta.replace_member_records(&member_records)?;
        let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: &records,
            members_key,
        })?;
        let device_id = roster
            .iter()
            .find(|member| member.auth_id == parsed_auth_id)
            .map(|member| member.device_id.clone())
            .ok_or_else(|| {
                MultiDeviceError::InvalidDeviceIdentity(
                    nook_auth2::DeviceIdentityFailure::VaultMemberMissing,
                )
            })?;
        self.persist_vault_change(vec![VaultOperation::MemberRenamed {
            device_id,
            label: MemberLabel::from(label),
        }])
        .await?;
        Ok(())
    }

    pub async fn revoke_vault_member(
        &mut self,
        auth_id: String,
    ) -> Result<(), crate::NookRejection> {
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            return Err(MultiDeviceError::SentinelRevocationUnsupported.into());
        }
        let identity = self.device_identity()?;
        let parsed_auth_id = AuthKeyId::parse(&auth_id)?;
        let is_self = parsed_auth_id == identity.auth_id();
        let records = self.stored_records_snapshot()?;
        let members_key = &self.vault.crypto.keys()?.members_key;
        let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: &records,
            members_key,
        })?;
        let member_count = roster.len();
        let selected = roster
            .into_iter()
            .find(|member| member.auth_id == parsed_auth_id)
            .ok_or_else(|| {
                MultiDeviceError::InvalidDeviceIdentity(
                    nook_auth2::DeviceIdentityFailure::VaultMemberMissing,
                )
            })?;
        if is_self {
            let updated = VaultMember::revoke_vault_member(RevokeVaultMemberRequest {
                records: &records,
                members_key,
                auth_id: &parsed_auth_id,
            })?;
            let staged_meta = VaultMetaState::try_from(updated.as_slice())?;
            let live_meta = mem::replace(&mut self.vault.meta, staged_meta);
            if let Err(error) = self.persist_vault_change(Vec::new()).await {
                self.vault.meta = live_meta;
                return Err(error.into());
            }
            self.clear_vault_keys();
            return Ok(());
        }

        // Reject the last member before a multi-head merge can write anything.
        let 2.. = member_count else {
            return Err(MultiDeviceError::CannotRemoveLastAccess.into());
        };
        let revocation = EpochRevocation::Member(selected);
        self.ensure_event_log_ready().await?;
        // Leave live metadata intact. A causal merge can refresh it, so the
        // removal must be applied to the snapshot behind the signed parent.
        self.rotate_security_epoch_classified(revocation)
            .await
            .map_err(NookError::from)?;
        Ok(())
    }
}
