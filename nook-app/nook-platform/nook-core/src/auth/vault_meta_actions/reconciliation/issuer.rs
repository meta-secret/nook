//! Only this module can construct the capability consumed by the transition.

use super::super::{ApprovedMember, VaultMetaGraphProjection};
use super::history::SignedHistory;
use super::{VaultReconciliation, VaultReconciliationCommit, VaultReconciliationRequest};
use crate::{
    AppId, AppKey, EventGraph, EventId, KeyringMemberKeys, KeyringVaultEventId, MemberLabelState,
    StoreId, VaultKeys,
};
use nook_auth2::{MultiDeviceError, MultiDeviceResult};
use std::collections::BTreeMap;

/// Evidence for a single directory transition, bound to the app that opened
/// both envelopes and to the graph from which those envelopes were selected.
pub struct VerifiedVaultReconciliation<'a> {
    history: SignedHistory<'a>,
    app_key: &'a AppKey,
    keys: VaultKeys,
    approved: BTreeMap<AppId, ApprovedMember>,
}

impl<'a> VerifiedVaultReconciliation<'a> {
    pub fn verify(
        request: VaultReconciliationRequest<'a>,
    ) -> MultiDeviceResult<VaultReconciliation<'a>> {
        let history = SignedHistory::verify(&request)?;
        let app_key = request.app_key;
        // One replay filters approvals against the signed roster and drops
        // revoked or checkpoint-omitted recipients from both maps.
        let replay = VaultMetaGraphProjection::new(request.graph).replay()?;
        for (id, approved) in &replay.active {
            approved.validate_recipient(id)?;
        }
        let Some(current) = replay.active.get(app_key.app_id()) else {
            return Ok(VaultReconciliation::LocalOnly);
        };
        match &current.member {
            member
                if member.public_key == app_key.public_key()
                    && member.auth_id == app_key.auth_id() => {}
            _ => return Err(MultiDeviceError::InvalidMemberId),
        }
        let envelopes = replay
            .state
            .auth
            .get(&current.member.auth_id)
            .ok_or(MultiDeviceError::AuthEnvelopeMissingKeys)?;
        let keys = VaultKeys {
            secrets_key: app_key.decrypt_envelope(&envelopes.secrets_key)?,
            members_key: app_key.decrypt_envelope(&envelopes.members_key)?,
        };
        let true = keys.secrets_key != keys.members_key else {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "Vault secrets and members require distinct keys.".to_owned(),
            ));
        };
        Ok(VaultReconciliation::Verified(Self {
            history,
            app_key,
            keys,
            approved: replay.active,
        }))
    }

    #[must_use]
    pub fn store_id(&self) -> &StoreId {
        self.history.store_id
    }

    pub fn validate_commit(&self, marker: VaultReconciliationCommit<'_>) -> MultiDeviceResult<()> {
        self.history.validate_commit(marker)
    }

    pub(super) fn key_epoch(&self) -> &EventId {
        self.history.key_epoch
    }

    pub(super) fn checkpoint(&self) -> &EventId {
        self.history.checkpoint
    }

    pub(super) fn graph(&self) -> &EventGraph {
        self.history.graph
    }

    pub(super) fn recorded_event(&self, id: &KeyringVaultEventId) -> Option<&EventId> {
        self.history.recorded_event(id)
    }

    pub(super) fn previous_epoch(&self) -> Option<&EventId> {
        self.history.previous_epoch
    }

    pub(super) fn approved(&self) -> &BTreeMap<AppId, ApprovedMember> {
        &self.approved
    }

    pub(super) fn app_key(&self) -> &AppKey {
        self.app_key
    }

    pub(super) fn keys(&self) -> &VaultKeys {
        &self.keys
    }
}

impl ApprovedMember {
    fn validate_recipient(&self, id: &AppId) -> MultiDeviceResult<()> {
        let member = &self.member;
        let valid = id == &member.device_id && member.public_key.auth_id()? == member.auth_id;
        let true = valid else {
            return Err(MultiDeviceError::InvalidMemberId);
        };
        let tuple = KeyringMemberKeys {
            app_id: id.clone(),
            encryption_public_key: member.public_key.clone(),
            signing_public_key: self.signing_public_key.clone(),
            label: match &member.label {
                MemberLabelState::Named(name) => name.clone(),
                MemberLabelState::Unnamed => String::new(),
            }
            .into(),
        };
        // Validates both the encryption key's app ID and the Ed25519 key.
        tuple
            .signing_actor()
            .map_err(|_| MultiDeviceError::InvalidMemberId)?;
        Ok(())
    }
}
