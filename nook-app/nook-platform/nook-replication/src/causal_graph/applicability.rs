//! Classify events by the presence of their entire ancestry.
use super::CausalGraph;
use std::collections::{BTreeMap, BTreeSet};

impl<Id: Ord, Policy> CausalGraph<Id, Policy> {
    #[must_use]
    pub fn applicable_ids(&self) -> Vec<&Id> {
        let pending = self.pending_events();
        self.parents
            .keys()
            .filter(|id| !self.quarantined.contains_key(*id) && !pending.contains(*id))
            .collect()
    }

    #[must_use]
    pub fn pending_ids(&self) -> Vec<&Id> {
        self.pending_events().into_iter().collect()
    }

    // Quarantine already covers descendants of rejected events and cycles.
    // Seed the traversal only with eligible events that lack a direct parent.
    fn pending_events(&self) -> BTreeSet<&Id> {
        let eligible = self
            .parents
            .iter()
            .filter(|(id, _)| !self.quarantined.contains_key(*id));
        let mut stack: Vec<_> = eligible
            .clone()
            .filter(|(_, parents)| {
                parents
                    .iter()
                    .any(|parent| !self.parents.contains_key(parent))
            })
            .map(|(id, _)| id)
            .collect();
        let [_, ..] = stack.as_slice() else {
            return BTreeSet::new();
        };

        let mut children = BTreeMap::<&Id, Vec<&Id>>::new();
        for (id, parents) in eligible {
            for parent in parents {
                children.entry(parent).or_default().push(id);
            }
        }

        let mut pending: BTreeSet<_> = stack.iter().copied().collect();
        while let Some(id) = stack.pop() {
            if let Some(direct_children) = children.get(id) {
                stack.extend(
                    direct_children
                        .iter()
                        .copied()
                        .filter(|child| pending.insert(*child)),
                );
            }
        }
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CausalGraph, CausalQuarantineReason, TestPolicy};
    use crate::{CausalEventInsertion, CausalQuarantine};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn bulk_classification_matches_individual_ancestry_queries(
            events in prop::collection::btree_map(0_u8..20, prop::collection::vec(0_u8..24, 0..4), 0..=20),
            rejected in prop::collection::btree_set(0_u8..24, 0..4),
        ) {
            let mut graph = CausalGraph::new();
            for (&id, parents) in &events {
                graph = graph.insert(CausalEventInsertion { id, parents: parents.clone() }).graph;
            }
            for id in rejected {
                graph = graph.quarantine(CausalQuarantine { id, reason: CausalQuarantineReason::Policy(TestPolicy::Rejected) });
            }
            let (applicable, pending): (Vec<&u8>, Vec<&u8>) = events.keys()
                .filter(|id| !graph.quarantined().contains_key(*id))
                .partition(|id| graph.ancestors_present(id));
            prop_assert_eq!(graph.applicable_ids(), applicable);
            prop_assert_eq!(graph.pending_ids(), pending);
        }
    }
}
