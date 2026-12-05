//! Two devices write past a shared prefix without learning each other's next event.
use super::tests::{ProjectionFixtures as Fixture, ProjectionGraphInsert, STORE};
use super::{EventGraph, EventResult, VaultOperation, VaultProjection};
use crate::VaultEvent;
use crate::test_support::{public_key, signing_key};
use ed25519_dalek::SigningKey;
use nook_auth2::{AgeArmoredCiphertext, DeviceId, DevicePublicKey, MemberLabel};

struct Fork {
    laptop: SigningKey,
    phone: SigningKey,
    prefix: EventGraph,
    writes: [VaultEvent; 4],
}

impl Fork {
    fn create(phone_clock: &str) -> EventResult<Self> {
        let laptop = signing_key();
        let phone = signing_key();
        let genesis = Fixture::genesis(EventGraph::new(), &laptop)?;
        let approval = Fixture::signed_operation(
            &laptop,
            vec![genesis.event_id],
            VaultOperation::JoinApproved {
                device_id: DeviceId::parse("0123456789abcdef")?,
                encryption_public_key: DevicePublicKey::from_trusted("age-pub".to_owned()),
                signing_public_key: public_key(&phone),
                label: MemberLabel::from_trusted("phone".to_owned()),
                secrets_key_ciphertext: AgeArmoredCiphertext::from_trusted("secret-key".to_owned()),
                members_key_ciphertext: AgeArmoredCiphertext::from_trusted(
                    "members-key".to_owned(),
                ),
            },
        )?;
        let common = Fixture::secret_created(vec![approval.id()?], "secret_original1", &laptop)?;
        let d = Fixture::secret_created(vec![common.id()?], "secret_laptop001", &laptop)?;
        let e = Self::retime(
            Fixture::secret_created(vec![common.id()?], "secret_phone0001", &phone)?,
            &phone,
            phone_clock,
        )?;
        let fa = Fixture::replacement_event(&laptop, &d.id()?, "secret_newaaaaaaa")?;
        let fb = Self::retime(
            Fixture::replacement_event(&phone, &e.id()?, "secret_newbbbbbbb")?,
            &phone,
            phone_clock,
        )?;
        let mut prefix = genesis.graph;
        for event in [approval, common] {
            prefix = Fixture::insert(ProjectionGraphInsert {
                graph: prefix,
                event,
            })?;
        }
        Ok(Self {
            laptop,
            phone,
            prefix,
            writes: [d, e, fa, fb],
        })
    }

    fn retime(event: VaultEvent, key: &SigningKey, clock: &str) -> EventResult<VaultEvent> {
        let mut body = event.body;
        body.created_at = Fixture::ts(clock);
        VaultEvent::sign(body, key)
    }

    fn receive(&self, events: &[&VaultEvent]) -> EventResult<EventGraph> {
        let mut graph = self.prefix.clone();
        for event in events {
            graph = Fixture::insert(ProjectionGraphInsert {
                graph,
                event: (*event).clone(),
            })?;
        }
        Ok(graph)
    }

    fn check(&self) -> anyhow::Result<()> {
        let [d, e, fa, fb] = &self.writes;
        let left = self.receive(&[d, fa])?;
        let right = self.receive(&[e, fb])?;
        let delayed = self.receive(&[fb, fa])?;
        assert_eq!(delayed.pending_events().len(), 2);
        let joined = left.clone().union(&right);
        let mut heads = vec![fa.id()?, fb.id()?];
        heads.sort();
        assert!(joined.are_concurrent(&fa.id()?, &fb.id()?));
        let expected = VaultProjection::from_graph(&joined, STORE)?;
        assert_eq!(expected.live_secrets(&joined).len(), 4);
        let conflict = expected
            .replacement_conflicts
            .get(&Fixture::sid("secret_original1"))
            .ok_or_else(|| anyhow::anyhow!("both edits must require resolution"))?;
        assert_eq!(conflict.candidates.len(), 2);
        assert!(
            conflict
                .candidates
                .contains(&(fa.id()?, Fixture::sid("secret_newaaaaaaa")))
        );
        assert!(
            conflict
                .candidates
                .contains(&(fb.id()?, Fixture::sid("secret_newbbbbbbb")))
        );
        let verify = |graph: EventGraph| -> EventResult<()> {
            assert!(graph.pending_events().is_empty());
            assert!(graph.quarantined().is_empty());
            assert_eq!(graph.heads(), heads);
            assert_eq!(VaultProjection::from_graph(&graph, STORE)?, expected);
            Ok(())
        };
        verify(right.clone().union(&left))?;
        verify(joined.clone().union(&joined).union(&self.prefix))?;
        let first = self.receive(&[d])?;
        let second = self.receive(&[e])?;
        verify(first.clone().union(&second).union(&delayed))?;
        verify(first.union(&second.union(&delayed)))?;
        for a in &self.writes {
            for b in self.writes.iter().filter(|b| *b != a) {
                for c in self.writes.iter().filter(|c| *c != a && *c != b) {
                    for last in self.writes.iter().filter(|v| *v != a && *v != b && *v != c) {
                        verify(self.receive(&[a, b, c, last, a])?)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[test]
fn stale_prefix_preserves_both_edits_in_every_delivery_order() -> anyhow::Result<()> {
    for clock in [
        "2020-01-01T00:00:00Z",
        "2026-06-28T00:00:00Z",
        "2035-01-01T00:00:00Z",
    ] {
        Fork::create(clock)?.check()?;
    }
    Ok(())
}

#[test]
fn independently_signed_successors_commit_to_both_heads_without_resolving_the_password()
-> anyhow::Result<()> {
    let fork = Fork::create("2020-01-01T00:00:00Z")?;
    let [d, e, fa, fb] = &fork.writes;
    let a = fork.receive(&[d, fa, fb, e])?;
    let b = fork.receive(&[e, fb, fa, d])?;
    assert_eq!(a.heads(), b.heads());
    assert_eq!(a.heads().len(), 2);
    // Ordinary writes acknowledge the same past independently. Neither
    // writer may silently choose a password just by covering both tips.
    let first = Fixture::secret_created(a.heads(), "secret_after0001", &fork.laptop)?;
    let second = Fixture::secret_created(b.heads(), "secret_after0002", &fork.phone)?;
    let mut forged = first.clone();
    forged.body.parents.truncate(1);
    assert_eq!(forged.body.parents.len(), 1);
    assert!(forged.validate_actor_signature().is_err());
    let left = Fixture::insert(ProjectionGraphInsert {
        graph: a,
        event: first,
    })?;
    let right = Fixture::insert(ProjectionGraphInsert {
        graph: b,
        event: second,
    })?;
    let ab = left.clone().union(&right);
    let ba = right.union(&left);
    assert_eq!(ab.heads(), ba.heads());
    assert_eq!(ab.heads().len(), 2);
    let joined = VaultProjection::from_graph(&ab, STORE)?;
    assert_eq!(joined, VaultProjection::from_graph(&ba, STORE)?);
    assert_eq!(joined.live_secrets(&ab).len(), 6);
    assert_eq!(joined.replacement_conflicts.len(), 1);
    Ok(())
}
