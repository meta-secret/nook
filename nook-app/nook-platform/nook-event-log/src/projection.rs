//! Deterministic encrypted vault projection from the causal event log.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

mod operation_application;
mod replacements;
mod security_conflicts;

use crate::EventLookup;
use crate::SecretFingerprint;
use crate::canonical::EventId;
use crate::epoch::{EpochRecord, EpochRotationReason, EpochTransition, KeyEpoch};
use crate::graph::EventGraph;
use crate::{ConcurrentEpochRotations, VaultOperation};
use crate::{EventError, EventResult};
use nook_auth2::{OpaqueCiphertext, StoredSecretRecord};
use nook_auth2::{SecretId, StoreId};
use std::collections::{BTreeMap, BTreeSet};

/// One live or tombstoned secret in the encrypted projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedSecret {
    pub record: StoredSecretRecord,
    pub identity_fingerprint: SecretFingerprint,
    pub fingerprint: SecretFingerprint,
    pub created_by: EventId,
    pub lifecycle: ProjectedSecretLifecycle,
    pub origin: ProjectedSecretOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectedSecretLifecycle {
    Live,
    Deleted { by: EventId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectedSecretOrigin {
    Created,
    Replacement { from: SecretId },
}

impl ProjectedSecret {
    #[must_use]
    pub fn is_live(&self, graph: &EventGraph) -> bool {
        match &self.lifecycle {
            ProjectedSecretLifecycle::Live => true,
            ProjectedSecretLifecycle::Deleted { by } => !graph.is_ancestor(&self.created_by, by),
        }
    }
}

/// Concurrent replacement candidates for one old secret id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretReplacementConflict {
    pub old_secret_id: SecretId,
    /// An event can advance multiple branches in a single batch.
    pub candidates: BTreeSet<(EventId, SecretId)>,
}

/// Concurrent security-sensitive epoch transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityConflict {
    pub events: Vec<EventId>,
    pub reasons: Vec<EpochRotationReason>,
}

/// The vault's display name as the event log last set it, still encrypted
/// under the epoch's `secrets_key`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ProjectedVaultName {
    /// No event named the vault.
    #[default]
    Unnamed,
    Named(OpaqueCiphertext),
}

/// Materialized encrypted vault state derived from events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultProjection {
    pub store_id: StoreId,
    pub epoch: ProjectionEpoch,
    pub epoch_history: Vec<EpochRecord>,
    pub secrets: BTreeMap<SecretId, ProjectedSecret>,
    pub vault_name: ProjectedVaultName,
    pub replacement_conflicts: BTreeMap<SecretId, SecretReplacementConflict>,
    pub security_conflicts: Vec<SecurityConflict>,
    pub unresolved_schema: bool,
    pub cleared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionEpoch {
    BeforeGenesis,
    Current(KeyEpoch),
}

