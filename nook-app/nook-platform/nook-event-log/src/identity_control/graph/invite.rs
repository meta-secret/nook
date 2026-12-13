//! Check issuance, proofs and competing claims against the causal history.

use super::{IdentityControlLog, IdentityRejection};
use crate::EventId;
use crate::identity_control::wire::{
    IdentityControlOperation, IdentityEvent, IdentityInvite, IdentityInviteProof,
};
use nook_auth2::{AppId, IdentityInviteId};

impl IdentityControlLog {
    /// The invite a member issued in `parents`' causal history.
    fn issued_invite(
        &self,
        parents: &[EventId],
        invite_id: &IdentityInviteId,
    ) -> Option<&IdentityInvite> {
        self.ancestry(parents)
            .iter()
            .filter_map(|ancestor| self.events.get(ancestor))
            .flat_map(|event| event.body.operations.iter())
            .find_map(|operation| match operation {
                IdentityControlOperation::MemberInvited { invite }
                    if &invite.invite_id == invite_id =>
                {
                    Some(invite)
                }
                _ => None,
            })
    }

    /// The invite a member issued in this log's applicable history.
    #[must_use]
    pub fn issued_invite_now(&self, invite_id: &IdentityInviteId) -> Option<&IdentityInvite> {
        self.issued_invite(&self.applicable_heads(), invite_id)
    }

    /// The installation that redeemed the invite in the applicable signed history.
    #[must_use]
    pub fn invite_claimant(&self, invite_id: &IdentityInviteId) -> Option<&AppId> {
        self.causal
            .applicable_ids()
            .into_iter()
            .filter_map(|id| self.events.get(id)?.invite_join())
            .find_map(|(joined, member, _)| (joined == invite_id).then_some(&member.app_id))
    }

    /// An invite join stands when its invite was issued before it and the
    /// invite key proves the joiner's keys.
    fn invite_join_holds(&self, event: &IdentityEvent) -> bool {
        let Some((invite_id, member, signature)) = event.invite_join() else {
            return false;
        };
        self.issued_invite(&event.body.parents, invite_id)
            .is_some_and(|invite| {
                IdentityInviteProof {
                    identity_id: &self.identity_id,
                    invite_id,
                    member,
                }
                .verify(invite, signature)
                .is_ok()
            })
    }

    /// Why an invite join is refused: no issued invite, a failed proof, or
    /// an invite another join already used. Of several joins on one invite,
    /// the lowest event id wins, so every replica keeps the same one.
    pub(super) fn validate_invite_join(
        &self,
        id: &EventId,
        event: &IdentityEvent,
    ) -> Result<(), IdentityRejection> {
        let Some((invite_id, _, _)) = event.invite_join() else {
            return Ok(());
        };
        if !self.invite_join_holds(event) {
            return Err(IdentityRejection::InvalidInvite(invite_id.clone()));
        }
        let used_first = self.events.iter().any(|(other_id, other)| {
            other_id < id
                && other
                    .invite_join()
                    .is_some_and(|(other_invite, _, _)| other_invite == invite_id)
                && self.invite_join_holds(other)
        });
        if used_first {
            return Err(IdentityRejection::InviteUsed(invite_id.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::identity_control::test_fixtures::*;

    #[test]
    fn an_invite_holder_joins_with_its_vault_keys_and_no_approval() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = fixture.register_vault(&keys, &store_id)?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        assert!(fixture.log.issued_invite_now(&invite_id).is_some());
        assert_eq!(fixture.log.invite_claimant(&invite_id), None);

        assert_eq!(fixture.state()?.device_members().count(), 1);
        let joiner = Installation::new()?;
        let vaults = [OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &epoch,
            keys: &keys,
        }];
        let join = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &invite_id,
                invite_key: &invite_key,
                vaults: &vaults,
            },
        )?;
        let inserted = fixture.log.clone().insert(join.clone())?;
        assert_eq!(inserted.status, IdentityEventInsertStatus::Applied);
        assert_eq!(
            IdentityControlState::project(&inserted.log)?
                .device_members()
                .count(),
            2
        );
        // Replaying the same signed claim on refresh must not add another device.
        fixture.log = inserted.log.insert(join)?.log;

        let state = fixture.state()?;
        assert_eq!(
            fixture.log.invite_claimant(&invite_id),
            Some(joiner.app.app_id())
        );
        assert!(state.member(joiner.app.app_id()).is_some());
        assert!(state.pending_joins.is_empty());
        assert_eq!(state.device_members().count(), 2);
        let Some(vault) = state.vault(&store_id) else {
            anyhow::bail!("the vault stays registered");
        };
        let IdentityVaultDekLookup::Granted(dek) = vault.current_dek_for(joiner.app.app_id())
        else {
            anyhow::bail!("the joiner holds the vault's current DEK");
        };
        assert_eq!(
            joiner
                .app
                .decrypt_envelope(&dek.secrets_key_ciphertext)?
                .as_str(),
            keys.secrets_key.as_str()
        );
        // Now a member, the joiner may act on the identity.
        let (_, status) = fixture.append(&joiner, vec![rename(joiner.app.app_id(), "Phone 2")])?;
        assert_eq!(status, IdentityEventInsertStatus::Applied);
        let revoke = fixture.state()?.revocation_operation(joiner.app.app_id())?;
        fixture.append(&fixture.founder(), vec![revoke])?;
        assert_eq!(fixture.state()?.device_members().count(), 1);
        Ok(())
    }

