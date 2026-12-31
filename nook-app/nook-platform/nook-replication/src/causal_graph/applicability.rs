//! Classify events by the presence of their entire ancestry.
use super::{CausalGraph, CausalGraphError};
use std::collections::{BTreeMap, BTreeSet};
use std::mem;

/// A read-only snapshot of complete, non-quarantined ancestry. Borrowing
/// the graph keeps the index and the admission decision at one revision.
pub struct ApplicableHistory<'a, Id> {
    parents: BTreeMap<&'a Id, &'a [Id]>,
}

impl<'a, Id: Ord> ApplicableHistory<'a, Id> {
    pub fn ids(&self) -> impl Iterator<Item = &'a Id> + '_ {
        self.parents.keys().copied()
    }
}

impl<Id: Clone + Ord> ApplicableHistory<'_, Id> {
    /// Pending children do not hide their last applicable parent.
    #[must_use]
    pub fn heads(&self) -> Vec<Id> {
        let referenced = self
            .parents
            .values()
            .flat_map(|parents| parents.iter())
            .collect::<BTreeSet<_>>();
        self.ids()
            .filter(|id| !referenced.contains(id))
            .cloned()
            .collect()
    }

    /// Emit an entire ready layer in lexical order before visiting its
    /// children. A newly ready child never overtakes a sibling of its parent.
    pub fn topological_order(self) -> Result<Vec<Id>, CausalGraphError> {
        let count = self.parents.len();
        let mut ordered = Vec::with_capacity(count);
        let mut remaining = BTreeMap::new();
        let mut children = BTreeMap::<&Id, Vec<&Id>>::new();
        let mut ready = BTreeSet::new();
        for (id, parents) in self.parents {
            let [_, ..] = parents else {
                ready.insert(id);
                continue;
            };
            remaining.insert(id, parents.len());
            for parent in parents {
                children.entry(parent).or_default().push(id);
            }
        }
        while !ready.is_empty() {
            for id in mem::take(&mut ready) {
                ordered.push(id.clone());
                let Some(direct) = children.remove(id) else {
                    continue;
                };
                for child in direct {
                    let degree = remaining
                        .get_mut(child)
                        .ok_or(CausalGraphError::TopologicalSortStalled)?;
                    *degree = degree
                        .checked_sub(1)
                        .ok_or(CausalGraphError::TopologicalSortStalled)?;
                    if let 0 = *degree {
                        ready.insert(child);
                    }
                }
            }
        }
        (ordered.len() == count)
            .then_some(ordered)
            .ok_or(CausalGraphError::Cycle)
    }
}

impl<Id: Ord, Policy> CausalGraph<Id, Policy> {
    #[must_use]
    pub fn applicable_history(&self) -> ApplicableHistory<'_, Id> {
        let pending = self.pending_events();
        let parents = self
            .parents
            .iter()
            .filter(|(id, _)| !self.quarantined.contains_key(*id) && !pending.contains(*id))
            .map(|(id, parents)| (id, parents.as_slice()))
            .collect();
        ApplicableHistory { parents }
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
            prop_assert_eq!(graph.applicable_history().ids().collect::<Vec<_>>(), applicable);
            prop_assert_eq!(graph.pending_ids(), pending);
        }
    }
}