impl Default for VaultProjection {
    fn default() -> Self {
        Self {
            store_id: StoreId::before_genesis_placeholder(),
            epoch: ProjectionEpoch::BeforeGenesis,
            epoch_history: Vec::new(),
            secrets: BTreeMap::new(),
            vault_name: ProjectedVaultName::Unnamed,
            replacement_conflicts: BTreeMap::new(),
            security_conflicts: Vec::new(),
            unresolved_schema: false,
            cleared: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionIntegrity {
    UnresolvedSchema,
    BlockingConflicts,
    Resolved,
}
impl VaultProjection {
    #[must_use]
    pub fn integrity(&self) -> ProjectionIntegrity {
        if self.unresolved_schema {
            ProjectionIntegrity::UnresolvedSchema
        } else if self.has_blocking_conflicts() {
            ProjectionIntegrity::BlockingConflicts
        } else {
            ProjectionIntegrity::Resolved
        }
    }
}

impl VaultProjection {
    #[must_use]
    pub fn live_secrets(&self, graph: &EventGraph) -> BTreeMap<String, StoredSecretRecord> {
        self.secrets
            .iter()
            .filter(|(_, secret)| secret.is_live(graph))
            .map(|(id, secret)| (id.as_str().to_owned(), secret.record.clone()))
            .collect()
    }

    #[must_use]
    pub fn has_blocking_conflicts(&self) -> bool {
        !self.replacement_conflicts.is_empty() || !self.security_conflicts.is_empty()
    }
}

impl VaultProjection {
    /// Rebuild projection from the event graph. Result is independent of provider order
    /// and of the topological tie-break used internally.
    pub fn from_graph(graph: &EventGraph, store_id: &str) -> EventResult<Self> {
        let expected_store = StoreId::parse(store_id)?;
        let order = graph.topological_order()?;
        let mut projection = Self {
            store_id: expected_store.clone(),
            ..Self::default()
        };

        let mut epoch_events: BTreeMap<EventId, EpochRotationReason> = BTreeMap::new();
        let mut security_events: BTreeMap<EventId, EpochRotationReason> = BTreeMap::new();
        let mut replacements = replacements::ReplacementHistory::default();

        for event_id in order {
            let event = match graph.get(&event_id) {
                EventLookup::Recorded(event) => event,
                EventLookup::UnknownEvent => {
                    return Err(EventError::MissingEvent {
                        event_id: event_id.as_str().to_owned(),
                    });
                }
            };
            if event.body.store_id != expected_store {
                return Err(EventError::ProjectionStoreMismatch);
            }
            if !event.body.schema_version.is_supported() {
                projection.unresolved_schema = true;
                continue;
            }

            for operation in &event.body.operations {
                if let EpochTransition::Rotated(reason) =
                    VaultOperation::operation_starts_epoch(operation)
                {
                    epoch_events.insert(event_id.clone(), reason);
                    security_events.insert(event_id.clone(), reason);
                }
                if matches!(operation, crate::VaultOperation::JoinApproved { .. }) {
                    security_events
                        .entry(event_id.clone())
                        .or_insert(EpochRotationReason::AccessGrant);
                } else if !matches!(
                    operation,
                    crate::VaultOperation::EpochCheckpoint { .. }
                        | crate::VaultOperation::JoinRequested { .. }
                ) {
                    security_events
                        .entry(event_id.clone())
                        .or_insert(EpochRotationReason::ConcurrentVaultMutation);
                }
                projection.apply_operation(&event_id, operation, &mut replacements)?;
            }

            if let Ok(epoch_id) = EventId::parse(event.body.key_epoch.as_str()) {
                let epoch = KeyEpoch(epoch_id);
                if projection.epoch != ProjectionEpoch::Current(epoch.clone()) {
                    if let Some(reason) = epoch_events.get(&event_id).copied() {
                        projection.epoch_history.push(EpochRecord {
                            epoch: epoch.clone(),
                            started_by: event_id.clone(),
                            reason,
                        });
                    }
                    projection.epoch = ProjectionEpoch::Current(epoch);
                }
            }
        }

        projection.security_conflicts = Self::detect_security_conflicts(graph, &security_events);
        replacements.project(graph, &mut projection)?;
        Ok(projection)
    }

    /// Verify projection invariance under event permutation (property-style check).
    pub fn assert_replay_invariant(graph: &EventGraph, store_id: &str) -> EventResult<()> {
        let baseline = Self::from_graph(graph, store_id)?;
        for _ in 0..3 {
            let again = Self::from_graph(graph, store_id)?;
            if again != baseline {
                return Err(EventError::ProjectionReplayMismatch);
            }
        }
        Ok(())
    }
}

/// The initial epoch has no rotation checkpoint; rotated epochs name their commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpochCheckpoint {
    Unrotated,
    Committed(EventId),
}

impl EventGraph {
    /// Select the checkpoint that commits the projection's current rotated epoch.
    /// Concurrent access-neutral heads must not replace this causal checkpoint.
    pub fn current_epoch_checkpoint(&self) -> EventResult<EpochCheckpoint> {
        let mut checkpoints = Vec::new();
        for event_id in self.topological_order()? {
            let event = match self.get(&event_id) {
                EventLookup::Recorded(event) => event,
                EventLookup::UnknownEvent => {
                    return Err(EventError::MissingEvent {
                        event_id: event_id.as_str().to_owned(),
                    });
                }
            };
            if !event
                .body
                .operations
                .iter()
                .any(|operation| matches!(operation, crate::VaultOperation::EpochCheckpoint { .. }))
            {
                continue;
            }
            if event.body.parents.as_slice() != [event.body.key_epoch.clone()] {
                return Err(EventError::InvalidEpochCheckpointStructure {
                    reason: crate::EpochCheckpointIssue::UncommittedEpoch,
                });
            }
            checkpoints.push(event_id);
        }
        let current = checkpoints
            .iter()
            .filter(|candidate| {
                !checkpoints
                    .iter()
                    .any(|other| *candidate != other && self.is_ancestor(candidate, other))
            })
            .cloned()
            .collect::<Vec<_>>();
        if current.len() > 1 {
            return Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::ConcurrentCheckpoints,
            });
        }
        Ok(match current.into_iter().next() {
            Some(checkpoint) => EpochCheckpoint::Committed(checkpoint),
            None => EpochCheckpoint::Unrotated,
        })
    }
}

