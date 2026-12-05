//! Native restart cache. Only the authenticated local envelope may supply
//! this DTO. Provider bytes always go through canonical admission instead.
use super::{
    Arc, BTreeMap, BTreeSet, CloudInventory, CloudInventoryUpdate, EventError, EventId,
    EventResult, MAX_CHANGES, MAX_PARTITION_ACTORS, ManifestDocument, ManifestPlacement,
    ManifestPublisher, Observed, Partition, Sha256Hex,
};
use automerge::{Automerge, ObjId, ROOT, ReadDoc, ScalarValue};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

const MAX_SHARD_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENCODED_BYTES: usize = 16 * 1024 * 1024;
const MAX_SHARDS: usize = 256;

/// Opaque local cache. Deserialization does not invoke the Automerge decoder.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloudInventoryCheckpoint {
    target: Sha256Hex,
    placement: Sha256Hex,
    partitions: Vec<PartitionSnapshot>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartitionSnapshot {
    prefix: [u8; 2],
    checksum: Sha256Hex,
    document: String,
}

impl CloudInventory {
    /// Save compact documents, without a second serialized membership index.
    pub fn checkpoint(&self) -> EventResult<CloudInventoryCheckpoint> {
        let prior = self
            .observed
            .as_ref()
            .ok_or(EventError::InvalidManifestChange)?;
        let mut partitions = Vec::with_capacity(prior.partitions.len());
        let mut remaining = MAX_ENCODED_BYTES;
        for (key, partition) in &prior.partitions {
            let snapshot = partition.checkpoint(*key)?;
            remaining = remaining
                .checked_sub(snapshot.document.len())
                .ok_or(EventError::InvalidManifestChange)?;
            partitions.push(snapshot);
        }
        Ok(CloudInventoryCheckpoint {
            target: prior.target.clone(),
            placement: prior.placement.0.0.clone(),
            partitions,
        })
    }

    /// Restore only after authenticating the local envelope. A cache miss or
    /// invalid cache never relaxes the independently admitted rollback floor.
    pub fn restore(
        checkpoint: CloudInventoryCheckpoint,
        expected: CloudInventoryUpdate<'_>,
    ) -> EventResult<Self> {
        let placement = ManifestPlacement::for_namespace(expected.placement);
        if checkpoint.target != *expected.scope
            || checkpoint.placement != placement.0.0
            || checkpoint.partitions.len() > MAX_SHARDS
            || u64::try_from(expected.ids.len()).map_err(|_| EventError::InvalidManifestChange)?
                > MAX_CHANGES
        {
            return Err(EventError::InvalidManifestChange);
        }
        let mut remaining = MAX_ENCODED_BYTES;
        for partition in &checkpoint.partitions {
            remaining = remaining
                .checked_sub(partition.document.len())
                .ok_or(EventError::InvalidManifestChange)?;
        }
        let mut partitions = BTreeMap::new();
        let mut materialized = BTreeSet::new();
        for snapshot in checkpoint.partitions {
            let key = Partition(snapshot.prefix);
            if partitions.contains_key(&key) {
                return Err(EventError::InvalidManifestChange);
            }
            let partition = ManifestDocument::restore(snapshot, &placement)?;
            for event in partition.event_keys() {
                let id = event?;
                if !expected.ids.contains(&id) || !materialized.insert(id) {
                    return Err(EventError::IncompleteEventManifest);
                }
            }
            partitions.insert(key, Arc::new(partition));
        }
        if materialized != *expected.ids {
            return Err(EventError::IncompleteEventManifest);
        }
        Ok(Self {
            observed: Some(Arc::new(Observed {
                target: checkpoint.target,
                placement,
                partitions,
                materialized,
            })),
        })
    }
}

