//! Per-device pointers publish immutable, digest-bound chains. Session state
//! avoids rereading an unchanged chain. Durable pins reject lost history.
use futures_util::{
    TryStreamExt,
    future::{Either, select},
};
use gloo_timers::future::TimeoutFuture;
use nook_core::{
    DeviceId, EventId, ManifestChange, ManifestDocument, S3HeadMarker, S3HeadNamespace,
    S3HeadPayload, S3HeadScope, S3HttpRequest, S3ManifestPage, S3ObjectWrite, S3PreviousSegment,
    S3PublisherHeads, S3RequestFailure, S3Response, S3Segment, S3SegmentWrite, StoreId,
    VaultPlacement,
};
use reqwest::StatusCode;
use std::{cell::Cell, collections::BTreeSet, iter, rc::Rc};

use super::{CheckedEventWrite, S3EventStore, S3Storage, SegmentCache};
use crate::NookError;

const ATTEMPTS: usize = 3;
const MAX_SEGMENTS: usize = 1_000_000;

pub(crate) struct S3Publication<'a> {
    pub(crate) publisher: &'a DeviceId,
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

enum Attempt<T> {
    Complete(T),
    Contended,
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
        if scope != store.head_namespace().scope()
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
            .ok_or(S3RequestFailure::ManifestRollback)?;
        snapshot.pin(store).await?;
        if let Claim::Discovered(scope) = claim
            && scope == store.head_namespace().scope()
        {
            self.claim.set(Claim::Admitted(scope));
        }
        Ok(())
    }

    pub(crate) fn matches_scope(&self, store: &S3EventStore<'_>) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|snapshot| store.head_namespace().matches_scope(&snapshot.heads))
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
            return Err(S3RequestFailure::MalformedResponse.into());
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

impl S3Storage<'_> {
    async fn bounded_manifest<T>(
        operation: impl Future<Output = Result<T, NookError>>,
    ) -> Result<T, NookError> {
        const TIMEOUT_MS: u32 = 3_000;
        match select(Box::pin(operation), TimeoutFuture::new(TIMEOUT_MS)).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err(S3RequestFailure::HeadTimeout.into()),
        }
    }

    /// Abort an oversized response even when Content-Length is absent or inaccurate.
    pub(super) async fn receive_head(
        request: S3HttpRequest,
        payload: S3HeadPayload,
    ) -> Result<S3Response, NookError> {
        Self::bounded_manifest(async {
            let response = Self::execute(request).await?;
            let status = response.status();
            let mut body = payload.body();
            if status.is_success() {
                let mut stream = response.bytes_stream();
                while let Some(chunk) = stream
                    .try_next()
                    .await
                    .map_err(|error| NookError::Network(error.without_url()))?
                {
                    body = body.with_chunk(&chunk)?;
                }
            }
            Ok(S3Response {
                status,
                body: body.into(),
            })
        })
        .await
    }

    pub(super) async fn head_status(request: S3HttpRequest) -> Result<S3Response, NookError> {
        Self::bounded_manifest(async {
            Ok(S3Response {
                status: Self::execute(request).await?.status(),
                body: Vec::new().into(),
            })
        })
        .await
    }
}

