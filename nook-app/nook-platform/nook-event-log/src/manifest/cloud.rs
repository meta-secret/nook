//! Native change feeds transport immutable event IDs without an Automerge
//! envelope. Reconstruct an independent addition for each verified address.
//! Provider credentials, cursors and signed events never enter the document.
use super::{
    MAX_CHANGES, ManifestAddition, ManifestChange, ManifestDigest, ManifestDocument,
    ManifestPlacement, ManifestPublisher,
};
use crate::{EventError, EventId, EventResult, PlacedNamespace, Sha256Hex};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Complete observed membership for a single authenticated provider target.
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
    observed: Option<Arc<Observed>>,
}

#[derive(Clone)]
struct Observed {
    target: Sha256Hex,
    placement: ManifestPlacement,
    partitions: BTreeMap<Partition, Arc<ManifestDocument>>,
    // Derived exclusively from Automerge root keys. Never hydrate from the
    // provider listing, cursors, or a local event store.
    materialized: BTreeSet<EventId>,
}

// A digest prefix yields at most 256 partitions, independent of input names.
// Bound even an adversarial concentration of actors in one document.
const MAX_PARTITION_ACTORS: u64 = 8192;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Partition([u8; 2]);

impl Partition {
    fn for_publisher(publisher: &ManifestPublisher) -> EventResult<Self> {
        publisher
            .0
            .as_str()
            .as_bytes()
            .first_chunk()
            .copied()
            .map(Self)
            .ok_or(EventError::InvalidManifestChange)
    }
}

impl CloudInventory {
    /// Stage only previously unseen additions. A provider omitting an
    /// admitted immutable event cannot silently authorize a smaller history.
    pub fn observe(&self, update: CloudInventoryUpdate<'_>) -> EventResult<Self> {
        if u64::try_from(update.ids.len()).map_err(|_| EventError::InvalidManifestChange)?
            > MAX_CHANGES
        {
            return Err(EventError::InvalidManifestChange);
        }
        let placement = ManifestPlacement(ManifestDigest(Sha256Hex::from_bytes(
            update.placement.root().as_bytes(),
        )));
        if let Some(prior) = &self.observed
            && (&prior.target != update.scope || prior.placement != placement)
        {
            return Err(EventError::InvalidManifestChange);
        }
        let empty = BTreeSet::new();
        let previous = self
            .observed
            .as_ref()
            .map_or(&empty, |prior| &prior.materialized);
        if !previous.is_subset(update.ids) {
            return Err(EventError::IncompleteEventManifest);
        }
        if self.observed.is_some() && previous == update.ids {
            return Ok(self.clone());
        }
        let mut observed = self
            .observed
            .as_deref()
            .cloned()
            .unwrap_or_else(|| Observed {
                target: update.scope.clone(),
                placement,
                partitions: BTreeMap::new(),
                materialized: BTreeSet::new(),
            });
        observed.extend(update.ids.difference(previous))?;
        if observed.materialized != *update.ids {
            return Err(EventError::IncompleteEventManifest);
        }
        Ok(Self {
            observed: Some(Arc::new(observed)),
        })
    }

    /// An unfiled namespace is valid only before any accepted event.
    pub fn require_empty(&self) -> EventResult<()> {
        if self
            .observed
            .as_ref()
            .is_some_and(|state| !state.partitions.is_empty())
        {
            return Err(EventError::IncompleteEventManifest);
        }
        Ok(())
    }

    /// The materialized Automerge root keys are the only membership index.
    #[must_use]
    pub fn event_ids(&self) -> BTreeSet<EventId> {
        self.observed
            .as_ref()
            .map_or_else(BTreeSet::new, |state| state.materialized.clone())
    }
}

impl Observed {
    fn extend<'a>(&mut self, additions: impl Iterator<Item = &'a EventId>) -> EventResult<()> {
        let mut groups = BTreeMap::<Partition, Vec<_>>::new();
        for event in additions {
            // An event's actor is independent of local arrival order and feed
            // batching. ManifestChange binds it to the exact placement.
            let publisher = ManifestPublisher(ManifestDigest(Sha256Hex::from_bytes(
                event.as_str().as_bytes(),
            )));
            let key = Partition::for_publisher(&publisher)?;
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
