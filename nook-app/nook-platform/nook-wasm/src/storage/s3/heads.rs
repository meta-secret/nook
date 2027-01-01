//! Per-device pointers publish immutable, digest-bound chains. Session state
//! avoids rereading an unchanged chain. Durable pins reject lost history.
use nook_core::{
    AppId, EventId, ManifestChange, ManifestDocument, S3EventAddress, S3ExistingEvent,
    S3HeadMarker, S3HeadNamespace, S3HeadPayload, S3HeadScope, S3ManifestPage, S3ManifestPages,
    S3ObjectDeletion, S3ObjectRead, S3ObjectUpload, S3ObjectWrite, S3PreviousSegment,
    S3PublisherHeads, S3Request, S3RequestFailure, S3Response, S3Segment, S3SegmentWrite, StoreId,
    VaultPlacement,
};
use reqwest::StatusCode;
use std::{cell::Cell, collections::BTreeSet, iter, rc::Rc};

use super::transport::{Classified, SignedFor};
use super::{CheckedEventWrite, S3EventStore, S3Storage, SegmentCache};
use crate::NookError;

const ATTEMPTS: usize = 3;
const MAX_SEGMENTS: usize = 1_000_000;

pub(crate) struct S3Publication<'a> {
    pub(crate) publisher: &'a AppId,
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) discovery: &'a mut S3Discovery,
    pub(crate) approved: &'a BTreeSet<EventId>,
}

/// A claim becomes reusable only after the immediately following discovery
/// has been admitted. Taking the proof consumes it even when publication fails.
#[derive(Default)]
enum Claim {
    #[default]
    Missing,
    Resolved(S3HeadScope),
    Discovered(S3HeadScope),
    Admitted(S3HeadScope),
}

#[derive(Default)]
pub(crate) struct S3Discovery {
    claim: Cell<Claim>,
    snapshot: Option<Rc<Snapshot>>,
}

struct Snapshot {
    manifest: ManifestDocument,
    ids: BTreeSet<EventId>,
    heads: S3PublisherHeads,
    chains: Vec<Rc<PublisherChain>>,
}

/// A publisher's own chain remains necessary for anti-rollback and
/// idempotence even when another publisher added the same event.
struct PublisherChain {
    marker: S3HeadMarker,
    tip: S3Segment,
    lineage: BTreeSet<S3Segment>,
    events: BTreeSet<EventId>,
}

struct ChainDelta {
    chain: Rc<PublisherChain>,
    changes: Vec<ManifestChange>,
}

enum ChainRead {
    Loaded(ChainDelta),
    Moved,
}

enum HeadRead {
    Current(Rc<Snapshot>),
    Moved,
}

enum SegmentCreation {
    Stored(Box<S3SegmentWrite>),
    Contended,
}

enum HeadPublication {
    AlreadyPresent,
    Updated,
    Contended,
}

struct PendingObject<'a> {
    store: &'a S3EventStore<'a>,
    checked: &'a CheckedEventWrite<'a>,
}

impl PendingObject<'_> {
    /// Create one event object. A key already taken is read back: the same
    /// bytes mean the event is stored, any other bytes fail the write.
    async fn upload(self) -> Result<(), NookError> {
        let Self { store, checked } = self;
        let event_id = checked.event_id();
        let event = S3EventAddress {
            placed: store.placed,
            event_id,
        };
        let requested = checked.storage();
        for _ in 0..3 {
            let request = store
                .storage
                .signer()
                .put_object_if_absent(S3ObjectUpload {
                    event,
                    body: requested,
                })
                .signed_for(S3Request::ObjectWrite)?;
            // Encrypted event bodies may include attachments. Do not apply the
            // small metadata request deadline to a potentially large upload.
            let reply = S3Response {
                status: request.execute().await?.status(),
                body: Vec::new().into(),
            };
            if reply.status == StatusCode::CONFLICT {
                continue;
            }
            return match S3ObjectWrite::try_from(reply).at(S3Request::ObjectWrite)? {
                S3ObjectWrite::Created => Ok(()),
                S3ObjectWrite::AlreadyExists => {
                    let stored = S3ObjectRead::try_from(
                        store
                            .storage
                            .signer()
                            .get_object(event)
                            .signed_for(S3Request::ObjectRead)?
                            .send()
                            .await?,
                    )
                    .at(S3Request::ObjectRead)?;
                    S3ExistingEvent {
                        event_id,
                        requested,
                    }
                    .settle(stored)
                    .at(S3Request::ObjectWrite)
                }
            };
        }
        Err(NookError::S3Request {
            request: S3Request::ObjectWrite,
            failure: S3RequestFailure::ManifestConflict,
        })
    }
}

