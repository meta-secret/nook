//! Native change feeds transport immutable event IDs without an Automerge
//! envelope. Reconstruct an independent addition for each verified address.
//! Provider credentials, cursors and signed events never enter the document.
mod checkpoint;
use super::{
    MAX_CHANGES, ManifestAddition, ManifestChange, ManifestDigest, ManifestDocument,
    ManifestPlacement, ManifestPublisher,
};
use crate::location::NamespaceRoot;
use crate::{EventError, EventId, EventResult, PlacedNamespace, Sha256Hex};
pub use checkpoint::{CloudInventoryCheckpoint, CloudInventorySave};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};
use std::sync::Arc;

/// IDs bound to a single authenticated provider target.
#[derive(Clone, Copy)]
pub struct CloudInventoryUpdate<'a> {
    pub scope: &'a Sha256Hex,
    pub placement: &'a PlacedNamespace,
    pub ids: &'a BTreeSet<EventId>,
}

/// A native feed observation is staged until the signed graph is admitted.
/// Cloning leaves unmodified Automerge partitions shared with the old view.
#[derive(Clone, Default)]
pub struct CloudInventory {
    state: InventoryState,
}

#[derive(Clone, Default)]
enum InventoryState {
    #[default]
    Uninitialized,
    Admitted(Arc<Observed>),
}

#[derive(Clone)]
struct Observed {
    target: Sha256Hex,
    placement: ManifestPlacement,
    partitions: BTreeMap<ManifestPartition, Arc<ManifestDocument>>,
    // Derived exclusively from Automerge root keys. Never hydrate from the
    // provider listing, cursors, or a local event store.
    materialized: BTreeSet<EventId>,
}

// A digest prefix yields at most 256 partitions, independent of input names.
// Bound even an adversarial concentration of actors in one document.
const MAX_PARTITION_ACTORS: u64 = 8192;

/// Hash the canonical wire spelling without allocating an intermediate
/// string or reopening a validated identifier as bytes.
#[derive(Default)]
struct ManifestHasher(Sha256);

impl Write for ManifestHasher {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.update(text);
        Ok(())
    }
}

impl TryFrom<&PlacedNamespace> for ManifestPlacement {
    type Error = EventError;

