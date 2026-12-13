//! Causal replacement conflicts and the choices that settle them.

mod register;

use super::{ProjectedSecretLifecycle, SecretReplacementConflict, VaultProjection};
use crate::{EventGraph, EventId, EventResult};
use nook_auth2::SecretId;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct ReplacementHistory {
    // Checkpoints discard ciphertext. Keep only retired identifiers and
    // tombstones so an unrelated record cannot inherit an earlier fork.
    pub(super) retired: BTreeMap<SecretId, ProjectedSecretLifecycle>,
    pub(super) by_old: BTreeMap<SecretId, Vec<(EventId, SecretId)>>,
    pub(super) changes: Vec<Change>,
}

pub(super) enum Change {
    Replace {
        event: EventId,
        from: SecretId,
        to: SecretId,
    },
    Resolve(Resolution),
}

pub(super) struct Resolution {
    pub(super) event: EventId,
    pub(super) old: SecretId,
    pub(super) chosen: SecretId,
    pub(super) rejected: Vec<SecretId>,
}

// Track the direct branch each descendant belongs to. A fork is still open
// when multiple branches remain, but only their current tips are selectable.
struct Fork<'a> {
    branches: BTreeMap<&'a SecretId, &'a SecretId>,
}

// Nested forks share one register. Unrelated secrets never compete for
// values and do not pay for each other's observation clocks.
struct Lineage<'a> {
    history: &'a ReplacementHistory,
    forks: BTreeMap<&'a SecretId, Fork<'a>>,
    changes: Vec<&'a Change>,
}

impl ReplacementHistory {
    pub(super) fn require_available(&self, id: &SecretId) -> crate::EventResult<()> {
        if self.retired.contains_key(id) {
            return Err(crate::EventError::ConflictingSecretVersion);
        }
        Ok(())
    }

    fn forks(&self, graph: &EventGraph) -> BTreeMap<&SecretId, Fork<'_>> {
        let mut forks = BTreeMap::new();
        for (old, entries) in &self.by_old {
            // Entries are topologically ordered. If every adjacent pair is
            // ordered, transitivity rules out any concurrent pair.
            if !entries
                .windows(2)
                .any(|pair| matches!(pair, [(a, _), (b, _)] if graph.are_concurrent(a, b)))
            {
                continue;
            }
            let mut branches = BTreeMap::new();

            let mut stack: Vec<_> = entries.iter().map(|(_, id)| (id, id)).collect();
            while let Some((id, branch)) = stack.pop() {
                if let Some(_visited) = branches.insert(id, branch) {
                    continue;
                }
                if let Some(next) = self.by_old.get(id) {
                    stack.extend(next.iter().map(|(_, child)| (child, branch)));
                }
            }
            forks.insert(old, Fork { branches });
        }
        forks
    }

    pub(super) fn project(
        self,
        graph: &EventGraph,
        projection: &mut VaultProjection,
    ) -> EventResult<()> {
        let mut forks = self.forks(graph).into_iter().collect::<Vec<_>>();
        if forks.is_empty() {
            return Ok(());
        }
        // Every enclosing fork has strictly more members than its nested
        // forks. Assign outer owners first, independent of secret ID order.
        forks.sort_by_key(|(_, fork)| Reverse(fork.branches.len()));
        let mut owners = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for (old, fork) in forks {
            let owner = owners.get(old).copied().unwrap_or(old);
            owners.extend(fork.branches.keys().map(|&id| (id, owner)));
            let group = groups.entry(owner).or_insert_with(|| Lineage {
                history: &self,
                forks: BTreeMap::new(),
                changes: Vec::new(),
            });
            group.forks.insert(old, fork);
        }
        for change in &self.changes {
            let owner = match change {
                Change::Replace { to, .. } => owners.get(to).copied(),
                Change::Resolve(decision) => {
                    Some(owners.get(&decision.old).copied().unwrap_or(&decision.old))
                }
            };
            if let Some(group) = owner.and_then(|id| groups.get_mut(id)) {
                group.changes.push(change);
            }
        }
        for group in groups.into_values() {
            group.project(graph, projection)?;
        }
        Ok(())
    }
}

