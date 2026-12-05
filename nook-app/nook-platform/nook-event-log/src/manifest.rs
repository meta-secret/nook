//! Append-only discovery metadata. Only locally constructed Automerge changes
//! enter a document. The signed event graphs still authorize every event.
use crate::{EventError, EventId, EventResult};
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

/// A publisher commits precisely one event key per change.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "WireHead")]
pub struct ManifestHead {
    hash: String,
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
        Self::check_digest(&value.hash)?;
        Ok(Self {
            hash: value.hash,
            sequence: value.sequence,
        })
    }
}

impl ManifestHead {
    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    fn check_digest(digest: &str) -> EventResult<()> {
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(EventError::InvalidManifestChange);
        }
        Ok(())
    }
}

/// Inputs to a single immutable addition. Digests are lowercase SHA-256 hex.
pub struct ManifestAddition<'a> {
    pub placement: &'a str,
    pub publisher: &'a str,
    pub prior: Option<&'a ManifestHead>,
    pub event: &'a EventId,
}

/// A canonical addition. No parser for provider-supplied Automerge bytes is
/// exposed. Callers compare the wire image with the reconstructed addition.
#[derive(Debug, Clone)]
pub struct ManifestChange {
    placement: String,
    event: EventId,
    head: ManifestHead,
    change: Change,
}

impl ManifestChange {
    pub fn build(input: ManifestAddition<'_>) -> EventResult<Self> {
        ManifestHead::check_digest(input.placement)?;
        ManifestHead::check_digest(input.publisher)?;
        if EventId::parse(input.event.as_str())? != *input.event {
            return Err(EventError::InvalidManifestChange);
        }
        let actor = Sha256::new()
            .chain_update(b"nook:manifest:automerge:v1:")
            .chain_update(input.placement)
            .chain_update(input.publisher)
            .finalize();
        let (sequence, deps) = match input.prior {
            None => (NonZeroU64::MIN, Vec::new()),
            Some(prior) => {
                let next = prior
                    .sequence
                    .checked_add(1)
                    .filter(|seq| seq.get() <= MAX_CHANGES)
                    .ok_or(EventError::InvalidManifestChange)?;
                let dep = prior
                    .hash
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
            actor_id: ActorId::from(actor.as_slice()),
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
                hash: change.hash().to_string(),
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
    placement: Option<String>,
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
            if self.document.get_change_by_hash(&hash).is_some() || !pending.insert(hash) {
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
        self.document
            .keys(ROOT)
            .map(|key| EventId::parse(&key))
            .collect()
    }
}