    #[test]
    fn a_join_needs_an_invite_a_member_issued_and_its_key() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let joiner = Installation::new()?;

        // No invite was issued for this id.
        let unissued = IdentityInviteId::generate()?;
        let stray_key = signing_key();
        let join = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &unissued,
                invite_key: &stray_key,
                vaults: &[],
            },
        )?;
        let inserted = fixture.log.clone().insert(join)?;
        assert!(matches!(
            inserted.status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));

        // The invite exists, but the proof is made with another key.
        let (invite_id, _) = fixture.issue_invite()?;
        let forged = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &invite_id,
                invite_key: &stray_key,
                vaults: &[],
            },
        )?;
        let inserted = fixture.log.clone().insert(forged)?;
        assert!(matches!(
            inserted.status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert!(
            IdentityControlState::project(&inserted.log)?
                .member(joiner.app.app_id())
                .is_none()
        );

        // An outsider cannot issue an invite and then use it.
        let outsider = Installation::new()?;
        let outsider_invite = IdentityInviteId::generate()?;
        let outsider_key = signing_key();
        let expires_at = IsoTimestamp::from_trusted("2026-10-13T00:00:00Z".to_owned());
        let (_, status) = fixture.append(
            &outsider,
            vec![
                IdentityInviteIssue {
                    invite_id: &outsider_invite,
                    invite_key: &outsider_key,
                    expires_at: &expires_at,
                }
                .operation(),
            ],
        )?;
        assert!(matches!(
            status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert!(fixture.log.issued_invite_now(&outsider_invite).is_none());
        Ok(())
    }

    #[test]
    fn an_invite_join_is_signed_by_the_member_it_adds() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        let joiner = Installation::new()?;
        let impostor = Installation::new()?;
        let operation = IdentityInviteJoin {
            identity_id: &fixture.identity_id,
            invite_id: &invite_id,
            invite_key: &invite_key,
            member: &joiner.keys("Phone"),
            vaults: &[],
        }
        .operation()?;
        let event = fixture
            .log
            .build_append(vec![operation], &impostor.signing(&fixture.at))?;
        assert!(fixture.log.clone().insert(event).is_err());
        Ok(())
    }

    #[test]
    fn an_invite_admits_one_device_in_any_delivery_order() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        let first = Installation::new()?;
        let second = Installation::new()?;
        let join = InviteJoinFixture {
            invite_id: &invite_id,
            invite_key: &invite_key,
            vaults: &[],
        };
        // Both joins build on the same heads: concurrent uses of one invite.
        let one = fixture.invite_join_event(&first, &join)?;
        let other = fixture.invite_join_event(&second, &join)?;
        let base = fixture.log.clone();
        let forward = base
            .clone()
            .insert(one.clone())?
            .log
            .insert(other.clone())?
            .log;
        let backward = base.insert(other)?.log.insert(one)?.log;
        let forward_state = IdentityControlState::project(&forward)?;
        assert_eq!(forward_state, IdentityControlState::project(&backward)?);
        let admitted = [first.app.app_id(), second.app.app_id()]
            .into_iter()
            .filter(|app_id| forward_state.member(app_id).is_some())
            .collect::<Vec<_>>();
        assert_eq!(admitted.len(), 1);
        for log in [&forward, &backward] {
            assert_eq!(log.invite_claimant(&invite_id).as_slice(), admitted);
        }
        Ok(())
    }
}
