//! Provider visibility rules for two-event security epoch transitions.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::{BTreeMap, BTreeSet};
use std::mem;

use crate::{EventId, EventResult, EventStorageBytes, VaultEvent, VaultEventV2, VaultOperation};

impl VaultEventV2 {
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

impl VaultEventV2 {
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
        for entry in self.authorized_history()?.replay()? {
            let crate::graph::AuthorizedEvent { id, event } = entry?;
            let CheckpointCommit::NotCheckpoint = event.committed_epoch_parent() else {
                continue;
            };
            let checkpoint = checkpoints.get(&id);
            order.push(id);
            order.extend(checkpoint.map(|id| (*id).clone()));
        }
        // Pair ordering must account for every signed event.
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
        // Native feeds can expose either half of a signed pair while syncing.
        // Removing the visible half must leave a complete history.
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PublicationOrder {
    Checkpoint,
    Ordinary,
    Trigger,
}

impl From<&VaultEventV2> for PublicationOrder {
    fn from(event: &VaultEventV2) -> Self {
        match event.committed_epoch_parent() {
            CheckpointCommit::Commits(_) => Self::Checkpoint,
            CheckpointCommit::NotCheckpoint if event.starts_security_epoch() => Self::Trigger,
            CheckpointCommit::NotCheckpoint => Self::Ordinary,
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
/// RemoteEventWrites::from(records.as_mut_slice()).order()?;
/// records.clear();
/// # Ok(())
/// # }
/// ```
/// The mutable observation is consumed by ordering.
///
/// ```compile_fail,E0382
/// use nook_event_log::{EventId, RemoteEventWrites};
/// let mut records: Vec<(EventId, nook_event_log::EventStorageBytes)> = Vec::new();
/// let writes = RemoteEventWrites::from(records.as_mut_slice());
/// let _ = writes.order();
/// let _ = writes.order();
/// ```
/// The source cannot change while that observation remains live.
///
/// ```compile_fail,E0499
/// use nook_event_log::{EventId, RemoteEventWrites};
/// let mut records: Vec<(EventId, nook_event_log::EventStorageBytes)> = Vec::new();
/// let writes = RemoteEventWrites::from(records.as_mut_slice());
/// records.clear();
/// let _ = writes.order();
/// ```
pub struct RemoteEventWrites<'a> {
    events: &'a mut [(EventId, EventStorageBytes)],
}
impl<'a> From<&'a mut [(EventId, EventStorageBytes)]> for RemoteEventWrites<'a> {
    fn from(events: &'a mut [(EventId, EventStorageBytes)]) -> Self {
        Self { events }
    }
}

/// Index ties by source position to retain the order of duplicate deliveries.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct WritePosition<'a> {
    priority: PublicationOrder,
    id: &'a EventId,
    source: usize,
}

struct OrderedRemoteWrites<'a> {
    writes: RemoteEventWrites<'a>,
    sources: Vec<usize>,
}

impl<'a> TryFrom<RemoteEventWrites<'a>> for OrderedRemoteWrites<'a> {
    type Error = crate::EventError;

    fn try_from(writes: RemoteEventWrites<'a>) -> EventResult<Self> {
        let mut positions = writes
            .events
            .iter()
            .enumerate()
            .map(|(source, (id, bytes))| {
                let event = VaultEvent::parse_event_storage_bytes(bytes)?;
                Ok(WritePosition {
                    priority: PublicationOrder::from(&event),
                    id,
                    source,
                })
            })
            .collect::<EventResult<Vec<_>>>()?;
        positions.sort_unstable();
        let sources = positions
            .into_iter()
            .map(|position| position.source)
            .collect();
        Ok(Self { writes, sources })
    }
}

impl OrderedRemoteWrites<'_> {
    fn apply(self) {
        let Self {
            writes,
            mut sources,
        } = self;
        // Each source occurs exactly once. Follow a cycle of the permutation
        // until the original slot is reached, marking each visited slot fixed.
        for start in 0..sources.len() {
            let mut destination = start;
            while let Some(slot) = sources.get_mut(destination) {
                let source = mem::replace(slot, destination);
                if source == start {
                    break;
                }
                writes.events.swap(destination, source);
                destination = source;
            }
        }
    }
}

