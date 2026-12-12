//! Provider visibility rules for two-event security epoch transitions.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::LocalEventBytes;
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    EventGraphRejection, EventId, EventResult, EventStorageBytes, LocalEventStore, VaultEvent,
    VaultEventV1, VaultOperation,
};

impl VaultEventV1 {
    pub(crate) fn starts_security_epoch(&self) -> bool {
        self.body
            .operations
            .iter()
            .any(|operation| matches!(operation, VaultOperation::DeviceRevoked { .. }))
    }
}

enum CheckpointCommit<'a> {
    NotCheckpoint,
    Commits(&'a EventId),
}

impl VaultEventV1 {
    fn committed_epoch_parent(&self) -> CheckpointCommit<'_> {
        let is_checkpoint = self
            .body
            .operations
            .iter()
            .any(|operation| matches!(operation, VaultOperation::EpochCheckpoint { .. }));
        match self.body.parents.as_slice() {
            [parent] if is_checkpoint && self.body.key_epoch == *parent => {
                CheckpointCommit::Commits(parent)
            }
            _ => CheckpointCommit::NotCheckpoint,
        }
    }
}

/// Admission status of a native feed as a prefix of a verified local graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeHistory {
    Complete,
    /// Publication may finish the exact signed pair. This is not an admissible
    /// snapshot and must never advance the provider's rollback floor.
    RepairEpochPair {
        visible: EventId,
    },
}

/// Native feeds expose individual writes. Publish parents before children.
#[derive(Debug)]
pub struct NativePublication {
    pub order: Vec<EventId>,
    pub state: NativeHistory,
}

impl crate::EventGraph {
    /// Classify a provider observation against an independently verified graph.
    /// Callers must also verify remote content, scope, prior receipts and current
    /// writer authority. An empty set only describes an uninitialized destination.
    pub fn native_publication(
        &self,
        observed: &BTreeSet<EventId>,
    ) -> EventResult<NativePublication> {
        let all = self.events().map(|(id, _)| id.clone()).collect();
        self.validate_manifest(&all)?;
        let mut checkpoints = BTreeMap::new();
        for (id, event) in self.events() {
            if let CheckpointCommit::Commits(parent) = event.committed_epoch_parent()
                && checkpoints.insert(parent, id).is_some()
            {
                return Err(crate::EventError::IncompleteEventManifest);
            }
        }
        // A checkpoint has exactly one parent, so moving it immediately after
        // that trigger preserves topology and limits interruption to one pair.
        let mut order = Vec::with_capacity(all.len());
        for id in self.topological_order()? {
            if let crate::EventLookup::Recorded(event) = self.get(&id)
                && matches!(event.committed_epoch_parent(), CheckpointCommit::Commits(_))
            {
                continue;
            }
            let checkpoint = checkpoints.get(&id);
            order.push(id);
            order.extend(checkpoint.map(|id| (*id).clone()));
        }
        // Pre-V3 checkpoints did not have a sole-operation requirement. A
        // checkpoint that itself parents another must never drop a write.
        if order.len() != all.len() {
            return Err(crate::EventError::IncompleteEventManifest);
        }
        let state = if observed.is_empty() || self.validate_manifest(observed).is_ok() {
            NativeHistory::Complete
        } else {
            let (repaired, visible) = self.repaired_prefix(observed)?;
            // The repaired prefix is parent-closed. Finish its missing half
            // before starting any other writes, even across independent forks.
            order.sort_by_key(|id| !repaired.contains(id));
            NativeHistory::RepairEpochPair { visible }
        };
        Ok(NativePublication { order, state })
    }

