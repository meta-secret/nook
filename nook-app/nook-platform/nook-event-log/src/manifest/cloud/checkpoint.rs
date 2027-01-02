//! Native restart cache. Only the authenticated local envelope may supply
//! this DTO. Provider bytes always go through canonical admission instead.
use super::{
    Arc, BTreeMap, BTreeSet, CloudInventory, CloudInventoryUpdate, EventError, EventId,
    EventResult, InventoryState, MAX_CHANGES, MAX_PARTITION_ACTORS, ManifestActorDigest,
    ManifestDigest, ManifestDocument, ManifestPartition, ManifestPlacement, ManifestPublisher,
    Observed, Sha256Hex,
};
use crate::{Base64EncodingError, DocumentError, ManifestError};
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
    prefix: ManifestPartition,
    checksum: Sha256Hex,
    document: String,
}

/// Oversized valid histories retain their rollback floor and restart cold.
pub enum CloudInventorySave {
    Ready(CloudInventoryCheckpoint),
    TooLarge,
}

impl CloudInventory {
    /// Save compact documents, without a second serialized membership index.
    pub fn bounded_checkpoint(&self) -> EventResult<CloudInventorySave> {
        self.save_with_budget(MAX_ENCODED_BYTES)
    }

    fn save_with_budget(&self, mut remaining: usize) -> EventResult<CloudInventorySave> {
        let InventoryState::Admitted(prior) = &self.state else {
            return Err(ManifestError::Uninitialized.into());
        };
        let mut partitions = Vec::with_capacity(prior.partitions.len());
        for (key, partition) in &prior.partitions {
            let bytes = partition.document.save_nocompress();
            if bytes.len() > MAX_SHARD_BYTES {
                return Ok(CloudInventorySave::TooLarge);
            }
            let Some(rest) = remaining.checked_sub(bytes.len().div_ceil(3) * 4) else {
                return Ok(CloudInventorySave::TooLarge);
            };
            remaining = rest;
            partitions.push(PartitionSnapshot {
                prefix: *key,
                checksum: Sha256Hex::from_bytes(&bytes),
                document: STANDARD.encode(bytes),
            });
        }
        Ok(CloudInventorySave::Ready(CloudInventoryCheckpoint {
            target: prior.target.clone(),
            placement: prior.placement.0.0.clone(),
            partitions,
        }))
    }

    /// Restore only after authenticating the local envelope. A cache miss or
    /// invalid cache never relaxes the independently admitted rollback floor.
    pub fn restore(
        checkpoint: CloudInventoryCheckpoint,
        expected: CloudInventoryUpdate<'_>,
    ) -> EventResult<Self> {
        let placement = ManifestPlacement::try_from(expected.placement)?;
        if checkpoint.target != *expected.scope
            || checkpoint.placement != placement.0.0
            || checkpoint.partitions.len() > MAX_SHARDS
            || u64::try_from(expected.ids.len()).map_err(ManifestError::Count)? > MAX_CHANGES
        {
            return Err(ManifestError::Checkpoint.into());
        }
        let mut remaining = MAX_ENCODED_BYTES;
        for partition in &checkpoint.partitions {
            remaining = remaining
                .checked_sub(partition.document.len())
                .ok_or(ManifestError::Checkpoint)?;
        }
        let mut partitions = BTreeMap::new();
        let mut materialized = BTreeSet::new();
        for snapshot in checkpoint.partitions {
            let key = snapshot.prefix;
            if partitions.contains_key(&key) {
                return Err(ManifestError::DuplicatePartition.into());
            }
            let verified = VerifiedPartition::try_from(snapshot)?;
            let partition = verified.restore(&placement)?;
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
            state: InventoryState::Admitted(Arc::new(Observed {
                target: checkpoint.target,
                placement,
                partitions,
                materialized,
            })),
        })
    }
}

/// The decoder accepts only a bounded document with a matching checksum.
struct VerifiedPartition {
    key: ManifestPartition,
    bytes: Vec<u8>,
}

impl TryFrom<PartitionSnapshot> for VerifiedPartition {
    type Error = EventError;
    fn try_from(snapshot: PartitionSnapshot) -> EventResult<Self> {
        if snapshot.document.is_empty() || snapshot.document.len() > MAX_SHARD_BYTES.div_ceil(3) * 4
        {
            return Err(ManifestError::PartitionSize.into());
        }
        let bytes = STANDARD
            .decode(snapshot.document)
            .map_err(Base64EncodingError::from)
            .map_err(ManifestError::Encoding)?;
        if bytes.len() > MAX_SHARD_BYTES || Sha256Hex::from_bytes(&bytes) != snapshot.checksum {
            return Err(ManifestError::PartitionChecksum.into());
        }
        Ok(Self {
            key: snapshot.prefix,
            bytes,
        })
    }
}