impl ManifestDocument {
    fn checkpoint(&self, key: Partition) -> EventResult<PartitionSnapshot> {
        let bytes = self.document.save_nocompress();
        if bytes.len() > MAX_SHARD_BYTES {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(PartitionSnapshot {
            prefix: key.0,
            checksum: Sha256Hex::from_bytes(&bytes),
            document: STANDARD.encode(bytes),
        })
    }

    fn restore(snapshot: PartitionSnapshot, placement: &ManifestPlacement) -> EventResult<Self> {
        if snapshot.document.is_empty() || snapshot.document.len() > MAX_SHARD_BYTES.div_ceil(3) * 4
        {
            return Err(EventError::InvalidManifestChange);
        }
        let bytes = STANDARD
            .decode(snapshot.document)
            .map_err(|_| EventError::InvalidManifestChange)?;
        if bytes.len() > MAX_SHARD_BYTES || Sha256Hex::from_bytes(&bytes) != snapshot.checksum {
            return Err(EventError::InvalidManifestChange);
        }
        let document = Automerge::load(&bytes).map_err(|_| EventError::InvalidManifestChange)?;
        let stats = document.stats();
        let count = stats.num_changes;
        if !(1..=MAX_PARTITION_ACTORS).contains(&count)
            || stats.num_ops != count
            || stats.num_actors != count
            || !document.get_missing_deps(&[]).is_empty()
            || u64::try_from(document.get_heads().len()).ok() != Some(count)
        {
            return Err(EventError::InvalidManifestChange);
        }
        // Independent additions must all be heads, with one visible true
        // marker and one operation per scoped event-derived actor.
        let mut tips = BTreeMap::new();
        for change in document.get_changes_meta(&[]) {
            if change.seq != 1
                || change.start_op != 1
                || change.max_op != 1
                || !change.deps.is_empty()
                || change.timestamp != 0
                || change.message.is_some()
                || change.author.is_some()
                || !change.extra.is_empty()
                || tips
                    .insert(change.actor.into_owned(), (change.hash, 1))
                    .is_some()
            {
                return Err(EventError::InvalidManifestChange);
            }
        }
        let mut actors = BTreeSet::new();
        for entry in document.map_range(ROOT, ..) {
            let event = EventId::parse(&entry.key)?;
            let publisher = ManifestPublisher::for_event(&event);
            let ObjId::Id(1, actor, _) = entry.id() else {
                return Err(EventError::InvalidManifestChange);
            };
            if entry.conflict
                || entry.value != ScalarValue::Boolean(true).into()
                || actor != publisher.actor(placement)
                || Partition::for_publisher(&publisher)?.0 != snapshot.prefix
                || !tips.contains_key(&actor)
                || !actors.insert(actor)
            {
                return Err(EventError::InvalidManifestChange);
            }
        }
        if actors.len() != tips.len() || u64::try_from(actors.len()).ok() != Some(count) {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(Self {
            document,
            placement: Some(placement.clone()),
            tips,
            count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlacedNamespace;
    use nook_auth2::IdentityId;

    struct Fixture {
        target: Sha256Hex,
        placement: PlacedNamespace,
        ids: BTreeSet<EventId>,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                target: Sha256Hex::from_bytes(b"scoped account"),
                placement: PlacedNamespace::identity_log(IdentityId::parse("idn_abcdefghijk")?),
                ids: (0..1024)
                    .map(|n| EventId::from_sha256_hex(&format!("{n:064x}")))
                    .collect::<EventResult<_>>()?,
            })
        }

        fn update(&self) -> CloudInventoryUpdate<'_> {
            CloudInventoryUpdate {
                scope: &self.target,
                placement: &self.placement,
                ids: &self.ids,
            }
        }

        fn small() -> anyhow::Result<Self> {
            let mut fixture = Self::new()?;
            fixture.ids = fixture.ids.into_iter().take(1).collect();
            Ok(fixture)
        }
    }

    #[test]
    fn checkpoint_restores_heads_and_supports_a_new_suffix_without_replaying_the_feed()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let cold = CloudInventory::default().observe(fixture.update())?;
        let stored = serde_json::to_vec(&cold.checkpoint()?)?;
        let restored = CloudInventory::restore(serde_json::from_slice(&stored)?, fixture.update())?;
        assert_eq!(restored.event_ids(), fixture.ids);
        assert_eq!(serde_json::to_vec(&restored.checkpoint()?)?, stored);
        let additions = BTreeSet::from([EventId::from_sha256_hex(&"ff".repeat(32))?]);
        let batch = CloudInventoryUpdate {
            ids: &additions,
            ..fixture.update()
        };
        let warm = restored.append(batch)?;
        assert_eq!(
            serde_json::to_vec(&warm.checkpoint()?)?,
            serde_json::to_vec(&cold.append(batch)?.checkpoint()?)?
        );
        assert_eq!(restored.event_ids(), fixture.ids);
        Ok(())
    }

    #[test]
    fn restore_binds_scope_placement_shards_and_complete_membership() -> anyhow::Result<()> {
        let fixture = Fixture::small()?;
        let saved = CloudInventory::default()
            .observe(fixture.update())?
            .checkpoint()?;
        let other = PlacedNamespace::identity_log(IdentityId::parse("idn_abcdefghijl")?);
        let wrong = CloudInventoryUpdate {
            placement: &other,
            ..fixture.update()
        };
        assert!(CloudInventory::restore(saved.clone(), wrong).is_err());
        let mut swapped = saved.clone();
        swapped.placement = ManifestPlacement::for_namespace(&other).0.0;
        assert!(CloudInventory::restore(swapped, wrong).is_err());
        assert!(
            CloudInventory::restore(
                saved.clone(),
                CloudInventoryUpdate {
                    scope: &Sha256Hex::from_bytes(b"other"),
                    ..fixture.update()
                }
            )
            .is_err()
        );
        assert!(
            CloudInventory::restore(
                saved.clone(),
                CloudInventoryUpdate {
                    ids: &BTreeSet::new(),
                    ..fixture.update()
                }
            )
            .is_err()
        );
        let mut duplicate = saved.clone();
        duplicate.partitions.extend(saved.partitions.clone());
        assert!(CloudInventory::restore(duplicate, fixture.update()).is_err());
        let mut missing = saved.clone();
        missing.partitions.clear();
        assert!(CloudInventory::restore(missing, fixture.update()).is_err());
        let mut misplaced = saved;
        misplaced
            .partitions
            .first_mut()
            .ok_or(EventError::InvalidManifestChange)?
            .prefix = [0, 0];
        assert!(CloudInventory::restore(misplaced, fixture.update()).is_err());
        Ok(())
    }

    #[test]
    fn restore_rejects_corruption_and_size_excess_before_document_reuse() -> anyhow::Result<()> {
        let fixture = Fixture::small()?;
        let saved = CloudInventory::default()
            .observe(fixture.update())?
            .checkpoint()?;
        for malformed in [
            "!".to_owned(),
            STANDARD.encode(b"invalid"),
            "A".repeat(MAX_SHARD_BYTES.div_ceil(3) * 4 + 1),
        ] {
            let mut damaged = saved.clone();
            let shard = damaged
                .partitions
                .first_mut()
                .ok_or(EventError::InvalidManifestChange)?;
            shard.document = malformed;
            shard.checksum = Sha256Hex::from_bytes(b"invalid");
            assert!(CloudInventory::restore(damaged, fixture.update()).is_err());
        }
        let mut oversized = saved;
        oversized.partitions = vec![
            oversized
                .partitions
                .pop()
                .ok_or(EventError::InvalidManifestChange)?;
            MAX_SHARDS + 1
        ];
        assert!(CloudInventory::restore(oversized, fixture.update()).is_err());
        Ok(())
    }
}