    fn repaired_prefix(
        &self,
        observed: &BTreeSet<EventId>,
    ) -> EventResult<(BTreeSet<EventId>, EventId)> {
        let mut partial = self.events().filter_map(|(id, event)| {
            let CheckpointCommit::Commits(parent) = event.committed_epoch_parent() else {
                return None;
            };
            (observed.contains(id) != observed.contains(parent)).then_some((parent, id))
        });
        let Some((trigger, checkpoint)) = partial.next() else {
            return Err(crate::EventError::IncompleteEventManifest);
        };
        if partial.next().is_some() {
            return Err(crate::EventError::IncompleteEventManifest);
        }
        let crate::EventLookup::Recorded(event) = self.get(trigger) else {
            return Err(crate::EventError::IncompleteEventManifest);
        };
        // Both current trigger-first writes and legacy checkpoint-first writes
        // must reduce to a complete history by removing the one visible half.
        // This also rejects descendants and any unrelated missing ancestors.
        let mut prefix = observed.clone();
        prefix.remove(trigger);
        prefix.remove(checkpoint);
        self.validate_manifest(&prefix)?;
        let crate::EventLookup::Recorded(commit) = self.get(checkpoint) else {
            return Err(crate::EventError::IncompleteEventManifest);
        };
        if !matches!(
            event.body.operations.as_slice(),
            [VaultOperation::DeviceRevoked { .. }]
        ) || !matches!(
            commit.body.operations.as_slice(),
            [VaultOperation::EpochCheckpoint { .. }]
        ) || event.body.parents.iter().any(|id| !prefix.contains(id))
        {
            return Err(crate::EventError::IncompleteEventManifest);
        }
        prefix.insert(trigger.clone());
        prefix.insert(checkpoint.clone());
        let visible = if observed.contains(trigger) {
            trigger
        } else {
            checkpoint
        };
        Ok((prefix, visible.clone()))
    }
}

pub(crate) struct LocalGraphProjection<'a> {
    pub(crate) local: &'a LocalEventStore,
    pub(crate) remote: &'a [(EventId, EventStorageBytes)],
    pub(crate) store_id: &'a str,
    pub(crate) excluded: &'a BTreeSet<EventId>,
}
impl LocalGraphProjection<'_> {
    pub(crate) fn build(self) -> EventResult<crate::EventGraph> {
        let mut events = BTreeMap::new();
        for id in self.local.event_ids() {
            if self.excluded.contains(&id) {
                continue;
            }
            let bytes = match self.local.get_bytes(&id) {
                LocalEventBytes::Stored(bytes) => bytes,
                LocalEventBytes::UnknownEvent => {
                    return Err(crate::EventError::MissingEvent {
                        event_id: id.to_string(),
                    });
                }
            };
            events.insert(id, VaultEvent::parse_event_storage_bytes(&bytes)?);
        }
        for (id, bytes) in self.remote {
            if self.excluded.contains(id) || events.contains_key(id) {
                continue;
            }
            events.insert(id.clone(), VaultEvent::parse_event_storage_bytes(bytes)?);
        }
        let mut graph = crate::EventGraph::new();
        for event in events.into_values() {
            graph = graph
                .insert(crate::EventGraphInsert {
                    event,
                    expected_store_id: self.store_id,
                })
                .map_err(EventGraphRejection::into_cause)?
                .graph;
        }
        Ok(graph)
    }
}
impl crate::EventGraph {
    /// A local checkpoint outside the advertised set cannot commit a remote
    /// revocation. Only inspect signed members of this particular manifest.
    pub(crate) fn validate_manifest_epochs(&self, ids: &BTreeSet<EventId>) -> EventResult<()> {
        let mut triggers = Vec::new();
        let mut committed = BTreeSet::new();
        for id in ids {
            let crate::EventLookup::Recorded(event) = self.get(id) else {
                return Err(crate::EventError::IncompleteEventManifest);
            };
            if event.starts_security_epoch() {
                triggers.push(id);
            }
            if let CheckpointCommit::Commits(parent) = event.committed_epoch_parent() {
                committed.insert(parent);
            }
        }
        if triggers.iter().any(|id| !committed.contains(id)) {
            return Err(crate::EventError::IncompleteEventManifest);
        }
        Ok(())
    }