impl S3EventStore<'_> {
    pub(super) fn head_namespace(&self) -> S3HeadNamespace<'_> {
        S3HeadNamespace {
            connection: self.storage.connection,
            placed: self.placed,
        }
    }

    async fn list_heads(&self) -> Result<S3PublisherHeads, NookError> {
        let mut pages = self.head_namespace().pages();
        loop {
            let request = self.storage.signer().list_objects(&pages.listing())?;
            let response = S3Storage::receive_head(request, S3HeadPayload::Listing).await?;
            match pages.accept(response)? {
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
    ) -> Result<Attempt<ChainDelta>, NookError> {
        if let Some(prior) = previous
            && marker == prior.marker
        {
            return Ok(Attempt::Complete(ChainDelta {
                chain: Rc::clone(prior),
                changes: Vec::new(),
            }));
        }
        let response =
            S3Storage::receive_head(marker.read(self.storage.signer())?, S3HeadPayload::Marker)
                .await?;
        if matches!(
            response.status,
            StatusCode::NOT_FOUND | StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED
        ) {
            return Ok(Attempt::Contended);
        }
        let tip = marker.decode(response)?;
        let mut cursor = tip.clone();
        let mut changes = Vec::new();
        let mut lineage = previous.map_or_else(BTreeSet::new, |chain| chain.lineage.clone());
        let mut events = previous.map_or_else(BTreeSet::new, |chain| chain.events.clone());
        while previous.is_none_or(|chain| chain.tip != cursor) {
            if lineage.len() >= remaining || !lineage.insert(cursor.clone()) {
                return Err(S3RequestFailure::ManifestRollback.into());
            }
            let entry = SegmentCache::read(self, &cursor).await?;
            if !events.insert(entry.event) {
                return Err(S3RequestFailure::MalformedResponse.into());
            }
            changes.push(entry.change);
            match entry.previous {
                S3PreviousSegment::Prior(prior) => cursor = prior,
                S3PreviousSegment::First if previous.is_none() => break,
                S3PreviousSegment::First => return Err(S3RequestFailure::ManifestRollback.into()),
            }
        }
        // Segment links point backwards. Automerge dependencies come first.
        changes.reverse();
        Ok(Attempt::Complete(ChainDelta {
            changes,
            chain: Rc::new(PublisherChain {
                marker,
                tip,
                lineage,
                events,
            }),
        }))
    }

    async fn refresh(&self, discovery: &S3Discovery) -> Result<Attempt<Rc<Snapshot>>, NookError> {
        let heads = self.list_heads().await?;
        let previous = discovery
            .snapshot
            .as_ref()
            .filter(|old| heads.same_scope(&old.heads));
        if let Some(snapshot) = previous
            && snapshot.heads == heads
        {
            snapshot.check(self).await?;
            return Ok(Attempt::Complete(Rc::clone(snapshot)));
        }
        let markers = self.head_namespace().manifests(&heads)?;
        if previous.is_some_and(|old| {
            old.chains.iter().any(|chain| {
                !markers
                    .iter()
                    .any(|marker| marker.same_publisher(&chain.marker))
            })
        }) {
            return Err(S3RequestFailure::ManifestRollback.into());
        }
        let mut remaining = MAX_SEGMENTS;
        let mut chains = Vec::with_capacity(markers.len());
        let mut changes = Vec::new();
        for marker in markers {
            let prior = previous.and_then(|old| old.publisher(&marker));
            match self.load_chain(marker, prior, remaining).await? {
                Attempt::Complete(delta) => {
                    remaining = remaining
                        .checked_sub(delta.chain.lineage.len())
                        .ok_or(S3RequestFailure::MalformedResponse)?;
                    chains.push(delta.chain);
                    changes.extend(delta.changes);
                }
                Attempt::Contended => return Ok(Attempt::Contended),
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
        Ok(Attempt::Complete(snapshot))
    }

    pub(crate) async fn discover_event_ids(
        &self,
        discovery: &mut S3Discovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let claim = discovery.claim.take();
        for _ in 0..ATTEMPTS {
            if let Attempt::Complete(snapshot) = self.refresh(discovery).await? {
                let ids = snapshot.ids.clone();
                if let Claim::Resolved(scope) = claim
                    && scope == self.head_namespace().scope()
                {
                    discovery.claim.set(Claim::Discovered(scope));
                }
                discovery.snapshot = Some(snapshot);
                return Ok(ids);
            }
        }
        Err(S3RequestFailure::ManifestConflict.into())
    }

    async fn create_segment(&self, write: &S3SegmentWrite) -> Result<Attempt<()>, NookError> {
        let request = write.create(self.storage.signer())?;
        let response = S3Storage::head_status(request.clone()).await?;
        if response.status == StatusCode::CONFLICT {
            return Ok(Attempt::Contended);
        }
        if response.into_object_write()? == S3ObjectWrite::AlreadyExists {
            let request = write.segment().read(self.storage.signer())?;
            write.verify(S3Storage::receive_head(request, S3HeadPayload::Segment).await?)?;
        }
        SegmentCache::remember(&write.segment(), &request).await?;
        Ok(Attempt::Complete(()))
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
        if events
            .iter()
            .any(|event| event.location() != self.placed.location())
        {
            return Err(S3RequestFailure::MalformedResponse.into());
        }
        let batch = events
            .iter()
            .map(|event| event.event_id().clone())
            .collect::<BTreeSet<_>>();
        let mut uploaded = BTreeSet::new();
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
                let Attempt::Complete(snapshot) = self.refresh(discovery).await? else {
                    continue;
                };
                snapshot
            };
            // A competing writer may have introduced a revocation. The manager
            // must admit any new history before we extend it or reuse it on wake.
            let observed = &snapshot.ids;
            if !approved.is_subset(observed) {
                return Err(S3RequestFailure::ManifestRollback.into());
            }
            if observed.difference(approved).any(|id| !batch.contains(id)) {
                return Err(S3RequestFailure::ManifestConflict.into());
            }
            for event in events {
                if uploaded.insert(event.event_id().clone()) {
                    self.upload_event(event).await?;
                }
            }
            let marker = self
                .head_namespace()
                .publisher(&snapshot.heads, publisher)?;
            if let Attempt::Complete(()) = self.append_events(&snapshot, marker, &uploaded).await? {
                return Ok(());
            }
        }
        Err(S3RequestFailure::ManifestConflict.into())
    }

    async fn append_events(
        &self,
        snapshot: &Snapshot,
        marker: S3HeadMarker,
        events: &BTreeSet<EventId>,
    ) -> Result<Attempt<()>, NookError> {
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
                return Err(S3RequestFailure::MalformedResponse.into());
            }
            let write = match suffix.last().or_else(|| prior.map(|chain| &chain.tip)) {
                None => marker.first(event)?,
                Some(tip) => marker.append(tip, event)?,
            };
            if let Attempt::Contended = self.create_segment(&write).await? {
                return Ok(Attempt::Contended);
            }
            changes.push(write.change());
            suffix.push(write.segment());
            last = Some(write);
        }
        let Some(write) = last else {
            snapshot.pin(self).await?;
            return Ok(Attempt::Complete(()));
        };
        snapshot.validate_append(changes, events)?;
        let response = S3Storage::head_status(write.publish(self.storage.signer())?).await?;
        if matches!(
            response.status,
            StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED
        ) {
            return Ok(Attempt::Contended);
        }
        response.into_head_publication()?;
        // Keep the session's pre-write validators. A subsequent read must
        // independently observe this tip (or a descendant) before skipping it.
        let tip = write.segment();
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
        Ok(Attempt::Complete(()))
    }

    pub(super) async fn require_removed(&self) -> Result<(), NookError> {
        if !self.list_heads().await?.is_empty() {
            return Err(S3RequestFailure::ManifestConflict.into());
        }
        Ok(())
    }

    pub(super) async fn remove_heads(&self) -> Result<(), NookError> {
        let namespace = self.head_namespace();
        let heads = self.list_heads().await?;
        let mut keys = BTreeSet::new();
        self.storage
            .list(namespace.segments().prefix, |page| {
                keys.extend(page.keys.iter().cloned());
            })
            .await?;
        // Validate every listed key before issuing the first destructive request.
        for key in &keys {
            namespace.delete_segment(self.storage.signer(), key)?;
        }
        for marker in namespace.removal(&heads)? {
            let request = marker.delete(self.storage.signer())?;
            S3Storage::head_status(request)
                .await?
                .into_object_deletion()?;
        }
        self.require_removed().await?;
        for key in keys {
            let request = namespace.delete_segment(self.storage.signer(), &key)?;
            S3Storage::head_status(request)
                .await?
                .into_object_deletion()?;
        }
        Ok(())
    }
}
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use std::{future::pending, rc::Rc};

    use super::{NookError, S3RequestFailure, S3Storage};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn an_unresponsive_publisher_releases_its_in_flight_operation() {
        let resource = Rc::new(());
        let retained = Rc::clone(&resource);
        let result = S3Storage::bounded_manifest(async move {
            pending::<()>().await;
            Ok(retained)
        })
        .await;
        assert!(matches!(
            result,
            Err(NookError::S3Request(S3RequestFailure::HeadTimeout))
        ));
        assert_eq!(Rc::strong_count(&resource), 1);
    }
}