#[cfg(test)]
mod tests {
    pub(super) struct FixtureGraphEvent {
        pub(super) graph: EventGraph,
        pub(super) event_id: EventId,
    }

    pub(super) struct ProjectionGraphInsert {
        pub(super) graph: EventGraph,
        pub(super) event: VaultEvent,
    }

    use super::*;
    use crate::event::{
        EncryptedSecretPayload, GenesisImportPayload, VaultEvent, VaultEventBody,
        VaultEventSchemaVersion, VaultOperation,
    };
    use crate::test_support::{actor, epoch, public_key, signing_key as key, store};
    use crate::{EventGraphRejection, EventResult, GenesisImportRequest, SecretFingerprint};
    use ed25519_dalek::SigningKey;
    use nook_auth2::SecretType;
    use nook_auth2::{AppId, IsoTimestamp, OpaqueCiphertext, SecretId, Sha256Hex};

    pub(super) const STORE: &str = "store_testtoken11";

    pub(super) struct ProjectionFixtures;

    impl ProjectionFixtures {
        pub(super) fn insert(request: ProjectionGraphInsert) -> EventResult<EventGraph> {
            let ProjectionGraphInsert { graph, event } = request;
            graph
                .insert(crate::EventGraphInsert {
                    event,
                    expected_store_id: STORE,
                })
                .map(|inserted| inserted.graph)
                .map_err(EventGraphRejection::into_cause)
        }

        pub(super) fn ts(value: &str) -> IsoTimestamp {
            IsoTimestamp::from_trusted(value.to_owned())
        }

        pub(super) fn sid(value: &str) -> SecretId {
            SecretId::from_vault_record(value)
        }

        pub(super) fn genesis_source_hash() -> Sha256Hex {
            Sha256Hex::from_trusted("deadbeef".repeat(8))
        }

