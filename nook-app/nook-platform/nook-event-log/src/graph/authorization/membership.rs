//! Membership self-enrollment authorization policy.
use super::{
    BTreeSet, DeviceSigningPublicKey, EventGraph, EventResult, SigningIdentity, VaultEvent,
    VaultOperation,
};
impl EventGraph {
    /// Allow an unauthorized actor to publish its own membership event when the
    /// operation's signing key matches the event actor.
    ///
    /// Policy:
    /// - `JoinRequested` — always allowed when self-signed (pending join).
    /// - `JoinApproved` — allowed only for Simple-vault self-enrolment by a
    ///   vault key holder, i.e. when causal ancestry has no sentinel
    ///   membership/share ops.
    /// - `SentinelParticipantEnrolled` — never self-signed; must be authorized.
    pub(super) fn is_self_signed_membership_event(&self, event: &VaultEvent) -> EventResult<bool> {
        if event.body.operations.is_empty() {
            return Ok(false);
        }
        let mut allows_join_requested = false;
        let mut allows_join_approved = false;
        for operation in &event.body.operations {
            match operation {
                VaultOperation::JoinRequested {
                    signing_public_key, ..
                } => {
                    if !Self::operation_is_self_signed(event, signing_public_key)? {
                        return Ok(false);
                    }
                    allows_join_requested = true;
                }
                VaultOperation::JoinApproved {
                    signing_public_key, ..
                } => {
                    if !Self::operation_is_self_signed(event, signing_public_key)? {
                        return Ok(false);
                    }
                    allows_join_approved = true;
                }
                VaultOperation::SentinelParticipantEnrolled { .. } => {
                    // Sentinel enrolment must be signed by an already-authorized actor.
                    return Ok(false);
                }
                _ => return Ok(false),
            }
        }
        if allows_join_approved && self.ancestry_has_sentinel_architecture_evidence(event) {
            return Ok(false);
        }
        Ok(allows_join_requested || allows_join_approved)
    }
    fn operation_is_self_signed(
        event: &VaultEvent,
        signing_public_key: &DeviceSigningPublicKey,
    ) -> EventResult<bool> {
        if signing_public_key.is_empty() {
            return Ok(false);
        }
        if &event.body.actor_signing_public_key != signing_public_key {
            return Ok(false);
        }
        let request_actor =
            SigningIdentity::actor_id_for_public_key_hex(signing_public_key.as_str())?;
        Ok(request_actor == event.body.actor_id)
    }
    /// True when causal ancestry proves Sentinel architecture and therefore
    /// disqualifies Simple-vault self-enrolment via `JoinApproved`.
    fn ancestry_has_sentinel_architecture_evidence(&self, event: &VaultEvent) -> bool {
        let mut visited = BTreeSet::new();
        let mut stack = event.body.parents.clone();
        while let Some(id) = stack.pop() {
            if !visited.insert(id.clone()) {
                continue;
            }
            let Some(parent) = self.events.get(&id) else {
                continue;
            };
            if parent
                .body
                .operations
                .iter()
                .any(VaultOperation::is_sentinel_architecture_evidence)
            {
                return true;
            }
            stack.extend(parent.body.parents.iter().cloned());
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::super::tests::{SelfApproval, signed_operation};
    use super::*;
    use crate::EventInsertStatus;
    use crate::event::SentinelShareIssuedPayload;
    use crate::keyring_control::test_fixtures::Installation;
    use crate::test_support::signing_key;
    use nook_auth2::{AgeArmoredCiphertext, AppId};
    #[test]
    fn simple_membership_requires_only_self_signed_membership_operations() -> anyhow::Result<()> {
        let joiner = Installation::new()?;
        let other = Installation::new()?;
        let graph = EventGraph::new();
        let parent = crate::EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        let join_request = signed_operation(
            vec![parent.clone()],
            joiner.keys("Phone").join_request(),
            &joiner.signer,
        )?;
        assert!(graph.is_self_signed_membership_event(&join_request)?);

        let mismatched_request = signed_operation(
            vec![parent.clone()],
            other.keys("Other").join_request(),
            &joiner.signer,
        )?;
        assert!(!graph.is_self_signed_membership_event(&mismatched_request)?);

        let join_approval = signed_operation(
            vec![parent],
            joiner.keys("Phone").join_approval()?,
            &joiner.signer,
        )?;
        assert!(graph.is_self_signed_membership_event(&join_approval)?);

        let mut mixed = join_request.clone();
        mixed.body.operations.push(VaultOperation::VaultCleared);
        mixed = VaultEvent::sign(mixed.body, &joiner.signer)?;
        assert!(!graph.is_self_signed_membership_event(&mixed)?);

        let mut empty = join_request;
        empty.body.operations.clear();
        empty = VaultEvent::sign(empty.body, &joiner.signer)?;
        assert!(!graph.is_self_signed_membership_event(&empty)?);
        Ok(())
    }

    #[test]
    fn self_signed_sentinel_participant_enrolled_is_quarantined() -> anyhow::Result<()> {
        let root_key = signing_key();
        let stranger = Installation::new()?;
        let mut graph = EventGraph::new();
        let genesis = VaultEvent::fixture_genesis(&root_key)?;
        let genesis_id = genesis.id()?;
        graph = graph.insert_fixture_event(genesis)?.graph;

        let enrol = signed_operation(
            vec![genesis_id],
            stranger.keys("phone").sentinel_enrolment(),
            &stranger.signer,
        )?;
        let enrol_id = enrol.id()?;
        let insertion = graph.insert_fixture_event(enrol)?;
        graph = insertion.graph;
        assert!(matches!(
            insertion.status,
            EventInsertStatus::Quarantined(_)
        ));
        assert!(graph.quarantined().contains_key(&enrol_id));
        Ok(())
    }
    #[test]
    fn self_signed_join_approved_after_sentinel_enrol_is_quarantined() -> anyhow::Result<()> {
        let root_key = signing_key();
        let joiner = Installation::new()?;
        let stranger = Installation::new()?;
        let mut graph = EventGraph::new();
        let genesis = VaultEvent::fixture_genesis(&root_key)?;
        let genesis_id = genesis.id()?;
        graph = graph.insert_fixture_event(genesis)?.graph;

        let sentinel_enrol = signed_operation(
            vec![genesis_id],
            joiner.keys("phone").sentinel_enrolment(),
            &root_key,
        )?;
        let sentinel_enrol_id = sentinel_enrol.id()?;
        graph = graph.insert_fixture_event(sentinel_enrol)?.graph;

        SelfApproval {
            parent: sentinel_enrol_id,
            stranger: &stranger,
        }
        .assert_quarantined(graph)?;
        Ok(())
    }
    #[test]
    fn self_signed_join_approved_after_sentinel_shares_is_quarantined() -> anyhow::Result<()> {
        let root_key = signing_key();
        let stranger = Installation::new()?;
        let mut graph = EventGraph::new();
        let genesis = VaultEvent::fixture_genesis(&root_key)?;
        let genesis_id = genesis.id()?;
        graph = graph.insert_fixture_event(genesis)?.graph;

        let shares = signed_operation(
            vec![genesis_id],
            VaultOperation::SentinelSharesIssued {
                shares: vec![SentinelShareIssuedPayload {
                    device_id: AppId::parse("0123456789abcdef")?,
                    version: crate::SentinelShareVersion::CURRENT,
                    threshold: 2.into(),
                    required_participants: 2.into(),
                    share_index: 1.into(),
                    ciphertext: AgeArmoredCiphertext::from_trusted("share-ct".to_owned()),
                }],
            },
            &root_key,
        )?;
        let shares_id = shares.id()?;
        graph = graph.insert_fixture_event(shares)?.graph;

        SelfApproval {
            parent: shares_id,
            stranger: &stranger,
        }
        .assert_quarantined(graph)?;
        Ok(())
    }
    #[test]
    fn self_signed_join_approved_after_sentinel_genesis_root_is_quarantined() -> anyhow::Result<()>
    {
        let owner = Installation::new()?;
        let stranger = Installation::new()?;
        let mut graph = EventGraph::new();

        // Sentinel-style root: genesis import that also records the owner's
        // SentinelParticipantEnrolled in the same empty-parent event (allowed via
        // parents.is_empty() short-circuit on actor auth).
        let mut sentinel_genesis = VaultEvent::fixture_genesis(&owner.signer)?;
        sentinel_genesis
            .body
            .operations
            .push(owner.keys("owner").sentinel_enrolment());
        sentinel_genesis = VaultEvent::sign(sentinel_genesis.body, &owner.signer)?;
        let sentinel_genesis_id = sentinel_genesis.id()?;
        let insertion = graph.insert_fixture_event(sentinel_genesis)?;
        graph = insertion.graph;
        assert_eq!(insertion.status, EventInsertStatus::Applied);

        SelfApproval {
            parent: sentinel_genesis_id,
            stranger: &stranger,
        }
        .assert_quarantined(graph)?;
        Ok(())
    }
}
