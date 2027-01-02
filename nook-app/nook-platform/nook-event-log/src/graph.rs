//! Causal event DAG: parent validation, ancestry, heads, and pending events.

mod authorization;
mod roster;
use crate::canonical::EventId;
use crate::event::VaultEvent;
use crate::{EventCount, EventError, EventResult, StoreId};
use nook_replication::{
    ApplicableHistory, CausalEventInsertion, CausalGraph, CausalGraphError, CausalInsertStatus,
    CausalQuarantine, CausalQuarantineReason, EventParents,
};
pub use roster::{VaultAuthorizedRoster, VaultRosterMember};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display};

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
    InvalidCheckpoint(#[source] crate::EpochCheckpointIssue),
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
#[derive(thiserror::Error)]
#[error("{cause}")]
pub struct EventGraphRejection {
    pub graph: EventGraph,
    #[source]
    pub cause: EventError,
}
impl fmt::Debug for EventGraphRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventGraphRejection")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}
impl From<EventGraphRejection> for EventError {
    fn from(rejected: EventGraphRejection) -> Self {
        rejected.cause
    }
}

pub(crate) struct SelectedVaultEvent<'a> {
    pub(crate) event: VaultEvent,
    pub(crate) expected_store_id: &'a StoreId,
}

/// An envelope bound to the expected store and its canonical address.
/// Being verified does not imply that the actor was authorized by its ancestors.
#[derive(Clone)]
pub(crate) struct VerifiedVaultEvent {
    id: EventId,
    event: VaultEvent,
}

impl TryFrom<EventGraphInsert<'_>> for VerifiedVaultEvent {
    type Error = EventError;

    fn try_from(request: EventGraphInsert<'_>) -> EventResult<Self> {
        Self::try_from(SelectedVaultEvent {
            event: request.event,
            expected_store_id: &StoreId::parse(request.expected_store_id)?,
        })
    }
}

impl TryFrom<SelectedVaultEvent<'_>> for VerifiedVaultEvent {
    type Error = EventError;

    fn try_from(request: SelectedVaultEvent<'_>) -> EventResult<Self> {
        let id = request.event.validate_envelope(request.expected_store_id)?;
        Ok(Self {
            id,
            event: request.event,
        })
    }
}

impl VerifiedVaultEvent {
    pub(crate) fn id(&self) -> &EventId {
        &self.id
    }
}

pub(crate) struct VerifiedGraphInsert {
    pub(crate) graph: EventGraph,
    pub(crate) verified: VerifiedVaultEvent,
}

/// Only the graph that supplied these complete parent sets has been
/// checked for epoch structure and actor authority.
pub(crate) struct AuthorizedHistory<'a> {
    graph: &'a EventGraph,
    applicable: ApplicableHistory<'a, EventId>,
}

pub(crate) struct AuthorizedEvent<'a> {
    pub(crate) id: EventId,
    pub(crate) event: &'a VaultEvent,
}

impl<'a> AuthorizedHistory<'a> {
    fn order(self) -> EventResult<Vec<EventId>> {
        self.applicable
            .topological_order()
            .map_err(|error| match error {
                CausalGraphError::Cycle => EventError::GraphCycle(error),
                CausalGraphError::TopologicalSortStalled => {
                    EventError::TopologicalSortStalled(error)
                }
            })
    }

    pub(crate) fn replay(
        self,
    ) -> EventResult<impl Iterator<Item = EventResult<AuthorizedEvent<'a>>>> {
        let graph = self.graph;
        Ok(self.order()?.into_iter().map(move |id| {
            let event = graph
                .events
                .get(&id)
                .ok_or_else(|| EventError::MissingEvent {
                    event_id: id.clone(),
                })?;
            Ok(AuthorizedEvent { id, event })
        }))
    }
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

/// Both keyring and vault graphs populate their causal index from verified,
/// signed envelopes. Inspect every advertised edge once, including on warm
/// devices where an omitted parent might happen to exist in local storage.
pub(crate) struct ManifestClosure<'a, Policy>(pub(crate) &'a CausalGraph<EventId, Policy>);

impl<Policy: Clone + Display> ManifestClosure<'_, Policy> {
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
        self,
        request: EventGraphInsert<'_>,
    ) -> Result<EventGraphInsertion, EventGraphRejection> {
        match VerifiedVaultEvent::try_from(request) {
            Ok(verified) => VerifiedGraphInsert {
                graph: self,
                verified,
            }
            .try_into(),
            Err(cause) => Err(EventGraphRejection { graph: self, cause }),
        }
    }
}

