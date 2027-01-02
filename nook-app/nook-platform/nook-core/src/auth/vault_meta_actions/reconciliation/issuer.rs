//! Only this module can construct the capability consumed by the transition.

use super::super::{ApprovedMember, VaultMetaGraphProjection};
use super::history::SignedHistory;
use super::{VaultReconciliation, VaultReconciliationCommit, VaultReconciliationRequest};
use crate::{
    AppId, AppKey, EventGraph, EventId, KeyringMemberKeys, KeyringVaultEventId, MemberLabelState,
    StoreId, VaultHistoryError, VaultKeys, VaultResult,
};
use nook_auth2::MultiDeviceError;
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
    /// Check the signing epoch before merging heads or starting a rotation.
    /// Callers must independently authorize the signer against this graph.
    pub fn validate_signing_epoch(graph: &EventGraph, expected: &EventId) -> VaultResult<()> {
        SignedHistory::verify_epochs(graph, expected).map(|_| ())
    }

    pub fn verify(request: VaultReconciliationRequest<'a>) -> VaultResult<VaultReconciliation<'a>> {
        let history = SignedHistory::verify(&request)?;
        let app_key = request.app_key;
        // One replay filters approvals against the signed roster and drops
        // revoked or checkpoint-omitted recipients from both maps.
        let replay = VaultMetaGraphProjection::from(request.graph).replay()?;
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
            _ => return Err(MultiDeviceError::InvalidMemberId.into()),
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
        keys.secrets_key
            .require_distinct(&keys.members_key)
            .map_err(MultiDeviceError::from)?;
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

    pub fn validate_commit(&self, marker: VaultReconciliationCommit<'_>) -> VaultResult<()> {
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
    fn validate_recipient(&self, id: &AppId) -> VaultResult<()> {
        let member = &self.member;
        let valid = id == &member.device_id && member.public_key.auth_id()? == member.auth_id;
        let true = valid else {
            return Err(MultiDeviceError::InvalidMemberId.into());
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
            .map_err(VaultHistoryError::SigningActor)?;
        Ok(())
    }
}

#[cfg(test)]
mod signing_tests {
    use super::super::fixtures_test::SignedVault;
    use super::VerifiedVaultReconciliation;
    use crate::EventInsertStatus;

    #[test]
    fn signing_tracks_genesis_and_each_committed_rotation() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let validate = VerifiedVaultReconciliation::validate_signing_epoch;
        validate(&vault.graph, &vault.key_epoch)?;
        assert!(validate(&vault.graph, &vault.checkpoint).is_err());
        for _ in 0..2 {
            let stale = vault.key_epoch.clone();
            vault.rotate()?;
            vault.advance_checkpoint()?;
            assert!(validate(&vault.graph, &stale).is_err());
            validate(&vault.graph, &vault.key_epoch)?;
        }
        Ok(())
    }

    #[test]
    fn a_neutral_concurrent_head_cannot_restore_a_stale_signing_epoch() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let stale = vault.key_epoch.clone();
        let neutral = vault.sign(vault.graph.heads(), vec![])?;
        vault.rotate()?;
        assert_eq!(vault.insert(neutral)?, EventInsertStatus::Applied);
        assert_eq!(vault.graph.heads().len(), 2);
        let validate = VerifiedVaultReconciliation::validate_signing_epoch;
        assert!(validate(&vault.graph, &stale).is_err());
        validate(&vault.graph, &vault.key_epoch)?;
        Ok(())
    }
}