enum ObjectBatch<'a> {
    Pending {
        writes: Vec<PendingObject<'a>>,
        ids: BTreeSet<EventId>,
    },
    Uploaded(UploadedObjects),
}

struct UploadedObjects {
    ids: BTreeSet<EventId>,
}

impl ObjectBatch<'_> {
    fn ids(&self) -> &BTreeSet<EventId> {
        match self {
            Self::Pending { ids, .. } => ids,
            Self::Uploaded(objects) => &objects.ids,
        }
    }

    /// Retries repeat the conditional head update only. A partially
    /// completed upload cannot be used as evidence for that update.
    async fn settle(self) -> Result<UploadedObjects, NookError> {
        match self {
            Self::Pending { writes, ids } => {
                for write in writes {
                    write.upload().await?;
                }
                Ok(UploadedObjects { ids })
            }
            Self::Uploaded(objects) => Ok(objects),
        }
    }
}

struct HeadUpdate<'a> {
    snapshot: &'a Snapshot,
    marker: S3HeadMarker,
    uploaded: &'a UploadedObjects,
}

impl S3Discovery {
    pub(crate) fn discard_claim(&self) {
        self.claim.set(Claim::Missing);
    }

    pub(crate) async fn vault_placement(
        discovery: &mut Self,
        storage: &S3Storage<'_>,
        id: &StoreId,
    ) -> Result<VaultPlacement, NookError> {
        discovery.discard_claim();
        let placement = storage.vault_placement(id).await?;
        if let VaultPlacement::Filed(placed) = &placement {
            let scope = S3HeadNamespace {
                connection: storage.connection,
                placed,
            }
            .scope();
            discovery.claim.set(Claim::Resolved(scope));
        }
        Ok(placement)
    }

    fn take_admitted(
        &self,
        store: &S3EventStore<'_>,
        approved: &BTreeSet<EventId>,
    ) -> Option<Rc<Snapshot>> {
        let Claim::Admitted(scope) = self.claim.take() else {
            return None;
        };
        let snapshot = self.snapshot.as_ref()?;
        if scope != S3HeadNamespace::from(store).scope()
            || !self.matches_scope(store)
            || snapshot.ids != *approved
        {
            return None;
        }
        Some(Rc::clone(snapshot))
    }

    pub(crate) async fn admit(&self, store: &S3EventStore<'_>) -> Result<(), NookError> {
        let claim = self.claim.take();
        let snapshot = self
            .snapshot
            .as_ref()
            .filter(|_| self.matches_scope(store))
            .ok_or_else(|| NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            })?;
        snapshot.pin(store).await?;
        if let Claim::Discovered(scope) = claim
            && scope == S3HeadNamespace::from(store).scope()
        {
            self.claim.set(Claim::Admitted(scope));
        }
        Ok(())
    }

    pub(crate) fn matches_scope(&self, store: &S3EventStore<'_>) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|snapshot| S3HeadNamespace::from(store).matches_scope(&snapshot.heads))
    }

    pub(crate) async fn unchanged(&self, store: &S3EventStore<'_>) -> Result<bool, NookError> {
        self.discard_claim();
        let Some(snapshot) = &self.snapshot else {
            return Ok(false);
        };
        if snapshot.heads.is_empty() || !self.matches_scope(store) {
            return Ok(false);
        }
        let latest = store.list_heads().await?;
        if latest != snapshot.heads {
            return Ok(false);
        }
        snapshot.check(store).await?;
        Ok(true)
    }
}

