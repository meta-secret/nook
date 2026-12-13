//! Causal event DAG: parent validation, ancestry, heads, and pending events.

mod authorization;
mod roster;
use crate::canonical::EventId;
use crate::event::VaultEvent;
use crate::{EventCount, EventError, EventResult};
use nook_replication::{
    CausalEventInsertion, CausalGraph, CausalGraphError, CausalInsertStatus, CausalQuarantine,
    CausalQuarantineReason, EventParents,
};
pub use roster::{VaultAuthorizedRoster, VaultRosterMember};
use std::collections::{BTreeMap, BTreeSet};

/// Why an event is not yet applicable to projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventPendingReason {
    MissingParents(Vec<EventId>),
}

pub type EventQuarantineReason = CausalQuarantineReason<VaultRejection>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultRejection {
    #[error("Event actor {0} was not authorized in causal history")]
    UnauthorizedActor(nook_auth2::AuthKeyId),
    #[error("Invalid security epoch checkpoint: {0}")]
    InvalidCheckpoint(crate::EpochCheckpointIssue),
    #[error("Same event id with different canonical bytes")]
    ConflictingBytes,
    #[error("hash mismatch at event path")]
    HashMismatch,
}

/// Validation outcome when inserting into the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventInsertStatus {
    Applied,
    Pending(EventPendingReason),
    Quarantined(EventQuarantineReason),
    Duplicate,
}

pub struct EventGraphInsert<'a> {
    pub event: VaultEvent,
    pub expected_store_id: &'a str,
}
#[derive(Debug)]
pub struct EventGraphInsertion {
    pub graph: EventGraph,
    pub status: EventInsertStatus,
}
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct EventGraphRejection {
    pub graph: EventGraph,
    #[source]
    pub cause: EventError,
}
impl EventGraphRejection {
    #[must_use]
    pub fn into_cause(self) -> EventError {
        self.cause
    }
}
enum EventGraphAdmission {
    Duplicate,
    Conflict(EventId),
    Insert(EventId),
}

/// Vault architecture implied by immutable operation history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventGraphVaultArchitecture {
    Simple,
    Sentinel,
}

/// Immutable event set with causal metadata.
#[derive(Debug, Clone, Default)]
pub struct EventGraph {
    events: BTreeMap<EventId, VaultEvent>,
    causal: CausalGraph<EventId, VaultRejection>,
}

/// Both identity and vault graphs populate their causal index from verified,
/// signed envelopes. Inspect every advertised edge once, including on warm
/// devices where an omitted parent might happen to exist in local storage.
pub(crate) struct ManifestClosure<'a, Policy>(pub(crate) &'a CausalGraph<EventId, Policy>);

impl<Policy: Clone + std::fmt::Display> ManifestClosure<'_, Policy> {
    pub(crate) fn validate(&self, ids: &BTreeSet<EventId>) -> EventResult<()> {
        let mut roots = 0;
        for id in ids {
            let EventParents::Known(parents) = self.0.parents(id) else {
                return Err(EventError::IncompleteEventManifest);
            };
            if self.0.quarantined().contains_key(id)
                || parents.iter().any(|parent| !ids.contains(parent))
            {
                return Err(EventError::IncompleteEventManifest);
            }
            if parents.is_empty() {
                roots += 1;
            }
        }
        if roots != 1 {
            return Err(EventError::IncompleteEventManifest);
        }
        Ok(())
    }
}