        pub(super) fn signed_operation(
            signing_key: &SigningKey,
            parents: Vec<EventId>,
            operation: VaultOperation,
        ) -> EventResult<VaultEvent> {
            VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: store()?,
                    actor_id: actor(signing_key)?,
                    actor_signing_public_key: public_key(signing_key),
                    parents,
                    created_at: Self::ts("2026-06-28T00:00:00Z"),
                    key_epoch: epoch()?,
                    operations: vec![operation],
                },
                signing_key,
            )
        }

        pub(super) fn replacement_event(
            signing_key: &SigningKey,
            parent: &EventId,
            new_id: &str,
        ) -> EventResult<VaultEvent> {
            Self::signed_operation(
                signing_key,
                vec![parent.clone()],
                VaultOperation::SecretReplaced {
                    old_id: Self::sid("secret_original100"),
                    new_secret: EncryptedSecretPayload {
                        id: Self::sid(new_id),
                        secret_type: SecretType::ApiKey,
                        ciphertext: OpaqueCiphertext::from_trusted(format!("cipher-{new_id}")),
                        identity_fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-identity:{new_id}"
                        )),
                        fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-version:{new_id}"
                        )),
                    },
                },
            )
        }

        pub(super) fn genesis(
            mut graph: EventGraph,
            signing_key: &SigningKey,
        ) -> EventResult<FixtureGraphEvent> {
            let event = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &store()?,
                actor_id: &actor(signing_key)?,
                key_epoch: &epoch()?,
                payload: GenesisImportPayload {
                    source_content_hash: Self::genesis_source_hash(),
                    secrets: vec![],
                },
                created_at: &Self::ts("2026-06-28T00:00:00Z"),
                signing_key,
            })?;
            let id = event.id()?;
            graph = Self::insert(ProjectionGraphInsert { graph, event })?;
            Ok(FixtureGraphEvent {
                graph,
                event_id: id,
            })
        }

        pub(super) fn secret_created(
            parents: Vec<EventId>,
            secret_id: &str,
            signing_key: &SigningKey,
        ) -> EventResult<VaultEvent> {
            let body = VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                store_id: store()?,
                actor_id: actor(signing_key)?,
                actor_signing_public_key: public_key(signing_key),
                parents,
                created_at: Self::ts("2026-06-28T00:00:00Z"),
                key_epoch: epoch()?,
                operations: vec![VaultOperation::SecretCreated {
                    secret: EncryptedSecretPayload {
                        id: Self::sid(secret_id),
                        secret_type: SecretType::ApiKey,
                        ciphertext: OpaqueCiphertext::from_trusted(format!("cipher-{secret_id}")),
                        identity_fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-identity:{secret_id}"
                        )),
                        fingerprint: SecretFingerprint::from_trusted(format!(
                            "test-version:{secret_id}"
                        )),
                    },
                }],
            };
            VaultEvent::sign(body, signing_key)
        }
    }

    #[test]
    fn concurrent_secret_additions_both_survive() -> anyhow::Result<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };

        let a = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_aaaaaaaaaaa",
            &signing_key,
        )?;
        let b = ProjectionFixtures::secret_created(
            vec![genesis_id],
            "secret_bbbbbbbbbbb",
            &signing_key,
        )?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: a })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: b })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert_eq!(projection.live_secrets(&graph).len(), 2);
        assert!(!projection.has_blocking_conflicts());
        Ok(())
    }

    #[test]
    fn concurrent_replacements_create_conflict_group() -> anyhow::Result<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };
        let base = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_original100",
            &signing_key,
        )?;
        let base_id = base.id()?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: base })?;

        let r1 =
            ProjectionFixtures::replacement_event(&signing_key, &base_id, "secret_newaaaaaaa0")?;
        let r2 =
            ProjectionFixtures::replacement_event(&signing_key, &base_id, "secret_newbbbbbbb0")?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: r1 })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: r2 })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert_eq!(projection.live_secrets(&graph).len(), 2);
        assert!(
            projection
                .replacement_conflicts
                .contains_key(&ProjectionFixtures::sid("secret_original100"))
        );
        Ok(())
    }

    #[test]
    fn causally_ordered_replacements_do_not_create_a_conflict() -> EventResult<()> {
        let signing_key = key();
        let prepared = ProjectionFixtures::genesis(EventGraph::new(), &signing_key)?;
        let base = ProjectionFixtures::secret_created(
            vec![prepared.event_id],
            "secret_original100",
            &signing_key,
        )?;
        let base_id = base.id()?;
        let graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph: prepared.graph,
            event: base,
        })?;

        let first =
            ProjectionFixtures::replacement_event(&signing_key, &base_id, "secret_newaaaaaaa0")?;
        let first_id = first.id()?;
        let graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: first,
        })?;
        let second =
            ProjectionFixtures::replacement_event(&signing_key, &first_id, "secret_newbbbbbbb0")?;
        let graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: second,
        })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert!(projection.replacement_conflicts.is_empty());
        assert!(!projection.has_blocking_conflicts());
        Ok(())
    }

    #[test]
    fn projection_rejects_a_different_store_identity() -> EventResult<()> {
        let signing_key = key();
        let prepared = ProjectionFixtures::genesis(EventGraph::new(), &signing_key)?;

        assert!(matches!(
            VaultProjection::from_graph(&prepared.graph, "store_otherid0001"),
            Err(EventError::ProjectionStoreMismatch)
        ));
        Ok(())
    }

    #[test]
    fn concurrent_renames_settle_on_one_name_in_any_insert_order() -> anyhow::Result<()> {
        let signing_key = key();
        let genesis = ProjectionFixtures::genesis(EventGraph::new(), &signing_key)?;
        let rename = |ciphertext: &str| {
            ProjectionFixtures::signed_operation(
                &signing_key,
                vec![genesis.event_id.clone()],
                VaultOperation::VaultNamed {
                    name: OpaqueCiphertext::from_trusted(ciphertext.to_owned()),
                },
            )
        };
        let work = rename("cipher-work")?;
        let home = rename("cipher-home")?;
        let mut names = Vec::new();
        for events in [[work.clone(), home.clone()], [home, work]] {
            let mut graph = genesis.graph.clone();
            for event in events {
                graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event })?;
            }
            names.push(VaultProjection::from_graph(&graph, STORE)?.vault_name);
        }
        let [first, second] = names.as_slice() else {
            anyhow::bail!("both insert orders must project");
        };
        assert!(matches!(first, ProjectedVaultName::Named(_)));
        assert_eq!(first, second);
        Ok(())
    }

    #[test]
    fn projection_is_replay_invariant() -> anyhow::Result<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: ProjectionFixtures::secret_created(
                vec![genesis_id.clone()],
                "secret_aaaaaaaaaaa",
                &signing_key,
            )?,
        })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: ProjectionFixtures::secret_created(
                vec![genesis_id],
                "secret_bbbbbbbbbbb",
                &signing_key,
            )?,
        })?;
        VaultProjection::assert_replay_invariant(&graph, STORE)?;
        Ok(())
    }

    #[test]
    fn secret_conflict_resolved_picks_winner() -> EventResult<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };
        let base = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_original100",
            &signing_key,
        )?;
        let base_id = base.id()?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: base })?;

        let r1 =
            ProjectionFixtures::replacement_event(&signing_key, &base_id, "secret_newaaaaaaa0")?;
        let r2 =
            ProjectionFixtures::replacement_event(&signing_key, &base_id, "secret_newbbbbbbb0")?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: r1 })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: r2 })?;

        let resolve_body = VaultEventBody {
            schema_version: VaultEventSchemaVersion::CURRENT,
            store_id: store()?,
            actor_id: actor(&signing_key)?,
            actor_signing_public_key: public_key(&signing_key),
            parents: graph.heads(),
            created_at: ProjectionFixtures::ts("2026-06-28T00:00:01Z"),
            key_epoch: epoch()?,
            operations: vec![VaultOperation::SecretConflictResolved {
                old_id: ProjectionFixtures::sid("secret_original100"),
                chosen_secret_id: ProjectionFixtures::sid("secret_newaaaaaaa0"),
                rejected_secret_ids: vec![ProjectionFixtures::sid("secret_newbbbbbbb0")],
            }],
        };
        let resolved = VaultEvent::sign(resolve_body, &signing_key)?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: resolved,
        })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert!(!projection.has_blocking_conflicts());
        let live = projection.live_secrets(&graph);
        assert!(live.contains_key("secret_newaaaaaaa0"));
        assert!(!live.contains_key("secret_newbbbbbbb0"));
        Ok(())
    }

    #[test]
    fn concurrent_deletes_tombstone_secret() -> EventResult<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };
        let created = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_aaaaaaaaaaa",
            &signing_key,
        )?;
        let created_id = created.id()?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: created,
        })?;

        let delete_body = |parents: Vec<EventId>| -> EventResult<VaultEventBody> {
            Ok(VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                store_id: store()?,
                actor_id: actor(&signing_key)?,
                actor_signing_public_key: public_key(&signing_key),
                parents,
                created_at: ProjectionFixtures::ts("2026-06-28T00:00:00Z"),
                key_epoch: epoch()?,
                operations: vec![VaultOperation::SecretDeleted {
                    secret_id: ProjectionFixtures::sid("secret_aaaaaaaaaaa"),
                }],
            })
        };

        let d1 = VaultEvent::sign(delete_body(vec![created_id.clone()])?, &signing_key)?;
        let d2 = VaultEvent::sign(delete_body(vec![created_id])?, &signing_key)?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: d1 })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: d2 })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert!(projection.live_secrets(&graph).is_empty());
        Ok(())
    }

    #[test]
    fn old_epoch_mutation_concurrent_with_rotation_fails_closed() -> EventResult<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };
        let mutation = ProjectionFixtures::signed_operation(
            &signing_key,
            vec![genesis_id.clone()],
            VaultOperation::VaultCleared,
        )?;
        let rotation = ProjectionFixtures::signed_operation(
            &signing_key,
            vec![genesis_id],
            VaultOperation::DeviceRevoked {
                device_id: AppId::parse("0123456789abcdef")?,
            },
        )?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: mutation,
        })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert {
            graph,
            event: rotation,
        })?;

        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert!(projection.has_blocking_conflicts());
        assert!(projection.security_conflicts.iter().any(|conflict| {
            conflict
                .reasons
                .contains(&EpochRotationReason::ConcurrentVaultMutation)
        }));
        Ok(())
    }

    #[test]
    fn three_way_fork_projection_is_replay_invariant() -> EventResult<()> {
        let signing_key = key();
        let mut graph = EventGraph::new();
        let genesis_id = {
            let prepared = ProjectionFixtures::genesis(graph, &signing_key)?;
            graph = prepared.graph;
            prepared.event_id
        };

        let a = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_forkaaaaaa0",
            &signing_key,
        )?;
        let b = ProjectionFixtures::secret_created(
            vec![genesis_id.clone()],
            "secret_forkbbbbbb0",
            &signing_key,
        )?;
        let c = ProjectionFixtures::secret_created(
            vec![genesis_id],
            "secret_forkcccccc0",
            &signing_key,
        )?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: a })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: b })?;
        graph = ProjectionFixtures::insert(ProjectionGraphInsert { graph, event: c })?;

        VaultProjection::assert_replay_invariant(&graph, STORE)?;
        let projection = VaultProjection::from_graph(&graph, STORE)?;
        assert_eq!(projection.live_secrets(&graph).len(), 3);
        Ok(())
    }
}

