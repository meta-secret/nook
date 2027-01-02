//! One ephemeral Automerge document per forked lineage. The signed DAG supplies
//! observation heads. Automerge decides which concurrent assignments survive.
use super::{Change, Fork, Lineage, ProjectedSecretLifecycle, Resolution, VaultProjection};
use crate::{ConflictProjectionError, DocumentError, EventError, EventGraph, EventId, EventResult};
use automerge::{
    ActorId, Automerge, ChangeHash, PatchLog, ROOT, ReadDoc, transaction::Transactable,
};
use nook_auth2::{SecretId, Sha256Hex};
use std::collections::{BTreeMap, BTreeSet};

const VERSION: &str = "version";

#[derive(Default)]
pub(super) struct Register<'a> {
    document: Automerge,
    versions: BTreeMap<String, &'a SecretId>,
    writes: BTreeMap<&'a SecretId, Vec<(&'a EventId, ChangeHash)>>,
    pub(super) choices: Vec<&'a Resolution>,
}

struct Assignment<'a> {
    event: &'a EventId,
    id: &'a SecretId,
    heads: Vec<ChangeHash>,
}

impl<'a> Register<'a> {
    fn write(&mut self, assignment: Assignment<'a>) -> EventResult<()> {
        let Assignment { event, id, heads } = assignment;
        // The same signer may fork and one batch can advance two versions.
        // A distinct opaque scalar also prevents a repeated Keep from being
        // optimized away when the chosen secret ID has not changed.
        let writes = self.writes.entry(id).or_default();
        let ordinal = writes
            .iter()
            .rev()
            .take_while(|(prior, _)| *prior == event)
            .count();
        let token = Sha256Hex::from_bytes(
            format!("{}:{}:{ordinal}", event.as_str(), id.as_str()).as_bytes(),
        )
        .into_inner();
        self.document.set_actor(ActorId::from(token.as_bytes()));
        let mut txn = self
            .document
            .transaction_at(PatchLog::inactive(), &heads)
            .map_err(ConflictProjectionError::Transaction)?;
        txn.put(ROOT, VERSION, token.as_str())
            .map_err(DocumentError::from)
            .map_err(ConflictProjectionError::Write)?;
        let (hash, _) = txn.commit();
        writes.push((event, hash.ok_or(ConflictProjectionError::MissingChange)?));
        self.versions.insert(token, id);
        Ok(())
    }

    pub(super) fn read(&self) -> EventResult<BTreeSet<&'a SecretId>> {
        self.document
            .get_all(ROOT, VERSION)
            .map_err(DocumentError::from)
            .map_err(ConflictProjectionError::Read)?
            .into_iter()
            .map(|(value, _)| {
                value
                    .as_str()
                    .and_then(|key| self.versions.get(key))
                    .copied()
                    .ok_or(EventError::ConflictProjectionFailed(
                        ConflictProjectionError::UnknownVersion,
                    ))
            })
            .collect()
    }

    // Check eligibility against all writes this decision observed, including
    // outer choices that may already have rejected a nested branch. The
    // assignment itself may supersede only named members of this fork.
    fn choose(
        &mut self,
        decision: &'a Resolution,
        graph: &EventGraph,
        fork: &Fork<'_>,
    ) -> EventResult<()> {
        if !fork.branches.contains_key(&decision.chosen) {
            return Ok(());
        }
        let mut visible = Vec::new();
        let mut heads = Vec::new();
        for (id, writes) in &self.writes {
            for &(event, hash) in writes {
                if !graph.is_ancestor(event, &decision.event) {
                    continue;
                }
                visible.push(hash);
                if fork.branches.contains_key(id)
                    && (*id == &decision.chosen || decision.rejected.contains(id))
                {
                    heads.push(hash);
                }
            }
        }
        let eligible = self
            .document
            .get_all_at(ROOT, VERSION, &visible)
            .map_err(DocumentError::from)
            .map_err(ConflictProjectionError::Read)?
            .iter()
            .any(|(value, _)| {
                value
                    .as_str()
                    .and_then(|key| self.versions.get(key))
                    .copied()
                    == Some(&decision.chosen)
            });
        if eligible {
            self.write(Assignment {
                event: &decision.event,
                id: &decision.chosen,
                heads,
            })?;
            self.choices.push(decision);
        }
        Ok(())
    }
}

impl<'a> Lineage<'a> {
    pub(super) fn register(
        &self,
        graph: &EventGraph,
        projection: &VaultProjection,
    ) -> EventResult<Register<'a>> {
        let mut register = Register::default();
        for &change in &self.changes {
            match change {
                Change::Replace { event, from, to } => {
                    let heads = register
                        .writes
                        .get(from)
                        .into_iter()
                        .flatten()
                        .filter(|(prior, _)| graph.is_ancestor(prior, event))
                        .map(|(_, hash)| *hash)
                        .collect();
                    register.write(Assignment {
                        event,
                        id: to,
                        heads,
                    })?;
                }
                Change::Resolve(decision) => {
                    let Some(fork) = self.forks.get(&decision.old) else {
                        continue;
                    };
                    let Some(chosen) = projection.secrets.get(&decision.chosen) else {
                        continue;
                    };
                    if matches!(&chosen.lifecycle, ProjectedSecretLifecycle::Deleted { by } if graph.is_ancestor(by, &decision.event))
                    {
                        continue;
                    }
                    let observed = self
                        .history
                        .by_old
                        .get(&decision.old)
                        .into_iter()
                        .flatten()
                        .filter(|(event, _)| graph.is_ancestor(event, &decision.event))
                        .map(|(event, _)| event)
                        .collect::<Vec<_>>();
                    if !observed
                        .windows(2)
                        .any(|pair| matches!(pair, [a,b] if graph.are_concurrent(a,b)))
                    {
                        continue;
                    }
                    register.choose(decision, graph, fork)?;
                }
            }
        }
        Ok(register)
    }
}