enum GraphAdmission {
    Insert,
    Duplicate,
    Conflict(EventId),
}

impl VerifiedVaultEvent {
    fn admission(&self, graph: &EventGraph) -> EventResult<GraphAdmission> {
        let EventLookup::Recorded(existing) = graph.get(&self.id) else {
            return Ok(GraphAdmission::Insert);
        };
        let stored = existing.body.to_canonical_bytes()?;
        match self.event.body.to_canonical_bytes()? {
            incoming if incoming == stored => Ok(GraphAdmission::Duplicate),
            _ => Ok(GraphAdmission::Conflict(self.id.clone())),
        }
    }
}

impl From<CausalInsertStatus<EventId, VaultRejection>> for EventInsertStatus {
    fn from(status: CausalInsertStatus<EventId, VaultRejection>) -> Self {
        match status {
            CausalInsertStatus::Applied => Self::Applied,
            CausalInsertStatus::Pending { missing_parents } => {
                Self::Pending(EventPendingReason::MissingParents(missing_parents))
            }
            CausalInsertStatus::Quarantined { reason } => Self::Quarantined(reason),
            CausalInsertStatus::Duplicate => Self::Duplicate,
            CausalInsertStatus::Conflict => {
                Self::Quarantined(CausalQuarantineReason::ConflictingParents)
            }
        }
    }
}

impl TryFrom<VerifiedGraphInsert> for EventGraphInsertion {
    type Error = EventGraphRejection;

    fn try_from(request: VerifiedGraphInsert) -> Result<Self, Self::Error> {
        let VerifiedGraphInsert {
            mut graph,
            verified,
        } = request;
        let VerifiedVaultEvent {
            id: event_id,
            event,
        } = match verified.admission(&graph) {
            Err(cause) => return Err(EventGraphRejection { graph, cause }),
            Ok(GraphAdmission::Duplicate) => {
                return Ok(Self {
                    graph,
                    status: EventInsertStatus::Duplicate,
                });
            }
            Ok(GraphAdmission::Conflict(id)) => {
                graph.causal = graph.causal.quarantine(CausalQuarantine {
                    id,
                    reason: EventQuarantineReason::Policy(VaultRejection::ConflictingBytes),
                });
                return Ok(Self {
                    graph,
                    status: EventInsertStatus::Quarantined(EventQuarantineReason::Policy(
                        VaultRejection::HashMismatch,
                    )),
                });
            }
            Ok(GraphAdmission::Insert) => verified,
        };
        let parents = event.body.parents.clone();
        graph.events.insert(event_id.clone(), event);
        let inserted = graph.causal.insert(CausalEventInsertion {
            id: event_id.clone(),
            parents,
        });
        graph.causal = inserted.graph;
        graph = graph.quarantine_rejected_applicable_events()?;
        let status = match graph.causal.quarantined().get(&event_id) {
            Some(reason) => EventInsertStatus::Quarantined(reason.clone()),
            None => inserted.status.into(),
        };
        Ok(EventGraphInsertion { graph, status })
    }
}

impl EventGraph {
    /// Events whose parents are all present (ready for projection).
    #[must_use]
    pub fn applicable_events(&self) -> Vec<&VaultEvent> {
        self.causal
            .applicable_history()
            .ids()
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
        self.authorized_history()?.order()
    }

    pub fn validate_authorizations(&self) -> EventResult<()> {
        self.authorized_history().map(drop)
    }