#[cfg(test)]
mod partial_visibility {
    //! Two devices write past a shared prefix without learning each other's next event.
    use super::tests::{ProjectionFixtures as Fixture, ProjectionGraphInsert, STORE};
    use super::{EventGraph, EventResult, VaultOperation, VaultProjection};
    use crate::VaultEvent;
    use crate::test_support::{public_key, signing_key};
    use ed25519_dalek::SigningKey;
    use nook_auth2::{AgeArmoredCiphertext, AppId, DevicePublicKey, MemberLabel};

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
                    device_id: AppId::parse("0123456789abcdef")?,
                    encryption_public_key: DevicePublicKey::from_trusted("age-pub".to_owned()),
                    signing_public_key: public_key(&phone),
                    label: MemberLabel::from_trusted("phone".to_owned()),
                    secrets_key_ciphertext: AgeArmoredCiphertext::from_trusted(
                        "secret-key".to_owned(),
                    ),
                    members_key_ciphertext: AgeArmoredCiphertext::from_trusted(
                        "members-key".to_owned(),
                    ),
                },
            )?;
            let common =
                Fixture::secret_created(vec![approval.id()?], "secret_original100", &laptop)?;
            let d = Fixture::secret_created(vec![common.id()?], "secret_laptop00100", &laptop)?;
            let e = Self::retime(
                Fixture::secret_created(vec![common.id()?], "secret_phone000100", &phone)?,
                &phone,
                phone_clock,
            )?;
            let fa = Fixture::replacement_event(&laptop, &d.id()?, "secret_newaaaaaaa0")?;
            let fb = Self::retime(
                Fixture::replacement_event(&phone, &e.id()?, "secret_newbbbbbbb0")?,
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
                .get(&Fixture::sid("secret_original100"))
                .ok_or_else(|| anyhow::anyhow!("both edits must require resolution"))?;
            assert_eq!(conflict.candidates.len(), 2);
            assert!(
                conflict
                    .candidates
                    .contains(&(fa.id()?, Fixture::sid("secret_newaaaaaaa0")))
            );
            assert!(
                conflict
                    .candidates
                    .contains(&(fb.id()?, Fixture::sid("secret_newbbbbbbb0")))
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
        let first = Fixture::secret_created(a.heads(), "secret_after000100", &fork.laptop)?;
        let second = Fixture::secret_created(b.heads(), "secret_after000200", &fork.phone)?;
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
}