impl Lineage<'_> {
    fn project(&self, graph: &EventGraph, projection: &mut VaultProjection) -> EventResult<()> {
        let register = self.register(graph, projection)?;
        let survivors = register.read()?;
        for decision in &register.choices {
            let Some(fork) = self.forks.get(&decision.old) else {
                continue;
            };
            for id in &decision.rejected {
                if !survivors.contains(id)
                    && fork.branches.contains_key(id)
                    && let Some(version) = projection.secrets.get_mut(id)
                    && graph.is_ancestor(&version.created_by, &decision.event)
                    && matches!(version.lifecycle, ProjectedSecretLifecycle::Live)
                {
                    version.lifecycle = ProjectedSecretLifecycle::Deleted {
                        by: decision.event.clone(),
                    };
                }
            }
        }

        for (&old, fork) in &self.forks {
            let mut active = BTreeSet::new();
            let mut candidates = BTreeSet::new();
            for &id in &survivors {
                let Some(branch) = fork.branches.get(id) else {
                    continue;
                };
                let confirmed = |by: &EventId| {
                    register
                        .choices
                        .iter()
                        .any(|vote| &vote.old == old && graph.is_ancestor(by, &vote.event))
                };
                let Some(version) = projection.secrets.get_mut(id) else {
                    if let Some(ProjectedSecretLifecycle::Deleted { by }) =
                        self.history.retired.get(id)
                        && !confirmed(by)
                    {
                        active.insert(branch);
                    }
                    continue;
                };
                match &version.lifecycle {
                    ProjectedSecretLifecycle::Deleted { by }
                        if graph.is_ancestor(&version.created_by, by) =>
                    {
                        // A branch deletion is not a selection of its sibling.
                        // A subsequent explicit choice confirms the survivor.
                        if confirmed(by) {
                            continue;
                        }
                    }
                    ProjectedSecretLifecycle::Live | ProjectedSecretLifecycle::Deleted { .. } => {
                        candidates.insert((version.created_by.clone(), id.clone()));
                    }
                }
                active.insert(branch);
            }
            if active.len() > 1 && !candidates.is_empty() {
                projection.replacement_conflicts.insert(
                    old.clone(),
                    SecretReplacementConflict {
                        old_secret_id: old.clone(),
                        candidates,
                    },
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ProjectionFixtures as Fixture, ProjectionGraphInsert, STORE};
    use crate::test_support::signing_key;
    use crate::{EventGraph, EventId, VaultEvent, VaultOperation, VaultProjection};
    use ed25519_dalek::SigningKey;
    use nook_auth2::SecretId;
    use std::collections::BTreeSet;

    const ROOT: &str = "secret_original100";
    const LEFT: &str = "secret_newaaaaaaa0";
    const RIGHT: &str = "secret_newbbbbbbb0";
    const THIRD: &str = "secret_newccccccc0";
    const LEFT_TIP: &str = "secret_newddddddd0";
    const RIGHT_TIP: &str = "secret_neweeeeeee0";

    struct Fork {
        key: SigningKey,
        graph: EventGraph,
        base: EventId,
        left: VaultEvent,
        right: VaultEvent,
    }

    impl Fork {
        fn new() -> anyhow::Result<Self> {
            let key = signing_key();
            let genesis = Fixture::genesis(EventGraph::new(), &key)?;
            let event = Fixture::secret_created(vec![genesis.event_id], ROOT, &key)?;
            let base = event.id()?;
            Ok(Self {
                graph: Fixture::insert(ProjectionGraphInsert {
                    graph: genesis.graph,
                    event,
                })?,
                left: Fixture::replacement_event(&key, &base, LEFT)?,
                right: Fixture::replacement_event(&key, &base, RIGHT)?,
                key,
                base,
            })
        }

        fn resolve(&self, chosen: &str) -> anyhow::Result<VaultEvent> {
            let rejected = match chosen {
                LEFT => RIGHT,
                RIGHT => LEFT,
                _ => anyhow::bail!("expected one side of this fork"),
            };
            Ok(Fixture::signed_operation(
                &self.key,
                vec![self.left.id()?, self.right.id()?],
                VaultOperation::SecretConflictResolved {
                    old_id: Fixture::sid(ROOT),
                    chosen_secret_id: Fixture::sid(chosen),
                    rejected_secret_ids: vec![Fixture::sid(rejected)],
                },
            )?)
        }

        fn project(&self, later: &[VaultEvent]) -> anyhow::Result<VaultProjection> {
            let events = [&self.left, &self.right].into_iter().chain(later);
            let mut forward = self.graph.clone();
            let mut reverse = self.graph.clone();
            for event in events.clone() {
                forward = Fixture::insert(ProjectionGraphInsert {
                    graph: forward,
                    event: event.clone(),
                })?;
            }
            for event in events.rev() {
                reverse = Fixture::insert(ProjectionGraphInsert {
                    graph: reverse,
                    event: event.clone(),
                })?;
            }
            assert!(forward.quarantined().is_empty());
            assert!(reverse.quarantined().is_empty());
            let result = VaultProjection::from_graph(&forward, STORE)?;
            assert_eq!(result, VaultProjection::from_graph(&reverse, STORE)?);
            let live = result.live_secrets(&forward);
            for conflict in result.replacement_conflicts.values() {
                for (_, id) in &conflict.candidates {
                    assert!(live.contains_key(id.as_str()));
                }
            }
            Ok(result)
        }

        fn candidates(&self, later: &[VaultEvent]) -> anyhow::Result<BTreeSet<SecretId>> {
            let projection = self.project(later)?;
            let conflict = projection
                .replacement_conflicts
                .get(&Fixture::sid(ROOT))
                .ok_or_else(|| anyhow::anyhow!("the divergent edits must remain visible"))?;
            Ok(conflict
                .candidates
                .iter()
                .map(|(_, id)| id.clone())
                .collect())
        }
    }

    #[test]
    fn resolution_cannot_dismiss_an_unobserved_third_edit() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let third = Fixture::replacement_event(&fork.key, &fork.base, THIRD)?;
        let decision = fork.resolve(LEFT)?;
        assert_eq!(
            fork.candidates(&[third, decision])?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(THIRD)])
        );
        Ok(())
    }

    #[test]
    fn concurrent_opposite_choices_remain_resolvable() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let left = fork.resolve(LEFT)?;
        let right = fork.resolve(RIGHT)?;
        assert_eq!(
            fork.candidates(&[left.clone(), right.clone()])?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(RIGHT)])
        );
        let final_choice = Fixture::signed_operation(
            &fork.key,
            vec![left.id()?, right.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(LEFT),
                rejected_secret_ids: vec![Fixture::sid(RIGHT)],
            },
        )?;
        let resolved = fork.project(&[left, right, final_choice])?;
        assert!(resolved.replacement_conflicts.is_empty());
        assert!(
            resolved
                .secrets
                .get(&Fixture::sid(LEFT))
                .is_some_and(|entry| matches!(
                    entry.lifecycle,
                    crate::ProjectedSecretLifecycle::Live
                ))
        );
        Ok(())
    }

    struct Edit<'a> {
        parent: &'a VaultEvent,
        from: &'a str,
        to: &'a str,
        timestamp: &'a str,
    }

    impl Edit<'_> {
        fn sign(self, key: &SigningKey) -> anyhow::Result<VaultEvent> {
            let mut body = Fixture::replacement_event(key, &self.parent.id()?, self.to)?.body;
            let [VaultOperation::SecretReplaced { old_id, .. }] = body.operations.as_mut_slice()
            else {
                anyhow::bail!("expected a replacement");
            };
            *old_id = Fixture::sid(self.from);
            body.created_at = Fixture::ts(self.timestamp);
            Ok(VaultEvent::sign(body, key)?)
        }
    }

    #[test]
    fn continued_branches_offer_live_tips_even_with_skewed_clocks() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let left = Edit {
            parent: &fork.left,
            from: LEFT,
            to: LEFT_TIP,
            timestamp: "2030-01-01T00:00:00Z",
        }
        .sign(&fork.key)?;
        let right = Edit {
            parent: &fork.right,
            from: RIGHT,
            to: RIGHT_TIP,
            timestamp: "2020-01-01T00:00:00Z",
        }
        .sign(&fork.key)?;
        assert_eq!(
            fork.candidates(&[left.clone(), right.clone()])?,
            BTreeSet::from([Fixture::sid(LEFT_TIP), Fixture::sid(RIGHT_TIP)])
        );
        let choice = Fixture::signed_operation(
            &fork.key,
            vec![left.id()?, right.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(LEFT_TIP),
                rejected_secret_ids: vec![Fixture::sid(RIGHT_TIP)],
            },
        )?;
        let resolved = fork.project(&[left, right, choice])?;
        assert!(resolved.replacement_conflicts.is_empty());
        assert!(
            resolved
                .secrets
                .get(&Fixture::sid(RIGHT_TIP))
                .is_some_and(|entry| matches!(
                    entry.lifecycle,
                    crate::ProjectedSecretLifecycle::Deleted { .. }
                ))
        );
        Ok(())
    }

    #[test]
    fn one_batch_advancing_both_branches_preserves_both_tips() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let mut batch = Edit {
            parent: &fork.left,
            from: LEFT,
            to: LEFT_TIP,
            timestamp: "2030-01-01T00:00:00Z",
        }
        .sign(&fork.key)?
        .body;
        let other = Edit {
            parent: &fork.right,
            from: RIGHT,
            to: RIGHT_TIP,
            timestamp: "2020-01-01T00:00:00Z",
        }
        .sign(&fork.key)?;
        batch.parents.push(fork.right.id()?);
        batch.operations.extend(other.body.operations);
        let both = VaultEvent::sign(batch, &fork.key)?;
        assert_eq!(
            fork.candidates(&[both])?,
            BTreeSet::from([Fixture::sid(LEFT_TIP), Fixture::sid(RIGHT_TIP)])
        );
        Ok(())
    }

    #[test]
    fn a_hidden_outer_branch_cannot_validate_a_vote_on_a_nested_fork() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let edit = |to| {
            Edit {
                parent: &fork.left,
                from: LEFT,
                to,
                timestamp: "2030-01-01T00:00:00Z",
            }
            .sign(&fork.key)
        };
        let first = edit(LEFT_TIP)?;
        let second = edit(RIGHT_TIP)?;
        let forged = Fixture::signed_operation(
            &fork.key,
            vec![first.id()?, second.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(LEFT_TIP),
                rejected_secret_ids: vec![Fixture::sid(RIGHT_TIP)],
            },
        )?;
        let events = [first, second, forged];
        assert_eq!(
            fork.candidates(&events)?,
            BTreeSet::from([
                Fixture::sid(LEFT_TIP),
                Fixture::sid(RIGHT_TIP),
                Fixture::sid(RIGHT)
            ])
        );
        let result = fork.project(&events)?;
        assert_eq!(
            result
                .replacement_conflicts
                .get(&Fixture::sid(LEFT))
                .map(|fork| fork.candidates.len()),
            Some(2)
        );
        Ok(())
    }

    #[test]
    fn exact_reimport_cannot_resurrect_the_replaced_original() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let repeated =
            Fixture::secret_created(vec![fork.left.id()?, fork.right.id()?], ROOT, &fork.key)?;
        let result = fork.project(&[repeated])?;
        assert!(matches!(
            result
                .secrets
                .get(&Fixture::sid(ROOT))
                .map(|entry| &entry.lifecycle),
            Some(crate::ProjectedSecretLifecycle::Deleted { .. })
        ));
        Ok(())
    }

    #[test]
    fn replaying_rejected_replacement_bytes_cannot_create_a_new_contender() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let keep = fork.resolve(LEFT)?;
        let mut replay = fork.right.body.clone();
        replay.parents = vec![keep.id()?];
        let projected = fork.project(&[keep, VaultEvent::sign(replay, &fork.key)?])?;
        assert!(projected.replacement_conflicts.is_empty());
        assert!(matches!(
            projected
                .secrets
                .get(&Fixture::sid(RIGHT))
                .map(|version| &version.lifecycle),
            Some(crate::ProjectedSecretLifecycle::Deleted { .. })
        ));
        Ok(())
    }

    #[test]
    fn confirming_a_survivor_twice_keeps_its_context_against_a_later_fork() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let first = fork.resolve(LEFT)?;
        let confirm = Fixture::signed_operation(
            &fork.key,
            vec![first.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(LEFT),
                rejected_secret_ids: vec![],
            },
        )?;
        let late = Fixture::replacement_event(&fork.key, &fork.base, THIRD)?;
        assert_eq!(
            fork.candidates(&[first, confirm, late])?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(THIRD)])
        );
        Ok(())
    }

    #[test]
    fn an_outer_choice_also_settles_the_rejected_nested_fork() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let edit = |to| {
            Edit {
                parent: &fork.left,
                from: LEFT,
                to,
                timestamp: "2030-01-01T00:00:00Z",
            }
            .sign(&fork.key)
        };
        let first = edit(LEFT_TIP)?;
        let second = edit(RIGHT_TIP)?;
        let outer = Fixture::signed_operation(
            &fork.key,
            vec![first.id()?, second.id()?, fork.right.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(RIGHT),
                rejected_secret_ids: vec![Fixture::sid(LEFT_TIP), Fixture::sid(RIGHT_TIP)],
            },
        )?;
        let stale = Fixture::signed_operation(
            &fork.key,
            vec![outer.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(LEFT),
                chosen_secret_id: Fixture::sid(LEFT_TIP),
                rejected_secret_ids: vec![Fixture::sid(RIGHT_TIP)],
            },
        )?;
        let resolved = fork.project(&[first, second, outer, stale])?;
        assert!(resolved.replacement_conflicts.is_empty());
        assert!(matches!(
            resolved
                .secrets
                .get(&Fixture::sid(LEFT_TIP))
                .map(|version| &version.lifecycle),
            Some(crate::ProjectedSecretLifecycle::Deleted { .. })
        ));
        Ok(())
    }

    #[test]
    fn agreeing_choices_coalesce_and_do_not_reopen_a_conflict() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let left = fork.resolve(LEFT)?;
        let mut later_clock = left.body.clone();
        later_clock.created_at = Fixture::ts("2040-01-01T00:00:00Z");
        let second = VaultEvent::sign(later_clock, &fork.key)?;
        assert_ne!(left.id()?, second.id()?);
        let result = fork.project(&[left, second])?;
        assert!(result.replacement_conflicts.is_empty());
        assert!(
            result
                .secrets
                .get(&Fixture::sid(LEFT))
                .is_some_and(|entry| matches!(
                    entry.lifecycle,
                    crate::ProjectedSecretLifecycle::Live
                ))
        );
        Ok(())
    }

    #[test]
    fn an_edit_unseen_by_a_rejection_survives_and_keeps_its_lineage() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let right = Edit {
            parent: &fork.right,
            from: RIGHT,
            to: RIGHT_TIP,
            timestamp: "2020-01-01T00:00:00Z",
        }
        .sign(&fork.key)?;
        let decision = fork.resolve(LEFT)?;
        let later = [decision, right.clone()];
        assert_eq!(
            fork.candidates(&later)?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(RIGHT_TIP)])
        );
        assert_eq!(
            fork.project(&later)?
                .secrets
                .get(&Fixture::sid(RIGHT))
                .map(|record| &record.lifecycle),
            Some(&crate::ProjectedSecretLifecycle::Deleted { by: right.id()? })
        );
        Ok(())
    }

    #[test]
    fn branch_deletion_requires_confirmation_but_cannot_be_reversed_by_a_choice()
    -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let deleted = Fixture::signed_operation(
            &fork.key,
            vec![fork.right.id()?],
            VaultOperation::SecretDeleted {
                secret_id: Fixture::sid(RIGHT),
            },
        )?;
        let mut stale = fork.resolve(RIGHT)?.body;
        stale.parents = vec![deleted.id()?, fork.left.id()?];
        let invalid = VaultEvent::sign(stale, &fork.key)?;
        assert_eq!(
            fork.candidates(&[deleted.clone(), invalid.clone()])?,
            BTreeSet::from([Fixture::sid(LEFT)])
        );
        let confirm = Fixture::signed_operation(
            &fork.key,
            vec![invalid.id()?],
            VaultOperation::SecretConflictResolved {
                old_id: Fixture::sid(ROOT),
                chosen_secret_id: Fixture::sid(LEFT),
                rejected_secret_ids: vec![],
            },
        )?;
        assert!(
            fork.project(&[deleted, invalid, confirm])?
                .replacement_conflicts
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn a_resolution_can_neither_choose_nor_reject_an_unrelated_record() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let unrelated = Fixture::secret_created(vec![fork.base.clone()], THIRD, &fork.key)?;
        let decide = |chosen: &str, rejected: &str| -> anyhow::Result<VaultEvent> {
            Ok(Fixture::signed_operation(
                &fork.key,
                vec![fork.left.id()?, fork.right.id()?, unrelated.id()?],
                VaultOperation::SecretConflictResolved {
                    old_id: Fixture::sid(ROOT),
                    chosen_secret_id: Fixture::sid(chosen),
                    rejected_secret_ids: vec![Fixture::sid(rejected)],
                },
            )?)
        };
        let events = [
            unrelated.clone(),
            decide(THIRD, LEFT)?,
            decide(LEFT, THIRD)?,
        ];
        assert_eq!(
            fork.candidates(&events)?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(RIGHT)])
        );
        assert!(
            fork.project(&events)?
                .secrets
                .get(&Fixture::sid(THIRD))
                .is_some_and(|entry| matches!(
                    entry.lifecycle,
                    crate::ProjectedSecretLifecycle::Live
                ))
        );
        Ok(())
    }

    #[test]
    fn different_encrypted_versions_cannot_share_one_replacement_id() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let mut body = fork.right.body.clone();
        let [VaultOperation::SecretReplaced { new_secret, .. }] = body.operations.as_mut_slice()
        else {
            anyhow::bail!("expected replacement");
        };
        new_secret.id = Fixture::sid(LEFT);
        let collision = VaultEvent::sign(body, &fork.key)?;
        let Err(error) = fork.project(&[collision]) else {
            anyhow::bail!("expected a version collision");
        };
        assert!(matches!(
            error.downcast_ref::<crate::EventError>(),
            Some(crate::EventError::ConflictingSecretVersion)
        ));
        Ok(())
    }

    impl Fork {
        fn rotate(
            &self,
            heads: Vec<EventId>,
            branches: &[&VaultEvent],
        ) -> anyhow::Result<[VaultEvent; 2]> {
            let fork = self;
            let revoke = Fixture::signed_operation(
                &fork.key,
                heads,
                VaultOperation::DeviceRevoked {
                    device_id: nook_auth2::AppId::parse("fedcba9876543210")?,
                },
            )?;
            let mut secrets = Vec::new();
            for branch in branches {
                let [VaultOperation::SecretReplaced { new_secret, .. }] =
                    branch.body.operations.as_slice()
                else {
                    anyhow::bail!("expected a replacement");
                };
                let mut reencrypted = new_secret.clone();
                reencrypted.ciphertext =
                    nook_auth2::OpaqueCiphertext::from_trusted("new epoch".to_owned());
                secrets.push(reencrypted);
            }
            let mut body = revoke.body.clone();
            body.parents = vec![revoke.id()?];
            body.key_epoch = revoke.id()?;
            body.operations = vec![VaultOperation::EpochCheckpoint {
                secrets,
                vault_name: crate::EpochVaultName::Unnamed,
                members_checkpoint_hash: Fixture::genesis_source_hash(),
                rotated_meta_records: crate::EpochMetadataState::from(Vec::new()),
            }];
            let checkpoint = VaultEvent::sign(body, &fork.key)?;
            Ok([revoke, checkpoint])
        }
    }

    #[test]
    fn a_dropped_branch_id_cannot_be_reused_as_an_unrelated_record() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let resolution = fork.resolve(LEFT)?;
        let [revoke, checkpoint] = fork.rotate(vec![resolution.id()?], &[&fork.left])?;
        let mut recreated = Fixture::secret_created(vec![checkpoint.id()?], RIGHT, &fork.key)?.body;
        recreated.key_epoch = revoke.id()?;
        let reused = VaultEvent::sign(recreated, &fork.key)?;
        let Err(error) = fork.project(&[resolution, revoke, checkpoint, reused]) else {
            anyhow::bail!("retired branch id reused");
        };
        assert!(matches!(
            error.downcast_ref::<crate::EventError>(),
            Some(crate::EventError::ConflictingSecretVersion)
        ));
        Ok(())
    }

    #[test]
    fn a_checkpoint_cannot_confirm_a_deleted_branch_on_the_users_behalf() -> anyhow::Result<()> {
        let fork = Fork::new()?;
        let deletion = Fixture::signed_operation(
            &fork.key,
            vec![fork.right.id()?],
            VaultOperation::SecretDeleted {
                secret_id: Fixture::sid(RIGHT),
            },
        )?;
        let [revoke, checkpoint] =
            fork.rotate(vec![fork.left.id()?, deletion.id()?], &[&fork.left])?;
        assert_eq!(
            fork.candidates(&[deletion, revoke, checkpoint])?,
            BTreeSet::from([Fixture::sid(LEFT)])
        );
        Ok(())
    }

    #[test]
    fn a_rotation_keeps_both_reencrypted_candidates_but_not_the_old_payload() -> anyhow::Result<()>
    {
        let fork = Fork::new()?;
        let events = fork.rotate(
            vec![fork.left.id()?, fork.right.id()?],
            &[&fork.left, &fork.right],
        )?;
        assert_eq!(
            fork.candidates(&events)?,
            BTreeSet::from([Fixture::sid(LEFT), Fixture::sid(RIGHT)])
        );
        let result = fork.project(&events)?;
        assert!(!result.secrets.contains_key(&Fixture::sid(ROOT)));
        assert!(
            result
                .secrets
                .values()
                .all(|entry| entry.record.value.as_str() == "new epoch")
        );
        Ok(())
    }
}