    fn try_from(namespace: &PlacedNamespace) -> EventResult<Self> {
        let mut hasher = ManifestHasher::default();
        write!(hasher, "{}", NamespaceRoot::from(namespace))
            .map_err(|_| EventError::InvalidManifestChange)?;
        let digest = Sha256Hex::try_from(hex::encode(hasher.0.finalize()))?;
        Ok(Self(ManifestDigest(digest)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
struct ManifestPartition([u8; 2]);

/// The checkpoint partition and publisher derive from the same event address.
struct ManifestActorDigest {
    digest: Sha256Hex,
    partition: ManifestPartition,
}

impl TryFrom<&EventId> for ManifestActorDigest {
    type Error = EventError;

    fn try_from(event: &EventId) -> EventResult<Self> {
        let mut hasher = ManifestHasher::default();
        write!(hasher, "{event}").map_err(|_| EventError::InvalidManifestChange)?;
        let encoded = hex::encode(hasher.0.finalize());
        let prefix = encoded
            .as_bytes()
            .first_chunk()
            .copied()
            .ok_or(EventError::InvalidManifestChange)?;
        Ok(Self {
            digest: Sha256Hex::try_from(encoded)?,
            partition: ManifestPartition(prefix),
        })
    }
}

enum InventoryEvidence<'a> {
    CompleteListing(CloudInventoryUpdate<'a>),
    VerifiedWrites(CloudInventoryUpdate<'a>),
}

/// A listing must account for the entire admitted history. A verified
/// write batch only needs to be present in the resulting materialization.
struct StagedInventory<'a> {
    observed: Arc<Observed>,
    evidence: InventoryEvidence<'a>,
}

impl TryFrom<StagedInventory<'_>> for CloudInventory {
    type Error = EventError;

    fn try_from(staged: StagedInventory<'_>) -> EventResult<Self> {
        let StagedInventory { observed, evidence } = staged;
        match evidence {
            InventoryEvidence::CompleteListing(change) if observed.materialized != *change.ids => {
                Err(EventError::IncompleteEventManifest)
            }
            InventoryEvidence::VerifiedWrites(change)
                if !change.ids.is_subset(&observed.materialized) =>
            {
                Err(EventError::IncompleteEventManifest)
            }
            InventoryEvidence::CompleteListing(_) | InventoryEvidence::VerifiedWrites(_) => {
                Ok(Self {
                    state: InventoryState::Admitted(observed),
                })
            }
        }
    }
}

impl CloudInventory {
    /// Confirm the staged target, placement and complete history after a write.
    /// The receipt cannot initialize a new inventory or add missing entries.
    pub fn confirm(self, update: CloudInventoryUpdate<'_>) -> EventResult<Self> {
        let InventoryState::Admitted(observed) = &self.state else {
            return Err(EventError::InvalidManifestChange);
        };
        if &observed.target != update.scope
            || observed.placement != ManifestPlacement::try_from(update.placement)?
            || &observed.materialized != update.ids
        {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(self)
    }

    /// Stage only previously unseen additions. A provider omitting an
    /// admitted immutable event cannot silently authorize a smaller history.
    pub fn observe(&self, update: CloudInventoryUpdate<'_>) -> EventResult<Self> {
        self.stage(InventoryEvidence::CompleteListing(update))?
            .try_into()
    }

    /// A verified write batch need not repeat the whole provider listing.
    pub fn append(&self, update: CloudInventoryUpdate<'_>) -> EventResult<Self> {
        self.stage(InventoryEvidence::VerifiedWrites(update))?
            .try_into()
    }

    fn stage<'a>(&self, evidence: InventoryEvidence<'a>) -> EventResult<StagedInventory<'a>> {
        let (InventoryEvidence::CompleteListing(update)
        | InventoryEvidence::VerifiedWrites(update)) = &evidence;
        if u64::try_from(update.ids.len()).map_err(|_| EventError::InvalidManifestChange)?
            > MAX_CHANGES
        {
            return Err(EventError::InvalidManifestChange);
        }
        let placement = ManifestPlacement::try_from(update.placement)?;
        let mut observed = match &self.state {
            InventoryState::Uninitialized => Arc::new(Observed {
                target: update.scope.clone(),
                placement,
                partitions: BTreeMap::new(),
                materialized: BTreeSet::new(),
            }),
            InventoryState::Admitted(prior)
                if &prior.target != update.scope || prior.placement != placement =>
            {
                return Err(EventError::InvalidManifestChange);
            }
            InventoryState::Admitted(prior) => Arc::clone(prior),
        };
        match evidence {
            InventoryEvidence::CompleteListing(_)
                if !observed.materialized.is_subset(update.ids) =>
            {
                return Err(EventError::IncompleteEventManifest);
            }
            InventoryEvidence::CompleteListing(_) | InventoryEvidence::VerifiedWrites(_) => {}
        }
        let additions = update
            .ids
            .iter()
            .filter(|id| !observed.materialized.contains(*id))
            .collect::<Vec<_>>();
        let [_, ..] = additions.as_slice() else {
            return Ok(StagedInventory { observed, evidence });
        };
        Arc::make_mut(&mut observed).extend(additions.into_iter())?;
        Ok(StagedInventory { observed, evidence })
    }

    pub fn require_empty(&self) -> EventResult<()> {
        match &self.state {
            InventoryState::Admitted(view) if !view.partitions.is_empty() => {
                Err(EventError::IncompleteEventManifest)
            }
            InventoryState::Admitted(_) | InventoryState::Uninitialized => Ok(()),
        }
    }

    /// The materialized Automerge root keys are the only membership index.
    #[must_use]
    pub fn event_ids(&self) -> BTreeSet<EventId> {
        match &self.state {
            InventoryState::Uninitialized => BTreeSet::new(),
            InventoryState::Admitted(state) => state.materialized.clone(),
        }
    }
}

impl Observed {
    fn extend<'a>(&mut self, additions: impl Iterator<Item = &'a EventId>) -> EventResult<()> {
        let mut groups = BTreeMap::<ManifestPartition, Vec<_>>::new();
        let count = u64::try_from(self.materialized.len())
            .map_err(|_| EventError::InvalidManifestChange)?;
        for (count, event) in (count..).zip(additions) {
            if count >= MAX_CHANGES {
                return Err(EventError::InvalidManifestChange);
            }
            // An event's actor is independent of local arrival order and feed
            // batching. ManifestChange binds it to the exact placement.
            let ManifestActorDigest {
                digest,
                partition: key,
            } = ManifestActorDigest::try_from(event)?;
            let publisher = ManifestPublisher(ManifestDigest(digest));
            let group = groups.entry(key).or_default();
            let prior = self.partitions.get(&key).map_or(0, |doc| doc.count);
            let pending =
                u64::try_from(group.len()).map_err(|_| EventError::InvalidManifestChange)?;
            if prior + pending >= MAX_PARTITION_ACTORS {
                return Err(EventError::InvalidManifestChange);
            }
            group.push((event, publisher));
        }
        for (key, entries) in groups {
            let partition = Arc::make_mut(self.partitions.entry(key).or_default());
            for batch in entries.chunks(512) {
                let changes = batch
                    .iter()
                    .map(|(event, publisher)| {
                        ManifestChange::build(ManifestAddition {
                            placement: &self.placement,
                            publisher,
                            prior: None,
                            event,
                        })
                    })
                    .collect::<EventResult<Vec<_>>>()?;
                partition.apply_batch(changes)?;
            }
            // Additions are immutable. Refresh only the touched partition's
            // materialized keys, keeping all other documents shared.
            for key in partition.event_keys() {
                self.materialized.insert(key?);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_auth2::{KeyringId, StoreId};

    struct Feed {
        scope: Sha256Hex,
        placed: PlacedNamespace,
    }

    impl Feed {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                scope: Sha256Hex::from_bytes(b"native target"),
                placed: PlacedNamespace::keyring_log(KeyringId::parse("idn_abcdefghijk")?),
            })
        }

        fn stage(
            &self,
            prior: &CloudInventory,
            ids: &BTreeSet<EventId>,
        ) -> EventResult<CloudInventory> {
            prior.observe(CloudInventoryUpdate {
                scope: &self.scope,
                placement: &self.placed,
                ids,
            })
        }
    }

    impl CloudInventory {
        fn observed_state(&self) -> anyhow::Result<&Arc<Observed>> {
            let InventoryState::Admitted(view) = &self.state else {
                anyhow::bail!("observation missing");
            };
            Ok(view)
        }
    }

    #[test]
    fn verified_writes_stage_only_new_members_without_authorizing_listing_omissions()
    -> anyhow::Result<()> {
        let feed = Feed::new()?;
        let first = BTreeSet::from([EventId::from_sha256_hex(&"aa".repeat(32))?]);
        let next = BTreeSet::from([EventId::from_sha256_hex(&"bb".repeat(32))?]);
        let admitted = feed.stage(&CloudInventory::default(), &first)?;
        let batch = CloudInventoryUpdate {
            scope: &feed.scope,
            placement: &feed.placed,
            ids: &next,
        };
        assert!(admitted.observe(batch).is_err());
        let staged = admitted.append(batch)?;
        assert_eq!(admitted.event_ids(), first);
        assert_eq!(staged.event_ids(), first.union(&next).cloned().collect());
        assert!(Arc::ptr_eq(
            staged.observed_state()?,
            staged.append(batch)?.observed_state()?
        ));
        assert!(
            staged
                .append(CloudInventoryUpdate {
                    scope: &Sha256Hex::from_bytes(b"other account"),
                    ..batch
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn independent_cloud_order_and_batches_produce_the_same_automerge_heads() -> anyhow::Result<()>
    {
        let feed = Feed::new()?;
        let ids = (0..1024)
            .map(|n| EventId::from_sha256_hex(&format!("{n:064x}")))
            .collect::<EventResult<BTreeSet<_>>>()?;
        let cold = feed.stage(&CloudInventory::default(), &ids)?;
        let suffix = ids.iter().rev().take(500).cloned().collect::<BTreeSet<_>>();
        let partial = feed.stage(&CloudInventory::default(), &suffix)?;
        let warm = feed.stage(&partial, &ids)?;
        assert_eq!(partial.event_ids(), suffix);
        assert_eq!(cold.event_ids(), ids);
        assert_eq!(warm.event_ids(), ids);
        let expected = cold.observed_state()?;
        let actual = warm.observed_state()?;
        assert_eq!(expected.partitions.len(), actual.partitions.len());
        for (key, doc) in &expected.partitions {
            let replica = actual
                .partitions
                .get(key)
                .ok_or_else(|| anyhow::anyhow!("missing partition"))?;
            assert_eq!(doc.document.get_heads(), replica.document.get_heads());
            assert_eq!(doc.event_ids()?, replica.event_ids()?);
            assert_eq!(doc.document.get_heads().len(), doc.event_ids()?.len());
        }

        let replay = feed.stage(&warm, &ids)?;
        assert!(Arc::ptr_eq(actual, replay.observed_state()?));
        let mut extended = ids.clone();
        extended.insert(EventId::from_sha256_hex(&"ff".repeat(32))?);
        let advanced = feed.stage(&warm, &extended)?;
        assert_eq!(advanced.event_ids(), extended);
        assert_eq!(warm.event_ids(), ids);
        let next = advanced.observed_state()?;
        let changed = next
            .partitions
            .iter()
            .filter(|(key, doc)| {
                !actual
                    .partitions
                    .get(key)
                    .is_some_and(|old| Arc::ptr_eq(old, doc))
            })
            .count();
        assert_eq!(changed, 1);
        Ok(())
    }

    #[test]
    fn a_partial_feed_or_different_placement_cannot_replace_admitted_membership()
    -> anyhow::Result<()> {
        let mut feed = Feed::new()?;
        let original = EventId::from_sha256_hex(&"11".repeat(32))?;
        let replacement = EventId::from_sha256_hex(&"22".repeat(32))?;
        let ids = BTreeSet::from([original]);
        let empty = feed.stage(&CloudInventory::default(), &BTreeSet::new())?;
        empty.require_empty()?;
        let accepted = feed.stage(&empty, &ids)?;
        assert!(accepted.require_empty().is_err());
        assert!(feed.stage(&accepted, &BTreeSet::new()).is_err());
        assert!(
            feed.stage(&accepted, &BTreeSet::from([replacement]))
                .is_err()
        );
        feed.placed = PlacedNamespace::vault(
            feed.placed.keyring().clone(),
            StoreId::parse("store_abcdefghijk")?,
        );
        assert!(feed.stage(&accepted, &ids).is_err());
        let mut changed_target = Feed::new()?;
        changed_target.scope = Sha256Hex::from_bytes(b"other provider");
        assert!(changed_target.stage(&accepted, &ids).is_err());
        assert_eq!(accepted.event_ids(), ids);
        Ok(())
    }
}