impl VerifiedPartition {
    fn restore(self, placement: &ManifestPlacement) -> EventResult<ManifestDocument> {
        let document = Automerge::load(&self.bytes)
            .map_err(DocumentError::from)
            .map_err(ManifestError::Load)?;
        let stats = document.stats();
        let count = stats.num_changes;
        if !(1..=MAX_PARTITION_ACTORS).contains(&count)
            || stats.num_ops != count
            || stats.num_actors != count
            || !document.get_missing_deps(&[]).is_empty()
            || u64::try_from(document.get_heads().len()).map_err(ManifestError::Count)? != count
        {
            return Err(ManifestError::Statistics.into());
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
                return Err(ManifestError::History.into());
            }
        }
        let mut actors = BTreeSet::new();
        for entry in document.map_range(ROOT, ..) {
            let event = EventId::parse(&entry.key)?;
            let ManifestActorDigest { digest, partition } = ManifestActorDigest::try_from(&event)?;
            let publisher = ManifestPublisher(ManifestDigest(digest));
            let ObjId::Id(1, actor, _) = entry.id() else {
                return Err(ManifestError::Entry.into());
            };
            event.verify_manifest_key(&entry.key)?;
            if entry.conflict
                || entry.value != ScalarValue::Boolean(true).into()
                || actor != publisher.actor(placement)
                || partition != self.key
                || !tips.contains_key(&actor)
                || !actors.insert(actor)
            {
                return Err(ManifestError::Entry.into());
            }
        }
        if actors.len() != tips.len()
            || u64::try_from(actors.len()).map_err(ManifestError::Count)? != count
        {
            return Err(ManifestError::Actors.into());
        }
        Ok(ManifestDocument {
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
    use nook_auth2::KeyringId;

    impl CloudInventory {
        fn checkpoint(&self) -> EventResult<CloudInventoryCheckpoint> {
            match self.bounded_checkpoint()? {
                CloudInventorySave::Ready(saved) => Ok(saved),
                CloudInventorySave::TooLarge => Err(ManifestError::Checkpoint.into()),
            }
        }
    }

    #[test]
    fn oversized_checkpoint_is_distinct_from_uninitialized_inventory() -> anyhow::Result<()> {
        let fixture = Fixture::small()?;
        let empty = CloudInventory::default();
        assert!(empty.bounded_checkpoint().is_err());
        let ready = empty.observe(CloudInventoryUpdate::from(&fixture))?;
        assert!(matches!(
            ready.save_with_budget(1)?,
            CloudInventorySave::TooLarge
        ));
        assert_eq!(ready.event_ids(), fixture.ids);
        Ok(())
    }

    struct Fixture {
        target: Sha256Hex,
        placement: PlacedNamespace,
        ids: BTreeSet<EventId>,
    }

    impl<'a> From<&'a Fixture> for CloudInventoryUpdate<'a> {
        fn from(fixture: &'a Fixture) -> Self {
            Self {
                scope: &fixture.target,
                placement: &fixture.placement,
                ids: &fixture.ids,
            }
        }
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                target: Sha256Hex::from_bytes(b"scoped account"),
                placement: PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?),
                ids: (0..1024)
                    .map(|n| EventId::from_sha256_hex(&format!("{n:064x}")))
                    .collect::<EventResult<_>>()?,
            })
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
        let cold = CloudInventory::default().observe(CloudInventoryUpdate::from(&fixture))?;
        let stored = serde_json::to_vec(&cold.checkpoint()?)?;
        let restored = CloudInventory::restore(
            serde_json::from_slice(&stored)?,
            CloudInventoryUpdate::from(&fixture),
        )?;
        assert_eq!(restored.event_ids(), fixture.ids);
        assert_eq!(serde_json::to_vec(&restored.checkpoint()?)?, stored);
        let additions = BTreeSet::from([EventId::from_sha256_hex(&"ff".repeat(32))?]);
        let batch = CloudInventoryUpdate {
            ids: &additions,
            ..CloudInventoryUpdate::from(&fixture)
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
            .observe(CloudInventoryUpdate::from(&fixture))?
            .checkpoint()?;
        let other = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijl")?);
        let wrong = CloudInventoryUpdate {
            placement: &other,
            ..CloudInventoryUpdate::from(&fixture)
        };
        assert!(CloudInventory::restore(saved.clone(), wrong).is_err());
        let mut swapped = saved.clone();
        swapped.placement = ManifestPlacement::try_from(&other)?.0.0;
        assert!(CloudInventory::restore(swapped, wrong).is_err());
        assert!(
            CloudInventory::restore(
                saved.clone(),
                CloudInventoryUpdate {
                    scope: &Sha256Hex::from_bytes(b"other"),
                    ..CloudInventoryUpdate::from(&fixture)
                }
            )
            .is_err()
        );
        assert!(
            CloudInventory::restore(
                saved.clone(),
                CloudInventoryUpdate {
                    ids: &BTreeSet::new(),
                    ..CloudInventoryUpdate::from(&fixture)
                }
            )
            .is_err()
        );
        let mut duplicate = saved.clone();
        duplicate.partitions.extend(saved.partitions.clone());
        assert!(CloudInventory::restore(duplicate, CloudInventoryUpdate::from(&fixture)).is_err());
        let mut missing = saved.clone();
        missing.partitions.clear();
        assert!(CloudInventory::restore(missing, CloudInventoryUpdate::from(&fixture)).is_err());
        let mut misplaced = saved;
        misplaced
            .partitions
            .first_mut()
            .ok_or(ManifestError::Checkpoint)?
            .prefix = serde_json::from_str("[0,0]")?;
        assert!(CloudInventory::restore(misplaced, CloudInventoryUpdate::from(&fixture)).is_err());
        Ok(())
    }

    #[test]
    fn even_a_correct_actor_cannot_restore_false_or_hidden_operations() -> anyhow::Result<()> {
        use automerge::transaction::Transactable;

        let fixture = Fixture::small()?;
        let key = fixture.ids.first().ok_or(ManifestError::Checkpoint)?;
        let actor = ManifestPublisher(ManifestDigest(ManifestActorDigest::try_from(key)?.digest))
            .actor(&ManifestPlacement::try_from(&fixture.placement)?);
        let mut document = Automerge::new().with_actor(actor.clone());
        for marker in [false, true] {
            let mut transaction = document.transaction();
            transaction.put(ROOT, key.as_str(), marker)?;
            transaction.commit();
            let mut saved = CloudInventory::default()
                .observe(CloudInventoryUpdate::from(&fixture))?
                .checkpoint()?;
            let shard = saved
                .partitions
                .first_mut()
                .ok_or(ManifestError::Checkpoint)?;
            let bytes = document.save_nocompress();
            shard.checksum = Sha256Hex::from_bytes(&bytes);
            shard.document = STANDARD.encode(bytes);
            assert!(CloudInventory::restore(saved, CloudInventoryUpdate::from(&fixture)).is_err());
        }
        let mut noncanonical = Automerge::new().with_actor(actor);
        let mut transaction = noncanonical.transaction();
        transaction.put(ROOT, format!(" {} ", key.as_str()), true)?;
        transaction.commit();
        let mut saved = CloudInventory::default()
            .observe(CloudInventoryUpdate::from(&fixture))?
            .checkpoint()?;
        let shard = saved
            .partitions
            .first_mut()
            .ok_or(ManifestError::Checkpoint)?;
        let bytes = noncanonical.save_nocompress();
        shard.checksum = Sha256Hex::from_bytes(&bytes);
        shard.document = STANDARD.encode(bytes);
        assert!(CloudInventory::restore(saved, CloudInventoryUpdate::from(&fixture)).is_err());
        Ok(())
    }

    #[test]
    fn restore_rejects_corruption_and_size_excess_before_document_reuse() -> anyhow::Result<()> {
        let fixture = Fixture::small()?;
        let saved = CloudInventory::default()
            .observe(CloudInventoryUpdate::from(&fixture))?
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
                .ok_or(ManifestError::Checkpoint)?;
            shard.document = malformed;
            shard.checksum = Sha256Hex::from_bytes(b"invalid");
            assert!(
                CloudInventory::restore(damaged, CloudInventoryUpdate::from(&fixture)).is_err()
            );
        }
        let mut oversized = saved;
        oversized.partitions = vec![
            oversized
                .partitions
                .pop()
                .ok_or(ManifestError::Checkpoint)?;
            MAX_SHARDS + 1
        ];
        assert!(CloudInventory::restore(oversized, CloudInventoryUpdate::from(&fixture)).is_err());
        Ok(())
    }
}
