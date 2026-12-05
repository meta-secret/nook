//! The signed DAG supplies observation contexts. MVReg owns concurrent values
//! and causal supersession. Neither clocks nor register internals are persisted.
use super::{
    Change, Fork, ProjectedSecretLifecycle, ReplacementHistory, Resolution, VaultProjection,
};
use crate::{EventGraph, EventId};
use crdts::{CmRDT, CvRDT, MVReg, VClock};
use nook_auth2::SecretId;
use std::collections::{BTreeMap, BTreeSet};

// Two offline writers can share signing material. A batch can also edit two
// branches at once, so a signer or even an event alone is not a unique dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Writer<'a> {
    Version(&'a EventId, &'a SecretId),
    Choice(&'a EventId, &'a SecretId),
}

type Values<'a> = MVReg<&'a SecretId, Writer<'a>>;
struct Write<'a> {
    event: &'a EventId,
    value: Values<'a>,
}

#[derive(Default)]
pub(super) struct Register<'a> {
    values: Values<'a>,
    writes: BTreeMap<&'a SecretId, Vec<Write<'a>>>,
    pub(super) choices: Vec<&'a Resolution>,
}

impl<'a> Register<'a> {
    fn write(&mut self, writer: Writer<'a>, observed: VClock<Writer<'a>>) {
        let (event, id) = match writer {
            Writer::Version(event, id) | Writer::Choice(event, id) => (event, id),
        };
        let mut value = Values::new();
        let mut read = value.read_ctx();
        read.add_clock = observed;
        value.apply(value.write(id, read.derive_add_ctx(writer)));
        self.values.merge(value.clone());
        self.writes
            .entry(id)
            .or_default()
            .push(Write { event, value });
    }

    pub(super) fn read(&self) -> BTreeSet<&'a SecretId> {
        self.values.read().val.into_iter().collect()
    }

    // Reconstruct the register as this signed decision saw it. Merging the
    // current replay state here would let the decision erase unseen edits.
    fn choose(&mut self, decision: &'a Resolution, graph: &EventGraph, fork: &Fork<'_>) {
        let mut visible = Values::new();
        let mut context = VClock::new();
        for (id, writes) in &self.writes {
            if !fork.branches.contains_key(id) {
                continue;
            }
            for write in writes {
                if !graph.is_ancestor(write.event, &decision.event) {
                    continue;
                }
                visible.merge(write.value.clone());
                if *id == &decision.chosen || decision.rejected.contains(id) {
                    context.merge(write.value.read_ctx().add_clock);
                }
            }
        }
        if visible.read().val.contains(&&decision.chosen) {
            self.write(Writer::Choice(&decision.event, &decision.chosen), context);
            self.choices.push(decision);
        }
    }
}

impl ReplacementHistory {
    pub(super) fn register<'a>(
        &'a self,
        graph: &EventGraph,
        forks: &BTreeMap<&SecretId, Fork<'a>>,
        projection: &VaultProjection,
    ) -> Register<'a> {
        let members = forks
            .values()
            .flat_map(|fork| fork.branches.keys().copied())
            .collect::<BTreeSet<_>>();
        let mut register = Register::default();
        for change in &self.changes {
            match change {
                Change::Replace { event, from, to } => {
                    if !members.contains(to) {
                        continue;
                    }
                    let mut context = VClock::new();
                    // A replacement advances only its referenced version,
                    // including any observed choice that retained it.
                    for write in register.writes.get(from).into_iter().flatten() {
                        if graph.is_ancestor(write.event, event) {
                            context.merge(write.value.read_ctx().add_clock);
                        }
                    }
                    register.write(Writer::Version(event, to), context);
                }
                Change::Resolve(decision) => {
                    let Some(fork) = forks.get(&decision.old) else {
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
                    register.choose(decision, graph, fork);
                }
            }
        }
        register
    }
}