/// Complete accepted history with one unambiguous genesis root.
#[derive(Clone, Copy)]
pub enum EventGraphReplacementEvidence<'a> {
    Unavailable,
    GenesisOnly(&'a VaultEvent),
    Established(&'a VaultEvent),
}
/// A graph lookup reports membership independently from event payload contents.
#[derive(Debug, Clone, Copy)]
pub enum EventLookup<'a> {
    UnknownEvent,
    Recorded(&'a VaultEvent),
}

impl EventGraph {
    /// Require one admitted, parent-closed history within the advertised IDs.
    pub fn validate_manifest(&self, ids: &BTreeSet<EventId>) -> EventResult<()> {
        ManifestClosure(&self.causal).validate(ids)?;
        self.validate_manifest_epochs(ids)
    }

    #[must_use]
    pub fn replacement_evidence(&self) -> EventGraphReplacementEvidence<'_> {
        if self.is_empty() || !self.pending_events().is_empty() || !self.quarantined().is_empty() {
            return EventGraphReplacementEvidence::Unavailable;
        }
        let mut roots = self
            .events
            .values()
            .filter(|event| event.body.parents.is_empty());
        let Some(root) = roots.next() else {
            return EventGraphReplacementEvidence::Unavailable;
        };
        if roots.next().is_some() {
            return EventGraphReplacementEvidence::Unavailable;
        }
        if self.len() == EventCount::SINGLE_EVENT {
            EventGraphReplacementEvidence::GenesisOnly(root)
        } else {
            EventGraphReplacementEvidence::Established(root)
        }
    }
}

impl EventGraph {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> EventCount {
        self.causal.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.causal.is_empty()
    }

    #[must_use]
    pub fn contains(&self, id: &EventId) -> bool {
        self.causal.contains(id)
    }

