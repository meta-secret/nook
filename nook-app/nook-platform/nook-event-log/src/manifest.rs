//! Append-only discovery metadata. Only locally constructed Automerge changes
//! enter a document. The signed event graphs still authorize every event.
mod cloud;
pub use cloud::{
    CloudInventory, CloudInventoryCheckpoint, CloudInventorySave, CloudInventoryUpdate,
};

use crate::{EventError, EventId, EventResult, Sha256Hex};
use automerge::ObjId;
use automerge::legacy::{Key, ObjectId, Op, OpType, SortedVec};
use automerge::{
    ActorId, Automerge, Change, ChangeHash, ExpandedChange, ROOT, ReadDoc, ScalarValue,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

const MAX_CHANGES: u64 = 1_000_000;

/// The manifest wire requires lowercase, unpadded SHA-256 digests.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
struct ManifestDigest(Sha256Hex);

impl ManifestDigest {
    fn parse(raw: &str) -> EventResult<Self> {
        let digest = Sha256Hex::parse(raw).map_err(|_| EventError::InvalidManifestChange)?;
        if raw != digest.as_str() || raw.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(Self(digest))
    }

    fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The exact identity or vault path bound by a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestPlacement(ManifestDigest);

impl ManifestPlacement {
    pub fn parse(raw: &str) -> EventResult<Self> {
        ManifestDigest::parse(raw).map(Self)
    }
}

/// The publisher slot within its placement, independent of credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestPublisher(ManifestDigest);

impl ManifestPublisher {
    pub fn parse(raw: &str) -> EventResult<Self> {
        ManifestDigest::parse(raw).map(Self)
    }
}

/// A publisher commits precisely one event key per change.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "WireHead")]
pub struct ManifestHead {
    hash: ManifestDigest,
    sequence: NonZeroU64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireHead {
    hash: String,
    sequence: NonZeroU64,
}

impl TryFrom<WireHead> for ManifestHead {
    type Error = EventError;
    fn try_from(value: WireHead) -> EventResult<Self> {
        if value.sequence.get() > MAX_CHANGES {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(Self {
            hash: ManifestDigest::parse(&value.hash)?,
            sequence: value.sequence,
        })
    }
}

impl ManifestHead {
    #[must_use]
    pub fn hash(&self) -> &str {
        self.hash.as_str()
    }
}

/// Inputs to a single immutable addition. Digests are lowercase SHA-256 hex.
#[derive(Clone, Copy)]
pub struct ManifestAddition<'a> {
    pub placement: &'a ManifestPlacement,
    pub publisher: &'a ManifestPublisher,
    pub prior: Option<&'a ManifestHead>,
    pub event: &'a EventId,
}

/// A canonical addition. No parser for provider-supplied Automerge bytes is
/// exposed. Callers compare the wire image with the reconstructed addition.
#[derive(Debug, Clone)]
pub struct ManifestChange {
    placement: ManifestPlacement,
    event: EventId,
    head: ManifestHead,
    change: Change,
}

impl ManifestPublisher {
    fn actor(&self, placement: &ManifestPlacement) -> ActorId {
        let digest = Sha256::new()
            .chain_update(b"nook:manifest:automerge:v1:")
            .chain_update(placement.0.as_str())
            .chain_update(self.0.as_str())
            .finalize();
        ActorId::from(digest.as_slice())
    }
}

impl ManifestChange {
    pub fn build(input: ManifestAddition<'_>) -> EventResult<Self> {
        if EventId::parse(input.event.as_str())? != *input.event {
            return Err(EventError::InvalidManifestChange);
        }
        let (sequence, deps) = match input.prior {
            None => (NonZeroU64::MIN, Vec::new()),
            Some(prior) => {
                let next = prior
                    .sequence
                    .checked_add(1)
                    .filter(|seq| seq.get() <= MAX_CHANGES)
                    .ok_or(EventError::InvalidManifestChange)?;
                let dep = prior
                    .hash()
                    .parse::<ChangeHash>()
                    .map_err(|_| EventError::InvalidManifestChange)?;
                (next, vec![dep])
            }
        };
        // A single deterministic map addition can be encoded without
        // replaying the publisher prefix. No clock, random actor, author,
        // compression or provider-controlled operation enters the change.
        let change = Change::from(ExpandedChange {
            operations: vec![Op {
                action: OpType::Put(ScalarValue::Boolean(true)),
                obj: ObjectId::Root,
                key: Key::Map(input.event.as_str().into()),
                pred: SortedVec::new(),
                insert: false,
            }],
            actor_id: input.publisher.actor(input.placement),
            hash: None,
            seq: sequence.get(),
            start_op: sequence,
            time: 0,
            message: None,
            deps,
            extra_bytes: Vec::new(),
            author: None,
        });
        Ok(Self {
            placement: input.placement.to_owned(),
            event: input.event.clone(),
            head: ManifestHead {
                hash: ManifestDigest::parse(&change.hash().to_string())?,
                sequence,
            },
            change,
        })
    }

    #[must_use]
    pub fn head(&self) -> &ManifestHead {
        &self.head
    }

    #[must_use]
    pub fn encoded(&self) -> String {
        STANDARD.encode(self.change.raw_bytes())
    }
}

/// The document owns convergence. Publisher tips protect actor sequence and
/// continuity before a batch reaches Automerge's pending-change queue.
#[derive(Clone, Default)]
pub struct ManifestDocument {
    document: Automerge,
    placement: Option<ManifestPlacement>,
    tips: BTreeMap<ActorId, (ChangeHash, u64)>,
    count: u64,
}

impl ManifestDocument {
    /// Supply each publisher's suffix oldest first. Different publishers may
    /// be interleaved. Replaying the exact same change is idempotent.
    pub fn apply(mut self, changes: impl IntoIterator<Item = ManifestChange>) -> EventResult<Self> {
        let mut changes = changes.into_iter();
        loop {
            let batch = changes.by_ref().take(512).collect::<Vec<_>>();
            if batch.is_empty() {
                break;
            }
            self.apply_batch(batch)?;
        }
        Ok(self)
    }

    fn apply_batch(&mut self, additions: Vec<ManifestChange>) -> EventResult<()> {
        let mut batch = Vec::new();
        let mut pending = BTreeSet::new();
        let mut claims = BTreeSet::new();
        for addition in additions {
            if self
                .placement
                .as_ref()
                .is_some_and(|scope| scope != &addition.placement)
            {
                return Err(EventError::InvalidManifestChange);
            }
            self.placement.get_or_insert(addition.placement);
            let change = addition.change;
            let hash = change.hash();
            if self.document.get_change_meta_by_hash(&hash).is_some() || !pending.insert(hash) {
                continue;
            }
            let actor = change.actor_id();
            let expected = self.tips.get(actor).copied();
            let deps = expected.map(|(hash, _)| hash);
            if change.deps() != deps.as_slice()
                || change.seq() != expected.map_or(1, |(_, seq)| seq + 1)
                || self.count >= MAX_CHANGES
                || !claims.insert((actor.clone(), addition.event.clone()))
                || self
                    .document
                    .get_all(ROOT, addition.event.as_str())
                    .map_err(|_| EventError::InvalidManifestChange)?
                    .iter()
                    .any(|(_, op)| matches!(op,ObjId::Id(_,publisher,_) if publisher == actor))
            {
                return Err(EventError::InvalidManifestChange);
            }
            self.tips.insert(actor.clone(), (hash, change.seq()));
            self.count += 1;
            batch.push(change);
        }
        if !batch.is_empty() {
            self.document
                .apply_changes(batch)
                .map_err(|_| EventError::InvalidManifestChange)?;
            if !self.document.get_missing_deps(&[]).is_empty()
                || self
                    .document
                    .get_heads()
                    .into_iter()
                    .collect::<BTreeSet<_>>()
                    != self.tips.values().map(|(hash, _)| *hash).collect()
            {
                return Err(EventError::InvalidManifestChange);
            }
        }
        Ok(())
    }

    pub fn event_ids(&self) -> EventResult<BTreeSet<EventId>> {
        self.event_keys().collect()
    }

    fn event_keys(&self) -> impl Iterator<Item = EventResult<EventId>> + '_ {
        self.document.keys(ROOT).map(|key| EventId::parse(&key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use automerge::transaction::Transactable;
    use serde_json::json;

    struct Publisher {
        scope: ManifestPlacement,
        actor: ManifestPublisher,
    }

    impl Publisher {
        fn new(actor: &str) -> EventResult<Self> {
            Ok(Self {
                scope: ManifestPlacement::parse(&"ab".repeat(32))?,
                actor: ManifestPublisher::parse(&actor.repeat(32))?,
            })
        }
        fn add(
            &self,
            event: &EventId,
            prior: Option<&ManifestHead>,
        ) -> EventResult<ManifestChange> {
            ManifestChange::build(ManifestAddition {
                placement: &self.scope,
                publisher: &self.actor,
                prior,
                event,
            })
        }
    }

    #[test]
    fn canonical_bytes_match_native_automerge_transactions() -> anyhow::Result<()> {
        let publisher = Publisher::new("11")?;
        let one = publisher.add(&EventId::from_sha256_hex(&"55".repeat(32))?, None)?;
        let two = publisher.add(
            &EventId::from_sha256_hex(&"66".repeat(32))?,
            Some(one.head()),
        )?;
        assert_eq!(
            one.change.actor_id().to_hex_string(),
            "a8186129246240e1f579be7c24002bc6ef9bbeb1d438040c7acbed2941e14089"
        );
        let mut doc = Automerge::new().with_actor(one.change.actor_id().clone());
        for addition in [one, two] {
            let mut txn = doc.transaction();
            txn.put(ROOT, addition.event.as_str(), true)?;
            let (head, _) = txn.commit();
            let hash = head.ok_or_else(|| anyhow::anyhow!("change missing"))?;
            assert_eq!(hash.to_string(), addition.head().hash());
            let change = doc
                .get_change_by_hash(&hash)
                .ok_or_else(|| anyhow::anyhow!("change missing"))?;
            assert_eq!(STANDARD.encode(change.raw_bytes()), addition.encoded());
            assert!(addition.encoded().len() < 512);
        }
        Ok(())
    }

    #[test]
    fn independent_publishers_converge_and_can_relay_the_same_event() -> anyhow::Result<()> {
        let laptop = Publisher::new("11")?;
        let phone = Publisher::new("22")?;
        let shared = EventId::from_sha256_hex(&"aa".repeat(32))?;
        let left = EventId::from_sha256_hex(&"bb".repeat(32))?;
        let right = EventId::from_sha256_hex(&"cc".repeat(32))?;
        let a = laptop.add(&shared, None)?;
        let b = phone.add(&shared, None)?;
        let c = laptop.add(&left, Some(a.head()))?;
        let d = phone.add(&right, Some(b.head()))?;
        let cold =
            ManifestDocument::default().apply([a.clone(), b.clone(), c.clone(), d.clone()])?;
        let warm = ManifestDocument::default()
            .apply([b.clone(), d.clone()])?
            .apply([a.clone(), c.clone()])?;
        assert_eq!(cold.document.get_heads(), warm.document.get_heads());
        assert_eq!(cold.document.get_all(ROOT, shared.as_str())?.len(), 2);
        // A second publisher may relay a key, but neither can claim it
        // again later, regardless of which concurrent scalar sorts first.
        for repeated in [
            laptop.add(&shared, Some(c.head()))?,
            phone.add(&shared, Some(d.head()))?,
        ] {
            assert!(warm.clone().apply([repeated]).is_err());
        }
        assert_eq!(cold.event_ids()?, BTreeSet::from([shared, left, right]));
        assert_eq!(warm.apply([a, b, c, d])?.event_ids()?, cold.event_ids()?);
        Ok(())
    }

    #[test]
    fn an_unseen_prior_a_false_sequence_or_a_publisher_fork_cannot_enter_the_document()
    -> anyhow::Result<()> {
        let publisher = Publisher::new("11")?;
        let one = EventId::from_sha256_hex(&"11".repeat(32))?;
        let two = EventId::from_sha256_hex(&"22".repeat(32))?;
        let root = publisher.add(&one, None)?;
        let next = publisher.add(&two, Some(root.head()))?;
        let warm = ManifestDocument::default().apply([root.clone()])?;
        assert!(ManifestDocument::default().apply([next.clone()]).is_err());
        let forged: ManifestHead =
            serde_json::from_value(json!({"hash":root.head().hash(),"sequence":781}))?;
        assert!(
            warm.clone()
                .apply([publisher.add(&two, Some(&forged))?])
                .is_err()
        );
        let fork = publisher.add(&two, None)?;
        assert!(warm.clone().apply([fork.clone()]).is_err());
        assert!(
            warm.clone()
                .apply([publisher.add(&two, Some(fork.head()))?])
                .is_err()
        );
        let mut other = Publisher::new("11")?;
        other.scope = ManifestPlacement::parse(&"ef".repeat(32))?;
        assert!(warm.clone().apply([other.add(&two, None)?]).is_err());
        let repeated = publisher.add(&one, Some(root.head()))?;
        assert!(warm.clone().apply([repeated.clone()]).is_err());
        assert!(ManifestDocument::default().apply([root, repeated]).is_err());
        assert_eq!(warm.apply([next])?.event_ids()?, BTreeSet::from([one, two]));
        Ok(())
    }

    #[test]
    fn cold_replay_and_warm_extension_across_a_batch_boundary_agree() -> anyhow::Result<()> {
        let publisher = Publisher::new("11")?;
        let mut changes = Vec::<ManifestChange>::new();
        for n in 0..515 {
            let id = EventId::from_sha256_hex(&format!("{n:064x}"))?;
            let change = publisher.add(&id, changes.last().map(ManifestChange::head))?;
            changes.push(change);
        }
        let cold = ManifestDocument::default().apply(changes.clone())?;
        let last = changes
            .pop()
            .ok_or_else(|| anyhow::anyhow!("missing suffix"))?;
        let warm = ManifestDocument::default().apply(changes)?.apply([last])?;
        assert_eq!(cold.document.get_heads(), warm.document.get_heads());
        assert_eq!(cold.event_ids()?.len(), 515);
        assert_eq!(cold.event_ids()?, warm.event_ids()?);
        Ok(())
    }

    #[test]
    fn manifest_identity_digests_require_exact_lowercase_wire_values() {
        for invalid in [
            "ff".to_owned(),
            "AA".repeat(32),
            format!(" {}", "aa".repeat(32)),
            "gg".repeat(32),
        ] {
            assert!(ManifestPlacement::parse(&invalid).is_err());
            assert!(ManifestPublisher::parse(&invalid).is_err());
        }
    }

    #[test]
    fn noncanonical_heads_and_oversized_sequences_are_rejected() -> anyhow::Result<()> {
        let hash = "ff".repeat(32);
        for body in [
            json!({"hash":hash,"sequence":0}),
            json!({"hash":hash,"sequence":1_000_001}),
            json!({"hash":hash,"sequence":1,"extra":true}),
            json!({"hash":hash.to_uppercase(),"sequence":1}),
            json!({"hash":"ff","sequence":1}),
        ] {
            assert!(serde_json::from_value::<ManifestHead>(body).is_err());
        }
        let limit: ManifestHead =
            serde_json::from_value(json!({"hash":hash,"sequence":1_000_000}))?;
        let publisher = Publisher::new("aa")?;
        let event = EventId::from_sha256_hex(&hash)?;
        assert!(publisher.add(&event, Some(&limit)).is_err());
        assert!(
            publisher
                .add(&EventId::from_trusted("x".repeat(4097)), None)
                .is_err()
        );
        Ok(())
    }
}