impl Snapshot {
    /// Apply the verified suffix to an isolated document. An uncommitted
    /// sibling from a lost CAS must never enter the admitted snapshot.
    fn validate_append(
        &self,
        changes: Vec<ManifestChange>,
        batch: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        let candidate = self.manifest.clone().apply(changes)?.event_ids()?;
        if !self.ids.is_subset(&candidate)
            || !batch.is_subset(&candidate)
            || candidate
                .difference(&self.ids)
                .any(|id| !batch.contains(id))
        {
            return Err(NookError::S3Request {
                request: S3Request::HeadPublish,
                failure: S3RequestFailure::MalformedResponse,
            });
        }
        Ok(())
    }

    fn publisher(&self, marker: &S3HeadMarker) -> Option<&Rc<PublisherChain>> {
        self.chains
            .iter()
            .find(|chain| chain.marker.same_publisher(marker))
    }

    async fn check(&self, store: &S3EventStore<'_>) -> Result<(), NookError> {
        SegmentCache::check(
            store,
            self.chains.iter().map(|chain| &chain.tip),
            self.chains.iter().flat_map(|chain| chain.lineage.iter()),
        )
        .await
    }

    async fn pin(&self, store: &S3EventStore<'_>) -> Result<(), NookError> {
        SegmentCache::pin(
            store,
            self.chains.iter().map(|chain| &chain.tip),
            self.chains.iter().flat_map(|chain| chain.lineage.iter()),
        )
        .await
    }
}

impl<'a> From<&S3EventStore<'a>> for S3HeadNamespace<'a> {
    fn from(store: &S3EventStore<'a>) -> Self {
        S3HeadNamespace {
            connection: store.storage.connection,
            placed: store.placed,
        }
    }
}