    pub(crate) fn incomplete_security_transition_events(&self) -> EventResult<BTreeSet<EventId>> {
        let committed = self
            .applicable_events()
            .into_iter()
            .filter_map(|event| match event.committed_epoch_parent() {
                CheckpointCommit::Commits(parent) => Some(parent),
                CheckpointCommit::NotCheckpoint => None,
            })
            .cloned()
            .collect::<BTreeSet<_>>();
        let security_triggers = self
            .applicable_events()
            .into_iter()
            .filter(|event| event.starts_security_epoch())
            .map(VaultEvent::id)
            .collect::<EventResult<Vec<_>>>()?;
        let incomplete = security_triggers
            .into_iter()
            .filter(|id| !committed.contains(id))
            .collect::<Vec<_>>();
        Ok(self
            .events()
            .map(|(id, _)| id.clone())
            .filter(|id| {
                incomplete
                    .iter()
                    .any(|trigger| trigger == id || self.is_ancestor(trigger, id))
            })
            .collect())
    }
}

/// Hide a remotely visible epoch trigger until its directly committing
/// checkpoint is also visible. Descendants then remain quarantined behind the
/// omitted trigger instead of extending an incomplete security transition.
impl LocalEventStore {
    pub(crate) fn visibility_gated_remote_events(
        &self,
        remote_events: &[(EventId, EventStorageBytes)],
        store_id: &str,
    ) -> EventResult<Vec<(EventId, EventStorageBytes)>> {
        let graph = LocalGraphProjection {
            local: self,
            remote: remote_events,
            store_id,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        let hidden = graph.incomplete_security_transition_events()?;
        remote_events
            .iter()
            .map(|(event_id, bytes)| {
                Ok((
                    event_id.clone(),
                    bytes.clone(),
                    VaultEvent::parse_event_storage_bytes(bytes)?,
                ))
            })
            .collect::<EventResult<Vec<_>>>()
            .map(|events| {
                events
                    .into_iter()
                    .filter(|(event_id, _, _)| !hidden.contains(event_id))
                    .map(|(event_id, bytes, _)| (event_id, bytes))
                    .collect()
            })
    }
}

impl VaultEventV1 {
    fn publish_priority(&self) -> u8 {
        if matches!(self.committed_epoch_parent(), CheckpointCommit::Commits(_)) {
            0
        } else if self.starts_security_epoch() {
            2
        } else {
            1
        }
    }
}

/// Order provider writes so a checkpoint becomes visible before its trigger.
/// An observer may temporarily see an orphan checkpoint, which is quarantined;
/// it never sees an appendable epoch trigger without its checkpoint.
/// Mutable provider writes ordered only after every representation is parsed.
///
/// ```
/// use nook_event_log::{EventId, EventResult, RemoteEventWrites};
/// # fn main() -> EventResult<()> {
/// let mut records: Vec<(EventId, nook_event_log::EventStorageBytes)> = Vec::new();
/// RemoteEventWrites::new(&mut records).order()?;
/// records.clear();
/// # Ok(())
/// # }
/// ```
/// The mutable observation is consumed by ordering.
///
/// ```compile_fail,E0382
/// use nook_event_log::{EventId, RemoteEventWrites};
/// let mut records: Vec<(EventId, nook_event_log::EventStorageBytes)> = Vec::new();
/// let writes = RemoteEventWrites::new(&mut records);
/// let _ = writes.order();
/// let _ = writes.order();
/// ```
/// The source cannot change while that observation remains live.
///
/// ```compile_fail,E0499
/// use nook_event_log::{EventId, RemoteEventWrites};
/// let mut records: Vec<(EventId, nook_event_log::EventStorageBytes)> = Vec::new();
/// let writes = RemoteEventWrites::new(&mut records);
/// records.clear();
/// let _ = writes.order();
/// ```
pub struct RemoteEventWrites<'a> {
    events: &'a mut [(EventId, EventStorageBytes)],
}
impl<'a> RemoteEventWrites<'a> {
    #[must_use]
    pub fn new(events: &'a mut [(EventId, EventStorageBytes)]) -> Self {
        Self { events }
    }
    pub fn order(self) -> EventResult<()> {
        let events = self.events;
        let mut priorities = BTreeMap::new();
        for (event_id, bytes) in events.iter() {
            let event = VaultEvent::parse_event_storage_bytes(bytes)?;
            priorities.insert(event_id.clone(), event.publish_priority());
        }
        events.sort_by_key(|(event_id, _)| {
            (
                priorities.get(event_id).copied().unwrap_or(1),
                event_id.clone(),
            )
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;
    use crate::test_support;
    use crate::{
        DeviceId, DeviceSigningPublicKey, EpochMetadataState, EventError, GenesisImportPayload,
        GenesisImportRequest, IsoTimestamp, Sha256Hex, SigningIdentity, StoreId, VaultEventBody,
        VaultEventSchemaVersion,
    };
    use ed25519_dalek::SigningKey;

    const STORE: &str = "store_testtoken11";
    type RemoteEvent = (EventId, EventStorageBytes);

    impl EpochPairFixture {
        fn signed_event(
            signing_key: &SigningKey,
            parents: Vec<EventId>,
            key_epoch: EventId,
            operation: VaultOperation,
        ) -> EventResult<VaultEvent> {
            VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: StoreId::parse(STORE)?,
                    actor_id: SigningIdentity::actor_id_for_verifying_key(
                        &signing_key.verifying_key(),
                    )?,
                    actor_signing_public_key: DeviceSigningPublicKey::from_trusted(hex::encode(
                        signing_key.verifying_key().as_bytes(),
                    )),
                    parents,
                    created_at: IsoTimestamp::from_trusted("2026-08-14T00:00:00Z".to_owned()),
                    key_epoch,
                    operations: vec![operation],
                },
                signing_key,
            )
        }
    }

    struct EpochPairFixture(LocalEventStore, RemoteEvent, RemoteEvent);

    impl EpochPairFixture {
        fn new() -> EventResult<Self> {
            Self::signed(&test_support::signing_key())
        }

        fn signed(signing_key: &SigningKey) -> EventResult<Self> {
            let genesis = VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &StoreId::parse(STORE)?,
                actor_id: &SigningIdentity::actor_id_for_verifying_key(
                    &signing_key.verifying_key(),
                )?,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                payload: GenesisImportPayload {
                    source_content_hash: Sha256Hex::from_trusted("00".repeat(32)),
                    secrets: Vec::new(),
                },
                created_at: &IsoTimestamp::from_trusted("2026-08-14T00:00:00Z".to_owned()),
                signing_key,
            })?;
            let previous = genesis.id()?;
            let mut local = LocalEventStore::new();
            local = local.put_event(crate::LocalEventWrite {
                event_id: previous.clone(),
                bytes: VaultEvent::serialize_event_storage_yaml(&genesis)?,
            });
            let trigger = Self::signed_event(
                signing_key,
                vec![previous.clone()],
                previous,
                VaultOperation::DeviceRevoked {
                    device_id: DeviceId::parse("0123456789abcdef")?,
                },
            )?;
            let trigger_id = trigger.id()?;
            let checkpoint = Self::signed_event(
                signing_key,
                vec![trigger_id.clone()],
                trigger_id.clone(),
                VaultOperation::EpochCheckpoint {
                    vault_name: crate::EpochVaultName::Unnamed,
                    secrets: Vec::new(),
                    members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
                    rotated_meta_records: EpochMetadataState::Replace(Vec::new()),
                },
            )?;
            let checkpoint_id = checkpoint.id()?;
            Ok(Self(
                local,
                (
                    trigger_id,
                    VaultEvent::serialize_event_storage_yaml(&trigger)?,
                ),
                (
                    checkpoint_id,
                    VaultEvent::serialize_event_storage_yaml(&checkpoint)?,
                ),
            ))
        }
    }

    #[test]
    fn native_order_repairs_only_one_exact_signed_pair_without_admitting_it() -> EventResult<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;
        let root = local
            .event_ids()
            .into_iter()
            .next()
            .ok_or(EventError::IncompleteEventManifest)?;
        let graph = LocalGraphProjection {
            local: &local,
            remote: &[trigger.clone(), checkpoint.clone()],
            store_id: STORE,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        let expected = vec![root.clone(), trigger.0.clone(), checkpoint.0.clone()];
        for size in [0, 1, 3] {
            let published = expected.iter().take(size).cloned().collect();
            let plan = graph.native_publication(&published)?;
            assert_eq!(plan.order, expected);
            assert_eq!(plan.state, NativeHistory::Complete);
        }
        for half in [trigger.0, checkpoint.0] {
            let prefix = BTreeSet::from([root.clone(), half.clone()]);
            assert_eq!(
                graph.native_publication(&prefix)?.state,
                NativeHistory::RepairEpochPair {
                    visible: half.clone()
                }
            );
            assert!(graph.validate_manifest(&prefix).is_err());
            assert!(graph.native_publication(&BTreeSet::from([half])).is_err());
            let mut foreign = prefix;
            foreign.insert(EventId::parse(
                "sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo",
            )?);
            assert!(graph.native_publication(&foreign).is_err());
        }
        Ok(())
    }

    #[test]
    fn legacy_mixed_checkpoint_cannot_authorize_pair_repair() -> EventResult<()> {
        let key = test_support::signing_key();
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::signed(&key)?;
        let mut body = VaultEvent::parse_event_storage_bytes(&checkpoint.1)?.body;
        body.schema_version = VaultEventSchemaVersion::V2;
        body.operations.push(VaultOperation::VaultCleared);
        let mixed = VaultEvent::sign(body, &key)?;
        let mut prefix = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        prefix.insert(trigger.0.clone());
        let graph = LocalGraphProjection {
            local: &local,
            remote: &[
                trigger,
                (
                    mixed.id()?,
                    VaultEvent::serialize_event_storage_yaml(&mixed)?,
                ),
            ],
            store_id: STORE,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        assert!(graph.native_publication(&prefix).is_err());
        prefix.insert(mixed.id()?);
        // A complete legacy graph remains readable without losing any writes.
        assert_eq!(graph.native_publication(&prefix)?.order.len(), prefix.len());
        Ok(())
    }

    #[test]
    fn native_publication_requires_local_pair_and_rejects_remote_descendants() -> EventResult<()> {
        let key = test_support::signing_key();
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::signed(&key)?;
        let mut observed = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        observed.insert(trigger.0.clone());
        let incomplete = LocalGraphProjection {
            local: &local,
            remote: slice::from_ref(&trigger),
            store_id: STORE,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        assert!(incomplete.native_publication(&observed).is_err());
        let descendant = EpochPairFixture::signed_event(
            &key,
            vec![trigger.0.clone()],
            trigger.0.clone(),
            VaultOperation::VaultCleared,
        )?;
        observed.insert(descendant.id()?);
        let graph = LocalGraphProjection {
            local: &local,
            remote: &[
                trigger,
                checkpoint.clone(),
                (
                    descendant.id()?,
                    VaultEvent::serialize_event_storage_yaml(&descendant)?,
                ),
            ],
            store_id: STORE,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        assert!(graph.native_publication(&observed).is_err());
        observed.insert(checkpoint.0);
        assert_eq!(
            graph.native_publication(&observed)?.state,
            NativeHistory::Complete
        );
        Ok(())
    }

    #[test]
    fn malformed_write_batch_preserves_original_order_and_bytes() -> anyhow::Result<()> {
        let EpochPairFixture(_, trigger, checkpoint) = EpochPairFixture::new()?;
        let mut writes = vec![trigger, checkpoint];
        let second = writes
            .get_mut(1)
            .ok_or_else(|| anyhow::anyhow!("epoch fixture must contain its checkpoint"))?;
        second.1 = b"invalid event".to_vec().into();
        let original = writes.clone();
        assert!(matches!(
            RemoteEventWrites::new(&mut writes).order(),
            Err(EventError::ParseStoredEvent(_))
        ));
        assert_eq!(writes, original);
        Ok(())
    }

    #[test]
    fn a_manifest_cannot_rely_on_a_local_only_security_checkpoint() -> EventResult<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;
        let mut ids = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        ids.insert(trigger.0.clone());
        let checkpoint_id = checkpoint.0.clone();
        let graph = LocalGraphProjection {
            local: &local,
            remote: &[trigger, checkpoint],
            store_id: STORE,
            excluded: &BTreeSet::new(),
        }
        .build()?;
        assert!(matches!(
            graph.validate_manifest(&ids),
            Err(EventError::IncompleteEventManifest)
        ));
        ids.insert(checkpoint_id);
        graph.validate_manifest(&ids)
    }

    #[test]
    fn defers_remote_trigger_until_checkpoint_is_visible() -> EventResult<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;

        assert!(
            local
                .visibility_gated_remote_events(slice::from_ref(&trigger), STORE)?
                .is_empty()
        );
        assert_eq!(
            local
                .visibility_gated_remote_events(&[trigger, checkpoint], STORE)?
                .len(),
            2
        );
        Ok(())
    }

    #[test]
    fn publishes_checkpoint_before_trigger() -> anyhow::Result<()> {
        let EpochPairFixture(_, trigger, checkpoint) = EpochPairFixture::new()?;
        let checkpoint_id = checkpoint.0.clone();
        let mut events = vec![trigger, checkpoint];

        RemoteEventWrites::new(&mut events).order()?;

        let first = events
            .first()
            .ok_or_else(|| anyhow::anyhow!("ordered epoch writes must retain their checkpoint"))?;
        assert_eq!(first.0, checkpoint_id);
        Ok(())
    }

    #[test]
    fn unauthorized_checkpoint_does_not_release_trigger() -> EventResult<()> {
        let EpochPairFixture(local, trigger, _) = EpochPairFixture::new()?;
        let stranger = SigningKey::from_bytes(&[42_u8; 32]);
        let checkpoint = EpochPairFixture::signed_event(
            &stranger,
            vec![trigger.0.clone()],
            trigger.0.clone(),
            VaultOperation::EpochCheckpoint {
                vault_name: crate::EpochVaultName::Unnamed,
                secrets: Vec::new(),
                members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
                rotated_meta_records: EpochMetadataState::Replace(Vec::new()),
            },
        )?;
        let remote = vec![
            trigger.clone(),
            (
                checkpoint.id()?,
                VaultEvent::serialize_event_storage_yaml(&checkpoint)?,
            ),
        ];

        let visible = local.visibility_gated_remote_events(&remote, STORE)?;

        assert!(!visible.iter().any(|(event_id, _)| event_id == &trigger.0));
        Ok(())
    }

    #[test]
    fn hides_a_remote_trigger_and_every_remote_descendant_until_checkpoint() -> EventResult<()> {
        let EpochPairFixture(local, trigger, _) = EpochPairFixture::new()?;
        let signing_key = test_support::signing_key();
        let descendant = EpochPairFixture::signed_event(
            &signing_key,
            vec![trigger.0.clone()],
            trigger.0.clone(),
            VaultOperation::VaultCleared,
        )?;
        let remote = vec![
            trigger,
            (
                descendant.id()?,
                VaultEvent::serialize_event_storage_yaml(&descendant)?,
            ),
        ];

        assert!(
            local
                .visibility_gated_remote_events(&remote, STORE)?
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn quarantines_a_legacy_local_trigger_and_its_remote_descendant() -> EventResult<()> {
        let EpochPairFixture(mut local, trigger, _) = EpochPairFixture::new()?;
        local = local.put_event(crate::LocalEventWrite {
            event_id: trigger.0.clone(),
            bytes: trigger.1.clone(),
        });
        let signing_key = test_support::signing_key();
        let descendant = EpochPairFixture::signed_event(
            &signing_key,
            vec![trigger.0.clone()],
            trigger.0.clone(),
            VaultOperation::VaultCleared,
        )?;
        let descendant_id = descendant.id()?;
        let imported = match local.union_remote(crate::LocalRemoteUnion {
            remote_events: &[(
                descendant_id.clone(),
                VaultEvent::serialize_event_storage_yaml(&descendant)?,
            )],
            store_id: STORE,
        }) {
            Ok(outcome) => {
                local = outcome.store;
                Ok(outcome.imported)
            }
            Err(rejected) => {
                local = rejected.store;
                Err(rejected.cause)
            }
        }?;

        assert!(imported.is_empty());
        assert!(matches!(
            local.get_bytes(&trigger.0),
            LocalEventBytes::UnknownEvent
        ));
        assert!(matches!(
            local.get_bytes(&descendant_id),
            LocalEventBytes::UnknownEvent
        ));
        assert_eq!(local.event_ids().len(), 1);
        Ok(())
    }
}