impl RemoteEventWrites<'_> {
    pub fn order(self) -> EventResult<()> {
        OrderedRemoteWrites::try_from(self)?.apply();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;
    use crate::{
        AppId, DeviceSigningPublicKey, EpochMetadataState, EventError, GenesisImportPayload,
        GenesisImportRequest, IsoTimestamp, Sha256Hex, SigningIdentity, StoreId, VaultEventBody,
        VaultEventSchemaVersion,
    };
    use crate::{
        LocalEventBytes, LocalEventStore, LocalEventStoreRejection, LocalRemoteUnion, test_support,
    };
    use ed25519_dalek::SigningKey;

    const STORE: &str = "store_testtoken11";
    type RemoteEvent = (EventId, EventStorageBytes);

    impl EpochPairFixture {
        fn history(
            local: &LocalEventStore,
            records: &[RemoteEvent],
        ) -> EventResult<crate::EventGraph> {
            let store = records.iter().fold(local.clone(), |store, (id, bytes)| {
                store.put_event(crate::LocalEventWrite {
                    event_id: id.clone(),
                    bytes: bytes.clone(),
                })
            });
            store.load_graph(STORE)
        }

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
                    device_id: AppId::parse("0123456789abcdef")?,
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
                    rotated_meta_records: EpochMetadataState::from(Vec::new()),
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
    fn either_visible_half_requires_one_verified_pair_before_repair() -> EventResult<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;
        let root = local
            .event_ids()
            .into_iter()
            .next()
            .ok_or(EventError::IncompleteEventManifest)?;
        let graph = EpochPairFixture::history(&local, &[trigger.clone(), checkpoint.clone()])?;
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
    fn native_publication_requires_local_pair_and_rejects_remote_descendants() -> EventResult<()> {
        let key = test_support::signing_key();
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::signed(&key)?;
        let mut observed = local.event_ids().into_iter().collect::<BTreeSet<_>>();
        observed.insert(trigger.0.clone());
        let incomplete = EpochPairFixture::history(&local, slice::from_ref(&trigger))?;
        assert!(incomplete.native_publication(&observed).is_err());
        let descendant = EpochPairFixture::signed_event(
            &key,
            vec![trigger.0.clone()],
            trigger.0.clone(),
            VaultOperation::VaultCleared,
        )?;
        observed.insert(descendant.id()?);
        let graph = EpochPairFixture::history(
            &local,
            &[
                trigger,
                checkpoint.clone(),
                (
                    descendant.id()?,
                    VaultEvent::serialize_event_storage_yaml(&descendant)?,
                ),
            ],
        )?;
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
            RemoteEventWrites::from(writes.as_mut_slice()).order(),
            Err(EventError::ParseStoredEvent(_))
        ));
        assert_eq!(writes, original);
        Ok(())
    }

    #[test]
    fn defers_remote_trigger_until_checkpoint_is_visible() -> EventResult<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;

        let deferred = local
            .union_remote(LocalRemoteUnion {
                remote_events: slice::from_ref(&trigger),
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert!(deferred.imported.is_empty());
        let visible = deferred
            .store
            .union_remote(LocalRemoteUnion {
                remote_events: &[trigger.clone(), checkpoint.clone()],
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;
        assert_eq!(visible.imported, vec![trigger.0, checkpoint.0]);
        Ok(())
    }

    #[test]
    fn publishes_checkpoint_before_trigger() -> anyhow::Result<()> {
        let EpochPairFixture(local, trigger, checkpoint) = EpochPairFixture::new()?;
        let ids = local.event_ids();
        let [genesis] = ids.as_slice() else {
            anyhow::bail!("one genesis must precede the epoch pair");
        };
        let LocalEventBytes::Stored(bytes) = local.get_bytes(genesis) else {
            anyhow::bail!("the genesis must be stored");
        };
        let ordinary = (genesis.clone(), bytes);
        let mut events = [trigger.clone(), checkpoint.clone(), ordinary.clone()];
        RemoteEventWrites::from(events.as_mut_slice()).order()?;
        assert_eq!(events, [checkpoint, ordinary, trigger]);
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
                rotated_meta_records: EpochMetadataState::from(Vec::new()),
            },
        )?;
        let remote = vec![
            trigger.clone(),
            (
                checkpoint.id()?,
                VaultEvent::serialize_event_storage_yaml(&checkpoint)?,
            ),
        ];

        let visible = local
            .union_remote(LocalRemoteUnion {
                remote_events: &remote,
                store_id: STORE,
            })
            .map_err(LocalEventStoreRejection::into_cause)?;

        assert!(!visible.imported.contains(&trigger.0));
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
                .union_remote(LocalRemoteUnion {
                    remote_events: &remote,
                    store_id: STORE
                })
                .map_err(LocalEventStoreRejection::into_cause)?
                .imported
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn quarantines_an_incomplete_local_trigger_and_its_remote_descendant() -> EventResult<()> {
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