impl S3EventStore<'_> {
    async fn list_heads(&self) -> Result<S3PublisherHeads, NookError> {
        let mut pages = S3ManifestPages::from(S3HeadNamespace::from(self));
        loop {
            let request = self
                .storage
                .signer()
                .list_objects(pages.listing())
                .signed_for(S3Request::ObjectList)?;
            let response = request.receive_head(S3HeadPayload::Listing).await?;
            match pages.accept(response).at(S3Request::ObjectList)? {
                S3ManifestPage::More(next) => pages = next,
                S3ManifestPage::Complete(heads) => return Ok(heads),
            }
        }
    }

    /// Every observed tip must reach the exact previous tip for this publisher.
    /// An event ID seen on another device is never a chain boundary.
    async fn load_chain(
        &self,
        marker: S3HeadMarker,
        previous: Option<&Rc<PublisherChain>>,
        remaining: usize,
    ) -> Result<ChainRead, NookError> {
        if let Some(prior) = previous
            && marker == prior.marker
        {
            return Ok(ChainRead::Loaded(ChainDelta {
                chain: Rc::clone(prior),
                changes: Vec::new(),
            }));
        }
        let response = marker
            .read(self.storage.signer())
            .signed_for(S3Request::HeadRead)?
            .receive_head(S3HeadPayload::Marker)
            .await?;
        if matches!(
            response.status,
            StatusCode::NOT_FOUND | StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED
        ) {
            return Ok(ChainRead::Moved);
        }
        let tip = marker.decode(response).at(S3Request::HeadRead)?;
        let mut cursor = tip.clone();
        let mut changes = Vec::new();
        let mut lineage = previous.map_or_else(BTreeSet::new, |chain| chain.lineage.clone());
        let mut events = previous.map_or_else(BTreeSet::new, |chain| chain.events.clone());
        while previous.is_none_or(|chain| chain.tip != cursor) {
            if lineage.len() >= remaining || !lineage.insert(cursor.clone()) {
                return Err(NookError::S3Request {
                    request: S3Request::SegmentRead,
                    failure: S3RequestFailure::ManifestRollback,
                });
            }
            let entry = SegmentCache::read(self, &cursor).await?;
            if !events.insert(entry.event) {
                return Err(NookError::S3Request {
                    request: S3Request::SegmentRead,
                    failure: S3RequestFailure::MalformedResponse,
                });
            }
            changes.push(entry.change);
            match entry.previous {
                S3PreviousSegment::Prior(prior) => cursor = prior,
                S3PreviousSegment::First if previous.is_none() => break,
                S3PreviousSegment::First => {
                    return Err(NookError::S3Request {
                        request: S3Request::SegmentRead,
                        failure: S3RequestFailure::ManifestRollback,
                    });
                }
            }
        }
        // Segment links point backwards. Automerge dependencies come first.
        changes.reverse();
        Ok(ChainRead::Loaded(ChainDelta {
            changes,
            chain: Rc::new(PublisherChain {
                marker,
                tip,
                lineage,
                events,
            }),
        }))
    }

    async fn refresh(&self, discovery: &S3Discovery) -> Result<HeadRead, NookError> {
        let heads = self.list_heads().await?;
        let previous = discovery
            .snapshot
            .as_ref()
            .filter(|old| heads.same_scope(&old.heads));
        if let Some(snapshot) = previous
            && snapshot.heads == heads
        {
            snapshot.check(self).await?;
            return Ok(HeadRead::Current(Rc::clone(snapshot)));
        }
        let markers = S3HeadNamespace::from(self)
            .manifests(&heads)
            .at(S3Request::HeadRead)?;
        if previous.is_some_and(|old| {
            old.chains.iter().any(|chain| {
                !markers
                    .iter()
                    .any(|marker| marker.same_publisher(&chain.marker))
            })
        }) {
            return Err(NookError::S3Request {
                request: S3Request::HeadRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        }
        let mut remaining = MAX_SEGMENTS;
        let mut chains = Vec::with_capacity(markers.len());
        let mut changes = Vec::new();
        for marker in markers {
            let prior = previous.and_then(|old| old.publisher(&marker));
            match self.load_chain(marker, prior, remaining).await? {
                ChainRead::Loaded(delta) => {
                    remaining = remaining
                        .checked_sub(delta.chain.lineage.len())
                        .ok_or_else(|| NookError::S3Request {
                            request: S3Request::SegmentRead,
                            failure: S3RequestFailure::MalformedResponse,
                        })?;
                    chains.push(delta.chain);
                    changes.extend(delta.changes);
                }
                ChainRead::Moved => return Ok(HeadRead::Moved),
            }
        }
        let manifest = previous
            .map_or_else(ManifestDocument::default, |old| old.manifest.clone())
            .apply(changes)?;
        let ids = manifest.event_ids()?;
        let snapshot = Rc::new(Snapshot {
            manifest,
            ids,
            heads,
            chains,
        });
        snapshot.check(self).await?;
        Ok(HeadRead::Current(snapshot))
    }

    pub(crate) async fn discover_event_ids(
        &self,
        discovery: &mut S3Discovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let claim = discovery.claim.take();
        for _ in 0..ATTEMPTS {
            if let HeadRead::Current(snapshot) = self.refresh(discovery).await? {
                let ids = snapshot.ids.clone();
                if let Claim::Resolved(scope) = claim
                    && scope == S3HeadNamespace::from(self).scope()
                {
                    discovery.claim.set(Claim::Discovered(scope));
                }
                discovery.snapshot = Some(snapshot);
                return Ok(ids);
            }
        }
        Err(NookError::S3Request {
            request: S3Request::HeadRead,
            failure: S3RequestFailure::ManifestConflict,
        })
    }

    async fn create_segment(&self, write: S3SegmentWrite) -> Result<SegmentCreation, NookError> {
        let request = write
            .create(self.storage.signer())
            .signed_for(S3Request::SegmentWrite)?;
        let response = request.clone().head_status().await?;
        if response.status == StatusCode::CONFLICT {
            return Ok(SegmentCreation::Contended);
        }
        if S3ObjectWrite::try_from(response).at(S3Request::SegmentWrite)?
            == S3ObjectWrite::AlreadyExists
        {
            let request = write
                .segment()
                .read(self.storage.signer())
                .signed_for(S3Request::SegmentRead)?;
            write
                .verify(request.receive_head(S3HeadPayload::Segment).await?)
                .at(S3Request::SegmentRead)?;
        }
        SegmentCache::remember(write.segment(), &request.http).await?;
        Ok(SegmentCreation::Stored(Box::new(write)))
    }

    fn pending_objects<'a>(
        &'a self,
        events: &'a [CheckedEventWrite<'a>],
    ) -> Result<ObjectBatch<'a>, NookError> {
        let mut ids = BTreeSet::new();
        let mut writes = Vec::with_capacity(events.len());
        for checked in events {
            if checked.location() != self.placed.location() {
                return Err(NookError::S3Request {
                    request: S3Request::HeadPublish,
                    failure: S3RequestFailure::MalformedResponse,
                });
            }
            if ids.insert(checked.event_id().clone()) {
                writes.push(PendingObject {
                    store: self,
                    checked,
                });
            }
        }
        Ok(ObjectBatch::Pending { ids, writes })
    }

    /// All immutable objects must have settled before one conditional pointer
    /// write. Rebuild the entire unpublished suffix on each CAS conflict.
    pub(crate) async fn publish_events(&self, request: S3Publication<'_>) -> Result<(), NookError> {
        let S3Publication {
            publisher,
            events,
            discovery,
            approved,
        } = request;
        let mut admitted = discovery.take_admitted(self, approved);
        if events.is_empty() {
            return Ok(());
        }
        let mut batch = self.pending_objects(events)?;
        if admitted.is_none() {
            self.ensure_placement().await?;
        }
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                self.verify_placement().await?;
            }
            let snapshot = if let Some(snapshot) = admitted.take() {
                snapshot.check(self).await?;
                snapshot
            } else {
                let HeadRead::Current(snapshot) = self.refresh(discovery).await? else {
                    continue;
                };
                snapshot
            };
            // A competing writer may have introduced a revocation. The manager
            // must admit any new history before we extend it or reuse it on wake.
            let observed = &snapshot.ids;
            if !approved.is_subset(observed) {
                return Err(NookError::S3Request {
                    request: S3Request::HeadPublish,
                    failure: S3RequestFailure::ManifestRollback,
                });
            }
            if observed
                .difference(approved)
                .any(|id| !batch.ids().contains(id))
            {
                return Err(NookError::S3Request {
                    request: S3Request::HeadPublish,
                    failure: S3RequestFailure::ManifestConflict,
                });
            }
            let uploaded = batch.settle().await?;
            let marker = S3HeadNamespace::from(self)
                .publisher(&snapshot.heads, publisher)
                .at(S3Request::HeadPublish)?;
            match self
                .append_events(HeadUpdate {
                    snapshot: &snapshot,
                    marker,
                    uploaded: &uploaded,
                })
                .await?
            {
                HeadPublication::Updated | HeadPublication::AlreadyPresent => return Ok(()),
                HeadPublication::Contended => batch = ObjectBatch::Uploaded(uploaded),
            }
        }
        Err(NookError::S3Request {
            request: S3Request::HeadPublish,
            failure: S3RequestFailure::ManifestConflict,
        })
    }

    async fn append_events(&self, update: HeadUpdate<'_>) -> Result<HeadPublication, NookError> {
        let HeadUpdate {
            snapshot,
            marker,
            uploaded,
        } = update;
        let events = &uploaded.ids;
        let prior = snapshot.publisher(&marker);
        let occupied = snapshot
            .chains
            .iter()
            .map(|chain| chain.lineage.len())
            .sum::<usize>();
        let mut suffix = Vec::new();
        let mut changes = Vec::new();
        let mut last = None;
        for event in events {
            if prior.is_some_and(|chain| chain.events.contains(event)) {
                continue;
            }
            if occupied + suffix.len() >= MAX_SEGMENTS {
                return Err(NookError::S3Request {
                    request: S3Request::SegmentWrite,
                    failure: S3RequestFailure::MalformedResponse,
                });
            }
            let write = match suffix.last().or_else(|| prior.map(|chain| &chain.tip)) {
                None => marker.first(event).at(S3Request::SegmentWrite)?,
                Some(tip) => marker.append(tip, event).at(S3Request::SegmentWrite)?,
            };
            let SegmentCreation::Stored(write) = self.create_segment(write).await? else {
                return Ok(HeadPublication::Contended);
            };
            changes.push(write.change().clone());
            suffix.push(write.segment().clone());
            last = Some(write);
        }
        let Some(write) = last else {
            snapshot.pin(self).await?;
            return Ok(HeadPublication::AlreadyPresent);
        };
        snapshot.validate_append(changes, events)?;
        let response = write
            .publish(self.storage.signer())
            .signed_for(S3Request::HeadPublish)?
            .head_status()
            .await?;
        if matches!(
            response.status,
            StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED
        ) {
            return Ok(HeadPublication::Contended);
        }
        <()>::try_from(response).at(S3Request::HeadPublish)?;
        // Keep the session's pre-write validators. A subsequent read must
        // independently observe this tip (or a descendant) before skipping it.
        let tip = S3Segment::from(*write);
        let tips = snapshot
            .chains
            .iter()
            .filter(|chain| !chain.marker.same_publisher(&marker))
            .map(|chain| &chain.tip)
            .chain(iter::once(&tip));
        let lineage = snapshot
            .chains
            .iter()
            .map(|chain| &chain.tip)
            .chain(
                snapshot
                    .chains
                    .iter()
                    .flat_map(|chain| chain.lineage.iter()),
            )
            .chain(suffix.iter());
        SegmentCache::pin(self, tips, lineage).await?;
        Ok(HeadPublication::Updated)
    }

    pub(super) async fn require_removed(&self) -> Result<(), NookError> {
        if !self.list_heads().await?.is_empty() {
            return Err(NookError::S3Request {
                request: S3Request::ObjectDelete,
                failure: S3RequestFailure::ManifestConflict,
            });
        }
        Ok(())
    }

    pub(super) async fn remove_heads(&self) -> Result<(), NookError> {
        let namespace = S3HeadNamespace::from(self);
        let heads = self.list_heads().await?;
        let mut keys = BTreeSet::new();
        self.storage
            .list(namespace.segments().prefix, |page| {
                keys.extend(page.keys.iter().cloned());
            })
            .await?;
        // Validate every listed key before issuing the first destructive request.
        for key in &keys {
            namespace
                .delete_segment(self.storage.signer(), key)
                .signed_for(S3Request::ObjectDelete)?;
        }
        for marker in namespace.removal(&heads).at(S3Request::ObjectDelete)? {
            let request = marker
                .delete(self.storage.signer())
                .signed_for(S3Request::ObjectDelete)?;
            S3ObjectDeletion::try_from(request.head_status().await?).at(S3Request::ObjectDelete)?;
        }
        self.require_removed().await?;
        for key in keys {
            let request = namespace
                .delete_segment(self.storage.signer(), &key)
                .signed_for(S3Request::ObjectDelete)?;
            S3ObjectDeletion::try_from(request.head_status().await?).at(S3Request::ObjectDelete)?;
        }
        Ok(())
    }
}