    #[must_use]
    pub fn get(&self, id: &EventId) -> EventLookup<'_> {
        match self.events.get(id) {
            Some(event) => EventLookup::Recorded(event),
            None => EventLookup::UnknownEvent,
        }
    }

    pub fn events(&self) -> impl Iterator<Item = (&EventId, &VaultEvent)> {
        self.events.iter()
    }

    /// Classify architecture from every event operation, including non-applied history.
    #[must_use]
    pub fn classify_vault_architecture(&self) -> EventGraphVaultArchitecture {
        if self.events.values().any(|event| {
            event
                .body
                .operations
                .iter()
                .any(crate::VaultOperation::is_sentinel_architecture_evidence)
        }) {
            EventGraphVaultArchitecture::Sentinel
        } else {
            EventGraphVaultArchitecture::Simple
        }
    }

    #[must_use]
    pub fn quarantined(&self) -> &BTreeMap<EventId, EventQuarantineReason> {
        self.causal.quarantined()
    }

    /// Insert an event after envelope and current-schema signature validation.
    #[allow(clippy::result_large_err)]
    pub fn insert(
        mut self,
        request: EventGraphInsert<'_>,
    ) -> Result<EventGraphInsertion, EventGraphRejection> {
        let EventGraphInsert {
            event,
            expected_store_id,
        } = request;
        let admission: EventResult<EventGraphAdmission> = (|| {
            let event_id = event.validate_envelope(&crate::StoreId::parse(expected_store_id)?)?;
            if let Some(existing) = self.events.get(&event_id) {
                if existing.body.to_canonical_bytes()? == event.body.to_canonical_bytes()? {
                    return Ok(EventGraphAdmission::Duplicate);
                }
                return Ok(EventGraphAdmission::Conflict(event_id));
            }
            Ok(EventGraphAdmission::Insert(event_id))
        })();
        let event_id = match admission {
            Err(cause) => return Err(EventGraphRejection { graph: self, cause }),
            Ok(EventGraphAdmission::Duplicate) => {
                return Ok(EventGraphInsertion {
                    graph: self,
                    status: EventInsertStatus::Duplicate,
                });
            }
            Ok(EventGraphAdmission::Conflict(event_id)) => {
                self.causal = self.causal.quarantine(CausalQuarantine {
                    id: event_id,
                    reason: EventQuarantineReason::Policy(VaultRejection::ConflictingBytes),
                });
                return Ok(EventGraphInsertion {
                    graph: self,
                    status: EventInsertStatus::Quarantined(EventQuarantineReason::Policy(
                        VaultRejection::HashMismatch,
                    )),
                });
            }
            Ok(EventGraphAdmission::Insert(event_id)) => event_id,
        };
        let parents = event.body.parents.clone();
        self.events.insert(event_id.clone(), event);
        let inserted = self.causal.insert(CausalEventInsertion {
            id: event_id.clone(),
            parents,
        });
        self.causal = inserted.graph;
        self = self.quarantine_rejected_applicable_events()?;
        let status = if let Some(reason) = self.causal.quarantined().get(&event_id) {
            EventInsertStatus::Quarantined(reason.clone())
        } else {
            match inserted.status {
                CausalInsertStatus::Applied => EventInsertStatus::Applied,
                CausalInsertStatus::Pending { missing_parents } => {
                    EventInsertStatus::Pending(EventPendingReason::MissingParents(missing_parents))
                }
                CausalInsertStatus::Quarantined { reason } => {
                    EventInsertStatus::Quarantined(reason)
                }
                CausalInsertStatus::Duplicate => EventInsertStatus::Duplicate,
                CausalInsertStatus::Conflict => EventInsertStatus::Quarantined(
                    "Conflicting causal parent sets for the same event id".to_owned(),
                ),
            }
        };
        Ok(EventGraphInsertion {
            graph: self,
            status,
        })
    }

    /// Events whose parents are all present (ready for projection).
    #[must_use]
    pub fn applicable_events(&self) -> Vec<&VaultEvent> {
        self.causal
            .applicable_ids()
            .into_iter()
            .filter_map(|id| self.events.get(id))
            .collect()
    }

    #[must_use]
    pub fn pending_events(&self) -> Vec<(&EventId, &VaultEvent)> {
        self.causal
            .pending_ids()
            .into_iter()
            .filter_map(|id| self.events.get_key_value(id))
            .collect()
    }

    /// Maximal events — no other event lists them as a parent.
    #[must_use]
    pub fn heads(&self) -> Vec<EventId> {
        self.causal.heads()
    }

    #[must_use]
    pub fn is_ancestor(&self, ancestor: &EventId, descendant: &EventId) -> bool {
        self.causal.is_ancestor(ancestor, descendant)
    }

    #[must_use]
    pub fn are_concurrent(&self, left: &EventId, right: &EventId) -> bool {
        self.causal.are_concurrent(left, right)
    }

    /// Deterministic topological order — ties broken by event id lexicographic order.
    pub fn topological_order(&self) -> EventResult<Vec<EventId>> {
        self.validate_authorizations()?;
        self.causal
            .topological_order()
            .map_err(|error| match error {
                CausalGraphError::Cycle => EventError::GraphCycle,
                CausalGraphError::TopologicalSortStalled => EventError::TopologicalSortStalled,
            })
    }

    /// Validate all applicable events against actors authorized in their causal
    /// past. Pending events wait until all parents are present.
    pub fn validate_authorizations(&self) -> EventResult<()> {
        let applicable = self.applicable_events();
        if applicable
            .iter()
            .filter(|event| event.body.parents.is_empty())
            .count()
            > 1
        {
            return Err(EventError::MultipleGenesisRoots);
        }
        for event in applicable {
            self.validate_epoch_checkpoint_structure(event)?;
            self.validate_event_actor_authorized(event)?;
        }
        Ok(())
    }

    /// Union of events from two graphs (commutative, associative, idempotent).
    #[must_use]
    pub fn union(self, other: &Self) -> Self {
        let mut merged = self;
        for (id, event) in &other.events {
            if merged.events.contains_key(id) {
                continue;
            }
            merged.events.insert(id.clone(), event.clone());
        }
        merged.causal = merged.causal.union(&other.causal);
        merged
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EventResult;
    use crate::event::{VaultEvent, VaultEventBody, VaultEventSchemaVersion, VaultOperation};
    use crate::test_support::{ChildSecret, actor, public_key, signing_key, store};
    use ed25519_dalek::SigningKey;
    use nook_auth2::{IsoTimestamp, Sha256Hex};

    fn signed_operation(
        parents: Vec<EventId>,
        key_epoch: EventId,
        operation: VaultOperation,
        signing_key: &SigningKey,
    ) -> EventResult<VaultEvent> {
        VaultEvent::sign(
            VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                store_id: store()?,
                actor_id: actor(signing_key)?,
                actor_signing_public_key: public_key(signing_key),
                parents,
                created_at: IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
                key_epoch,
                operations: vec![operation],
            },
            signing_key,
        )
    }

    #[test]
    fn a_manifest_must_include_every_signed_parent_even_when_already_local() -> anyhow::Result<()> {
        let key = signing_key();
        let root = VaultEvent::fixture_genesis(&key)?;
        let middle = ChildSecret {
            parents: vec![root.id()?],
            secret_id: "secret_child00001",
        }
        .sign(&key)?;
        let tip = ChildSecret {
            parents: vec![middle.id()?, root.id()?],
            secret_id: "secret_child00002",
        }
        .sign(&key)?;
        let complete = BTreeSet::from([root.id()?, middle.id()?, tip.id()?]);
        let missing_middle = BTreeSet::from([root.id()?, tip.id()?]);
        let prefix = BTreeSet::from([root.id()?]);
        let graph = EventGraph::new()
            .insert_fixture_event(tip)?
            .graph
            .insert_fixture_event(root)?
            .graph;
        assert!(graph.validate_manifest(&complete).is_err());
        assert!(graph.validate_manifest(&missing_middle).is_err());
        let graph = graph.insert_fixture_event(middle)?.graph;
        graph.validate_manifest(&complete)?;
        graph.validate_manifest(&prefix)?;
        assert!(graph.validate_manifest(&missing_middle).is_err());
        assert!(graph.validate_manifest(&BTreeSet::new()).is_err());
        Ok(())
    }

    #[test]
    fn union_is_commutative_on_ids() -> anyhow::Result<()> {
        let key = signing_key();
        let genesis = VaultEvent::fixture_genesis(&key)?;
        let child = ChildSecret {
            parents: vec![genesis.id()?],
            secret_id: "secret_child00001",
        }
        .sign(&key)?;

        let mut left = EventGraph::new();
        left = left.insert_fixture_event(genesis.clone())?.graph;
        let mut right = EventGraph::new();
        right = right.insert_fixture_event(child.clone())?.graph;
        right = right.insert_fixture_event(genesis.clone())?.graph;

        let mut only_left = EventGraph::new();
        only_left = only_left.insert_fixture_event(genesis)?.graph;
        only_left = only_left.insert_fixture_event(child)?.graph;

        assert_eq!(left.union(&right).len(), only_left.len());
        assert_eq!(right.union(&only_left).len(), only_left.len());
        Ok(())
    }

    #[test]
    fn concurrent_events_are_detected() -> anyhow::Result<()> {
        let key = signing_key();

        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&key)?)?
            .graph;
        let head = graph
            .heads()
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("genesis insert must establish a graph head"))?;
        let a = ChildSecret {
            parents: vec![head.clone()],
            secret_id: "secret_concurrenta",
        }
        .sign(&key)?;
        let b = ChildSecret {
            parents: vec![head],
            secret_id: "secret_concurrentb",
        }
        .sign(&key)?;
        let a_id = a.id()?;
        let b_id = b.id()?;
        graph = graph.insert_fixture_event(a)?.graph;
        graph = graph.insert_fixture_event(b)?.graph;
        assert!(graph.are_concurrent(&a_id, &b_id));
        assert_eq!(graph.heads().len(), 2);
        Ok(())
    }

    #[test]
    fn pending_events_until_parent_arrives() -> EventResult<()> {
        let key = signing_key();

        let genesis = VaultEvent::fixture_genesis(&key)?;
        let genesis_id = genesis.id()?;

        let child = ChildSecret {
            parents: vec![genesis_id.clone()],
            secret_id: "secret_pending001",
        }
        .sign(&key)?;

        let mut graph = EventGraph::new();
        let insertion = graph.insert_fixture_event(child)?;
        graph = insertion.graph;
        let status = insertion.status;
        assert!(matches!(status, EventInsertStatus::Pending(_)));
        assert_eq!(graph.pending_events().len(), 1);

        graph = graph.insert_fixture_event(genesis)?.graph;
        assert!(graph.pending_events().is_empty());
        Ok(())
    }

    #[test]
    fn duplicate_insert_returns_duplicate_status() -> anyhow::Result<()> {
        let key = signing_key();

        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&key)?)?
            .graph;
        let head = graph
            .heads()
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("genesis insert must establish a graph head"))?;
        let child = ChildSecret {
            parents: vec![head],
            secret_id: "secret_duplicate01",
        }
        .sign(&key)?;
        let insertion = graph.insert_fixture_event(child.clone())?;
        graph = insertion.graph;
        assert_eq!(insertion.status, EventInsertStatus::Applied);
        let insertion = graph.insert_fixture_event(child)?;
        assert_eq!(insertion.status, EventInsertStatus::Duplicate);
        Ok(())
    }

    #[test]
    fn is_ancestor_is_transitive() -> anyhow::Result<()> {
        let key = signing_key();

        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&key)?)?
            .graph;
        let head = graph
            .heads()
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("genesis insert must establish a graph head"))?;
        let child = ChildSecret {
            parents: vec![head.clone()],
            secret_id: "secret_child00001",
        }
        .sign(&key)?;
        let child_id = child.id()?;
        graph = graph.insert_fixture_event(child)?.graph;

        let grandchild = ChildSecret {
            parents: vec![child_id.clone()],
            secret_id: "secret_grandchild1",
        }
        .sign(&key)?;
        let grandchild_id = grandchild.id()?;
        graph = graph.insert_fixture_event(grandchild)?.graph;

        assert!(graph.is_ancestor(&head, &grandchild_id));
        assert!(!graph.is_ancestor(&grandchild_id, &head));
        Ok(())
    }

    #[test]
    fn join_event_collapses_multiple_heads() -> anyhow::Result<()> {
        let key = signing_key();

        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&key)?)?
            .graph;
        let head = graph
            .heads()
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("genesis insert must establish a graph head"))?;
        let a = ChildSecret {
            parents: vec![head.clone()],
            secret_id: "secret_concurrenta",
        }
        .sign(&key)?;
        let b = ChildSecret {
            parents: vec![head],
            secret_id: "secret_concurrentb",
        }
        .sign(&key)?;
        let a_id = a.id()?;
        let b_id = b.id()?;
        graph = graph.insert_fixture_event(a)?.graph;
        graph = graph.insert_fixture_event(b)?.graph;
        assert_eq!(graph.heads().len(), 2);

        let join = ChildSecret {
            parents: vec![a_id, b_id],
            secret_id: "secret_joinmerge1",
        }
        .sign(&key)?;
        graph = graph.insert_fixture_event(join)?.graph;
        assert_eq!(graph.heads().len(), 1);
        Ok(())
    }

    #[test]
    fn topological_order_is_deterministic_under_concurrency() -> anyhow::Result<()> {
        let key = signing_key();

        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&key)?)?
            .graph;
        let head = graph
            .heads()
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("genesis insert must establish a graph head"))?;
        graph = graph
            .insert_fixture_event(
                ChildSecret {
                    parents: vec![head.clone()],
                    secret_id: "secret_concurrenta",
                }
                .sign(&key)?,
            )?
            .graph;
        graph = graph
            .insert_fixture_event(
                ChildSecret {
                    parents: vec![head],
                    secret_id: "secret_concurrentb",
                }
                .sign(&key)?,
            )?
            .graph;

        let first = graph.topological_order()?;
        let second = graph.topological_order()?;
        assert_eq!(first, second);
        Ok(())
    }

    #[test]
    fn multiple_independent_genesis_roots_fail_closed() -> EventResult<()> {
        let first_key = signing_key();
        let second_key = signing_key();
        let mut graph = EventGraph::new();
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&first_key)?)?
            .graph;
        graph = graph
            .insert_fixture_event(VaultEvent::fixture_genesis(&second_key)?)?
            .graph;

        assert!(matches!(
            graph.topological_order(),
            Err(EventError::MultipleGenesisRoots)
        ));
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::Unavailable
        ));
        Ok(())
    }

    #[test]
    fn standalone_current_checkpoint_is_quarantined() -> EventResult<()> {
        let key = signing_key();
        let genesis = VaultEvent::fixture_genesis(&key)?;
        let genesis_id = genesis.id()?;
        let checkpoint = signed_operation(
            vec![genesis_id.clone()],
            genesis_id,
            VaultOperation::EpochCheckpoint {
                vault_name: crate::EpochVaultName::Unnamed,
                secrets: Vec::new(),
                members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
                rotated_meta_records: crate::EpochMetadataState::Replace(Vec::new()),
            },
            &key,
        )?;
        let mut graph = EventGraph::new();
        graph = graph.insert_fixture_event(genesis)?.graph;

        let insertion = graph.insert_fixture_event(checkpoint)?;
        graph = insertion.graph;
        assert!(matches!(
            insertion.status,
            EventInsertStatus::Quarantined(EventQuarantineReason::Policy(
                VaultRejection::InvalidCheckpoint(crate::EpochCheckpointIssue::ParentNotRotation)
            ))
        ));
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::Unavailable
        ));
        Ok(())
    }

    #[test]
    fn replacement_evidence_tracks_graph_completeness() -> anyhow::Result<()> {
        let unknown = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        let graph = EventGraph::new();
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::Unavailable
        ));
        assert!(matches!(graph.get(&unknown), EventLookup::UnknownEvent));
        assert_eq!(graph.events().count(), 0);
        assert_eq!(
            graph.classify_vault_architecture(),
            EventGraphVaultArchitecture::Simple
        );

        let root_key = signing_key();
        let genesis = VaultEvent::fixture_genesis(&root_key)?;
        let genesis_id = genesis.id()?;
        let graph = graph
            .insert(EventGraphInsert {
                event: genesis,
                expected_store_id: EventGraph::FIXTURE_STORE_ID,
            })
            .map_err(EventGraphRejection::into_cause)?
            .graph;
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::GenesisOnly(event) if event.id()? == genesis_id
        ));
        assert!(matches!(graph.get(&genesis_id), EventLookup::Recorded(_)));

        let child = ChildSecret {
            parents: vec![genesis_id],
            secret_id: "secret_replacement_evidence",
        }
        .sign(&root_key)?;
        let child_id = child.id()?;
        let graph = graph
            .insert(EventGraphInsert {
                event: child,
                expected_store_id: EventGraph::FIXTURE_STORE_ID,
            })
            .map_err(EventGraphRejection::into_cause)?
            .graph;
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::Established(event) if event.body.parents.is_empty()
        ));
        assert!(graph.contains(&child_id));

        let pending = ChildSecret {
            parents: vec![unknown],
            secret_id: "secret_pending_evidence",
        }
        .sign(&root_key)?;
        let pending_graph = EventGraph::new()
            .insert(EventGraphInsert {
                event: pending,
                expected_store_id: EventGraph::FIXTURE_STORE_ID,
            })
            .map_err(EventGraphRejection::into_cause)?
            .graph;
        assert!(matches!(
            pending_graph.replacement_evidence(),
            EventGraphReplacementEvidence::Unavailable
        ));
        Ok(())
    }
}