    /// Recheck after union, which can complete previously pending ancestry.
    /// Preserve the precedence of multiple roots over event-specific failures.
    pub(crate) fn authorized_history(&self) -> EventResult<AuthorizedHistory<'_>> {
        let applicable = self.causal.applicable_history();
        let events = applicable
            .ids()
            .map(|id| {
                self.events.get(id).ok_or_else(|| EventError::MissingEvent {
                    event_id: id.clone(),
                })
            })
            .collect::<EventResult<Vec<_>>>()?;
        let mut roots = events.iter().filter(|event| event.body.parents.is_empty());
        let None = roots.nth(1) else {
            return Err(EventError::MultipleGenesisRoots);
        };
        for event in events {
            self.validate_epoch_checkpoint_structure(event)?;
            self.validate_event_actor_authorized(event)?;
        }
        Ok(AuthorizedHistory {
            graph: self,
            applicable,
        })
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
    use crate::test_support::{ChildSecret, actor, signing_key, store};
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
                actor_signing_public_key: nook_auth2::DeviceSigningPublicKey::from(signing_key),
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
            secret_id: "secret_child000010",
        }
        .sign(&key)?;
        let tip = ChildSecret {
            parents: vec![middle.id()?, root.id()?],
            secret_id: "secret_child000020",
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
    fn union_rechecks_authority_when_pending_ancestry_becomes_complete() -> EventResult<()> {
        let root = VaultEvent::fixture_genesis(&signing_key())?;
        let child = ChildSecret {
            parents: vec![root.id()?],
            secret_id: "secret_child000010",
        }
        .sign(&signing_key())?;
        let waiting = EventGraph::new().insert_fixture_event(child)?;
        assert!(matches!(waiting.status, EventInsertStatus::Pending(_)));
        assert!(waiting.graph.topological_order()?.is_empty());
        let roots = EventGraph::new().insert_fixture_event(root)?.graph;
        let joined = roots.union(&waiting.graph);
        assert!(joined.pending_events().is_empty());
        assert!(matches!(
            crate::VaultProjection::for_store(&joined, &store()?),
            Err(EventError::UnauthorizedActor { .. })
        ));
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
    fn join_event_collapses_multiple_heads() -> EventResult<()> {
        let key = signing_key();
        let genesis = VaultEvent::fixture_genesis(&key)?;
        let root = genesis.id()?;
        let base = EventGraph::new().insert_fixture_event(genesis)?.graph;
        let a = ChildSecret {
            parents: vec![root.clone()],
            secret_id: "secret_concurrenta",
        }
        .sign(&key)?;
        let b = ChildSecret {
            parents: vec![root.clone()],
            secret_id: "secret_concurrentb",
        }
        .sign(&key)?;
        let a_id = a.id()?;
        let b_id = b.id()?;
        let left = base.clone().insert_fixture_event(a)?.graph;
        let right = base.insert_fixture_event(b)?.graph;
        let forward = left.clone().union(&right);
        let reversed = right.union(&left);
        assert!(forward.are_concurrent(&a_id, &b_id));
        let mut parents = vec![a_id, b_id];
        parents.sort();
        assert_eq!(forward.heads(), parents);
        assert_eq!(forward.topological_order()?, reversed.topological_order()?);
        let join = ChildSecret {
            parents,
            secret_id: "secret_joinmerge10",
        }
        .sign(&key)?;
        let tip = join.id()?;
        let joined = forward.insert_fixture_event(join)?.graph;
        assert!(joined.is_ancestor(&root, &tip));
        assert!(!joined.is_ancestor(&tip, &root));
        assert_eq!(joined.heads(), vec![tip]);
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
                rotated_meta_records: crate::EpochMetadataState::from(Vec::new()),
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
            .map_err(EventError::from)?
            .graph;
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::GenesisOnly(event) if event.id()? == genesis_id
        ));
        assert!(matches!(graph.get(&genesis_id), EventLookup::Recorded(_)));

        let child = ChildSecret {
            parents: vec![genesis_id],
            secret_id: "secret_replacement",
        }
        .sign(&root_key)?;
        let child_id = child.id()?;
        let graph = graph
            .insert(EventGraphInsert {
                event: child,
                expected_store_id: EventGraph::FIXTURE_STORE_ID,
            })
            .map_err(EventError::from)?
            .graph;
        assert!(matches!(
            graph.replacement_evidence(),
            EventGraphReplacementEvidence::Established(event) if event.body.parents.is_empty()
        ));
        assert!(graph.contains(&child_id));

        let pending = ChildSecret {
            parents: vec![unknown],
            secret_id: "secret_pending_evi",
        }
        .sign(&root_key)?;
        let pending_graph = EventGraph::new()
            .insert(EventGraphInsert {
                event: pending,
                expected_store_id: EventGraph::FIXTURE_STORE_ID,
            })
            .map_err(EventError::from)?
            .graph;
        assert!(matches!(
            pending_graph.replacement_evidence(),
            EventGraphReplacementEvidence::Unavailable
        ));
        Ok(())
    }
}
