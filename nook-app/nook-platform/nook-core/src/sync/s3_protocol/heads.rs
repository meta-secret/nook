#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Each device publishes one conditional pointer to an immutable, hash-linked chain.
//! The chain discovers candidate event IDs only. The signed event graph still
//! determines membership, authorization and the merged state.
use bytes::Bytes;
use http::Request;
use http::header::{IF_MATCH, IF_NONE_MATCH};
mod directory;
mod placement;
mod wire;
pub use directory::{S3ManifestPage, S3ManifestPages};
use nook_event_log::{ManifestChange, ManifestHead};
pub use placement::{
    S3Placement, S3PlacementClaim, S3PlacementDelete, S3PlacementRemoval, S3VerifiedPlacementDelete,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use wire::{ManifestVersion, Pointer, Previous, SegmentWire};
use zeroize::Zeroizing;

use super::{
    S3HttpRequest, S3ListObjects, S3ListPage, S3RequestFailure, S3RequestSigner, S3Response,
    S3SigningError,
};
use crate::{AppId, EventId, EventLogLocation, PlacedNamespace, S3Connection, StoreId};
const MAX_LIST_BYTES: usize = 1024 * 1024;
const MAX_MARKER_BYTES: usize = 4096;

/// Only the transport consumes network chunks. The protocol owns each limit.
#[derive(Clone, Copy)]
pub enum S3HeadPayload {
    Listing,
    Marker,
    Segment,
}

impl S3HeadPayload {
    #[must_use]
    pub fn body(self) -> S3HeadBody {
        S3HeadBody {
            payload: self,
            received: Vec::new(),
        }
    }

    fn check_chunk(self, received: &[u8], next: &[u8]) -> Result<(), S3RequestFailure> {
        let limit = match self {
            Self::Listing => MAX_LIST_BYTES,
            Self::Marker | Self::Segment => MAX_MARKER_BYTES,
        };
        if received.len().saturating_add(next.len()) > limit {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(())
    }
}

/// The accumulated size comes from the owned buffer. No caller can reset
/// the budget between chunks or switch the payload type mid-response.
pub struct S3HeadBody {
    payload: S3HeadPayload,
    received: Vec<u8>,
}

impl S3HeadBody {
    pub fn with_chunk(mut self, chunk: &Bytes) -> Result<Self, S3RequestFailure> {
        self.payload.check_chunk(&self.received, chunk)?;
        self.received.extend_from_slice(chunk);
        Ok(self)
    }
}

impl From<S3HeadBody> for Bytes {
    fn from(body: S3HeadBody) -> Self {
        body.received.into()
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
struct DigestKey(String);

impl TryFrom<String> for DigestKey {
    type Error = S3RequestFailure;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(Self(value))
    }
}

impl DigestKey {
    fn hash(bytes: impl AsRef<[u8]>) -> Self {
        Self(hex::encode(Sha256::digest(bytes)))
    }

    fn listed(key: &str, prefix: &str) -> Result<Self, S3RequestFailure> {
        let digest = key
            .strip_prefix(prefix)
            .and_then(|value| value.strip_suffix(".json"))
            .ok_or(S3RequestFailure::MalformedResponse)?;
        Self::try_from(digest.to_owned())
    }
}

/// Strong entity tags are opaque. Never sign a wildcard, weak tag or a list of tags.
#[derive(Clone, PartialEq, Eq)]
struct Validator(String);

impl TryFrom<String> for Validator {
    type Error = S3RequestFailure;
    fn try_from(tag: String) -> Result<Self, Self::Error> {
        let value = tag
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .ok_or(S3RequestFailure::MalformedResponse)?;
        if value.is_empty()
            || value.len() > 256
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && byte != b'"')
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(Self(tag))
    }
}

#[derive(Clone, Copy)]
pub struct S3HeadNamespace<'a> {
    pub connection: &'a S3Connection,
    pub placed: &'a PlacedNamespace,
}

/// Equality binds an in-flight check to the same credentials and exact log
/// placement. This is neither a persisted key nor evidence of remote contents.
#[derive(Clone, PartialEq, Eq)]
pub struct S3HeadScope(Zeroizing<[u8; 32]>);

#[derive(Clone, PartialEq, Eq)]
pub struct S3PublisherHeads {
    scope: S3HeadScope,
    validators: BTreeMap<DigestKey, Validator>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Address {
    provider: DigestKey,
    directory: String,
    placement: DigestKey,
    publisher: DigestKey,
}

impl Address {
    fn provider(connection: &S3Connection) -> DigestKey {
        let mut hash = Sha256::new();
        for part in [
            connection.endpoint.as_str(),
            connection.region.as_str(),
            connection.bucket.as_str(),
            &connection.keyring_folders_listing(),
            connection.access_key_id.as_str(),
        ] {
            hash.update(part.len().to_be_bytes());
            hash.update(part.as_bytes());
        }
        DigestKey(hex::encode(hash.finalize()))
    }

    fn url(&self, signer: S3RequestSigner<'_>, path: &str) -> Result<String, S3SigningError> {
        if self.provider != Self::provider(signer.connection) {
            return Err(S3SigningError::Unsignable);
        }
        Ok(signer.key_url(&format!("{}/{path}", self.directory)))
    }
}

impl S3HeadNamespace<'_> {
    /// A restart must still detect a vault moved under a different keyring.
    /// Its denial-only floor uses the logical log, while every segment binds
    /// the full placement. Neither key contains provider credentials.
    #[must_use]
    pub fn cache_key(self) -> String {
        match self.placed.location() {
            EventLogLocation::Vault(store) => Self::vault_cache_key(self.connection, store),
            EventLogLocation::Keyring(keyring) => hex::encode(
                Sha256::new()
                    .chain_update(Address::provider(self.connection).0)
                    .chain_update(b"identity:")
                    .chain_update(keyring.as_str())
                    .finalize(),
            ),
        }
    }

    #[must_use]
    pub fn vault_cache_key(connection: &S3Connection, store: &StoreId) -> String {
        hex::encode(
            Sha256::new()
                .chain_update(Address::provider(connection).0)
                .chain_update(b"vault:")
                .chain_update(store.as_str())
                .finalize(),
        )
    }

    fn directory(self) -> String {
        self.connection.key_prefix.key_of(&format!(
            "{}/{}",
            self.placed.keyring_dir(),
            self.placed.folder_name()
        ))
    }

    #[must_use]
    pub fn scope(self) -> S3HeadScope {
        let hash = Sha256::new()
            .chain_update(Address::provider(self.connection).0)
            .chain_update(Sha256::digest(self.placed.root()))
            .chain_update(self.connection.secret_access_key.expose());
        S3HeadScope(Zeroizing::new(hash.finalize().into()))
    }

    #[must_use]
    pub fn matches_scope(self, prior: &S3PublisherHeads) -> bool {
        self.scope() == prior.scope
    }

    #[must_use]
    pub fn listing(self) -> S3ListObjects {
        S3ListObjects {
            prefix: format!("{}/manifests/", self.directory()),
            page: S3ListPage::First,
        }
    }

    #[must_use]
    pub fn segments(self) -> S3ListObjects {
        S3ListObjects {
            prefix: format!("{}/segments/", self.directory()),
            page: S3ListPage::First,
        }
    }

    /// Administrative removal reconstructs only a canonical key in this exact namespace.
    pub fn delete_segment(
        self,
        signer: S3RequestSigner<'_>,
        key: &str,
    ) -> Result<S3HttpRequest, S3SigningError> {
        if self.connection != signer.connection {
            return Err(S3SigningError::Unsignable);
        }
        let prefix = self.segments().prefix;
        let digest = DigestKey::listed(key, &prefix).map_err(|_| S3SigningError::Unsignable)?;
        signer.sign(
            Request::delete(signer.key_url(&format!("{prefix}{}.json", digest.0)))
                .body(Bytes::new()),
        )
    }

    fn marker(self, publisher: DigestKey, condition: Condition) -> S3HeadMarker {
        S3HeadMarker {
            address: Address {
                provider: Address::provider(self.connection),
                directory: self.directory(),
                placement: DigestKey::hash(self.placed.root()),
                publisher,
            },
            condition,
        }
    }

    pub fn publisher(
        self,
        current: &S3PublisherHeads,
        device: &AppId,
    ) -> Result<S3HeadMarker, S3RequestFailure> {
        if !self.matches_scope(current) {
            return Err(S3RequestFailure::MalformedResponse);
        }
        let publisher = DigestKey(hex::encode(
            Sha256::new()
                .chain_update(DigestKey::hash(self.placed.root()).0)
                .chain_update(device.as_str())
                .finalize(),
        ));
        let condition = match current.validators.get(&publisher) {
            Some(tag) => Condition::Existing(tag.clone()),
            None if current.validators.len() >= directory::MAX_PUBLISHERS => {
                return Err(S3RequestFailure::ManifestConflict);
            }
            None => Condition::Missing,
        };
        Ok(self.marker(publisher, condition))
    }

    pub fn manifests(
        self,
        current: &S3PublisherHeads,
    ) -> Result<Vec<S3HeadMarker>, S3RequestFailure> {
        if !self.matches_scope(current) {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(current
            .validators
            .iter()
            .map(|(publisher, tag)| {
                self.marker(publisher.clone(), Condition::Existing(tag.clone()))
            })
            .collect())
    }

    pub fn changed(
        self,
        latest: &S3PublisherHeads,
        previous: &S3PublisherHeads,
    ) -> Result<Vec<S3HeadMarker>, S3RequestFailure> {
        if !latest.same_scope(previous) {
            return Err(S3RequestFailure::MalformedResponse);
        }
        if previous
            .validators
            .keys()
            .any(|id| !latest.validators.contains_key(id))
        {
            return Err(S3RequestFailure::ManifestRollback);
        }
        Ok(self
            .manifests(latest)?
            .into_iter()
            .filter(|marker| {
                let key = &marker.address.publisher;
                latest.validators.get(key) != previous.validators.get(key)
            })
            .collect())
    }

    pub fn removal(
        self,
        current: &S3PublisherHeads,
    ) -> Result<Vec<S3HeadMarker>, S3RequestFailure> {
        self.manifests(current)
    }
}

impl S3PublisherHeads {
    #[must_use]
    pub fn same_scope(&self, other: &Self) -> bool {
        self.scope == other.scope
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.validators.is_empty()
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Condition {
    Missing,
    Existing(Validator),
}

#[derive(Clone, PartialEq, Eq)]
pub struct S3HeadMarker {
    address: Address,
    condition: Condition,
}

#[derive(Serialize, Deserialize)]
enum Version {
    V1,
}

#[derive(Clone)]
pub struct S3Segment {
    address: Address,
    digest: DigestKey,
    head: ManifestHead,
    origin: SegmentOrigin,
}

/// A chain ancestor proves inclusion, not permission to replace its tip.
#[derive(Clone, PartialEq, Eq)]
enum SegmentOrigin {
    Tip(Condition),
    Ancestor,
}

// Immutable content identity survives a new validator and a walk from a newer tip.
impl Ord for S3Segment {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.address, &self.digest, &self.head).cmp(&(&other.address, &other.digest, &other.head))
    }
}

impl PartialOrd for S3Segment {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for S3Segment {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for S3Segment {}

pub struct S3SegmentEntry {
    pub event: EventId,
    pub change: ManifestChange,
    pub previous: S3PreviousSegment,
}

pub enum S3PreviousSegment {
    First,
    Prior(S3Segment),
}

pub struct S3SegmentWrite {
    marker: S3HeadMarker,
    segment: S3Segment,
    change: ManifestChange,
    body: Bytes,
}

/// Observed size of a browser cache value, checked before copying it into WASM.
pub struct S3SegmentSize(u32);

impl From<u32> for S3SegmentSize {
    fn from(length: u32) -> Self {
        Self(length)
    }
}

impl S3SegmentSize {
    pub fn check(self) -> Result<(), S3RequestFailure> {
        if self.0 == 0 || self.0 as usize > MAX_MARKER_BYTES {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(())
    }
}

impl S3HeadMarker {
    #[must_use]
    pub fn is_missing(&self) -> bool {
        matches!(self.condition, Condition::Missing)
    }

    #[must_use]
    pub fn same_publisher(&self, other: &Self) -> bool {
        self.address == other.address
    }

    fn url(&self, signer: S3RequestSigner<'_>) -> Result<String, S3SigningError> {
        self.address.url(
            signer,
            &format!("manifests/{}.json", self.address.publisher.0),
        )
    }

    fn validator(&self) -> Result<&str, S3SigningError> {
        match &self.condition {
            Condition::Existing(tag) => Ok(&tag.0),
            Condition::Missing => Err(S3SigningError::Unsignable),
        }
    }

    pub fn read(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::get(self.url(signer)?)
                .header(IF_MATCH, self.validator()?)
                .body(Bytes::new()),
        )
    }

    pub fn delete(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::delete(self.url(signer)?)
                .header(IF_MATCH, self.validator()?)
                .body(Bytes::new()),
        )
    }

    pub fn decode(&self, response: S3Response) -> Result<S3Segment, S3RequestFailure> {
        let body = response.successful_body()?;
        S3HeadPayload::Marker.check_chunk(&[], &body)?;
        let wire: Pointer =
            serde_json::from_slice(&body).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if self.is_missing()
            || wire.placement != self.address.placement
            || wire.publisher != self.address.publisher
            || serde_json::to_vec(&wire).map_err(|_| S3RequestFailure::MalformedResponse)?
                != body.as_ref()
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(S3Segment {
            address: self.address.clone(),
            digest: wire.tip,
            head: wire.head,
            origin: SegmentOrigin::Tip(self.condition.clone()),
        })
    }

    pub fn first(&self, event: &EventId) -> Result<S3SegmentWrite, S3RequestFailure> {
        if !self.is_missing() {
            return Err(S3RequestFailure::ManifestRollback);
        }
        self.prepare(Previous::First, event)
    }

    pub fn append(
        &self,
        prior: &S3Segment,
        event: &EventId,
    ) -> Result<S3SegmentWrite, S3RequestFailure> {
        if self.address != prior.address {
            return Err(S3RequestFailure::MalformedResponse);
        }
        if prior.origin != SegmentOrigin::Tip(self.condition.clone()) {
            return Err(S3RequestFailure::ManifestRollback);
        }
        self.prepare(
            Previous::Prior {
                digest: prior.digest.clone(),
                head: prior.head.clone(),
            },
            event,
        )
    }

    fn prepare(
        &self,
        previous: Previous,
        event: &EventId,
    ) -> Result<S3SegmentWrite, S3RequestFailure> {
        let change = previous.addition(&self.address, event)?;
        let wire = SegmentWire {
            version: ManifestVersion::V2,
            change: change.encoded(),
            placement: self.address.placement.clone(),
            publisher: self.address.publisher.clone(),
            event: event.clone(),
            previous,
        };
        let body = Bytes::from(
            serde_json::to_vec(&wire).map_err(|_| S3RequestFailure::MalformedResponse)?,
        );
        S3HeadPayload::Segment.check_chunk(&[], &body)?;
        let segment = S3Segment {
            head: change.head().clone(),
            address: self.address.clone(),
            digest: DigestKey::hash(&body),
            origin: SegmentOrigin::Tip(self.condition.clone()),
        };
        Ok(S3SegmentWrite {
            marker: self.clone(),
            change,
            segment,
            body,
        })
    }
}

impl S3Segment {
    fn url(&self, signer: S3RequestSigner<'_>) -> Result<String, S3SigningError> {
        self.address
            .url(signer, &format!("segments/{}.json", self.digest.0))
    }

    pub fn read(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(Request::get(self.url(signer)?).body(Bytes::new()))
    }

    pub fn delete(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(Request::delete(self.url(signer)?).body(Bytes::new()))
    }

    #[must_use]
    pub fn cache_key(&self) -> String {
        hex::encode(
            Sha256::new()
                .chain_update(&self.address.provider.0)
                .chain_update(&self.address.placement.0)
                .chain_update(&self.address.publisher.0)
                .chain_update(&self.digest.0)
                .chain_update(self.head.hash())
                .finalize(),
        )
    }

    pub fn decode(&self, response: S3Response) -> Result<S3SegmentEntry, S3RequestFailure> {
        self.decode_cached(&response.successful_body()?)
    }

    pub fn decode_cached(&self, body: &Bytes) -> Result<S3SegmentEntry, S3RequestFailure> {
        S3HeadPayload::Segment.check_chunk(&[], body)?;
        if DigestKey::hash(body) != self.digest {
            return Err(S3RequestFailure::MalformedResponse);
        }
        let wire: SegmentWire =
            serde_json::from_slice(body).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if wire.placement != self.address.placement
            || wire.publisher != self.address.publisher
            || serde_json::to_vec(&wire).map_err(|_| S3RequestFailure::MalformedResponse)?
                != body.as_ref()
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        // The network supplies an assertion, never input to an Automerge decoder.
        let change = wire.previous.addition(&self.address, &wire.event)?;
        if change.head() != &self.head || change.encoded() != wire.change {
            return Err(S3RequestFailure::MalformedResponse);
        }
        let previous = match wire.previous {
            Previous::First => S3PreviousSegment::First,
            Previous::Prior { digest, head } => S3PreviousSegment::Prior(Self {
                head,
                address: self.address.clone(),
                digest,
                origin: SegmentOrigin::Ancestor,
            }),
        };
        Ok(S3SegmentEntry {
            change,
            event: wire.event,
            previous,
        })
    }
}

impl S3SegmentWrite {
    #[must_use]
    pub fn change(&self) -> ManifestChange {
        self.change.clone()
    }

    #[must_use]
    pub fn segment(&self) -> S3Segment {
        self.segment.clone()
    }

    pub fn create(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(
            Request::put(self.segment.url(signer)?)
                .header(IF_NONE_MATCH, "*")
                .body(self.body.clone()),
        )
    }

    pub fn verify(&self, response: S3Response) -> Result<(), S3RequestFailure> {
        if response.successful_body()? != self.body {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(())
    }

    /// No unconditional overwrite exists. A competing publisher requires a
    /// fresh listing, conditional pointer read, and rebasing the pending IDs.
    pub fn publish(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        let pointer = Pointer {
            version: ManifestVersion::V2,
            head: self.segment.head.clone(),
            placement: self.marker.address.placement.clone(),
            publisher: self.marker.address.publisher.clone(),
            tip: self.segment.digest.clone(),
        };
        let body = serde_json::to_vec(&pointer).map_err(|_| S3SigningError::Unsignable)?;
        S3HeadPayload::Marker
            .check_chunk(&[], &body)
            .map_err(|_| S3SigningError::Unsignable)?;
        let request = Request::put(self.marker.url(signer)?);
        let conditional = match &self.marker.condition {
            Condition::Missing => request.header(IF_NONE_MATCH, "*"),
            Condition::Existing(tag) => request.header(IF_MATCH, tag.0.as_str()),
        };
        signer.sign(conditional.body(Bytes::from(body)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyringId, S3ConnectionDraft};
    use http::StatusCode;
    use std::time::{Duration, UNIX_EPOCH};

    struct Fixture {
        connection: S3Connection,
        placed: PlacedNamespace,
        device: AppId,
        first: EventId,
        other: EventId,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                connection: S3Connection::fixture()?,
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_abcdefghijk")?,
                ),
                device: AppId::parse("0123456789abcdef")?,
                first: EventId::from_sha256_hex(&"ac".repeat(32))?,
                other: EventId::from_sha256_hex(&"de".repeat(32))?,
            })
        }

        fn scope(&self) -> S3HeadNamespace<'_> {
            S3HeadNamespace {
                connection: &self.connection,
                placed: &self.placed,
            }
        }

        fn signer(&self) -> S3RequestSigner<'_> {
            S3RequestSigner {
                connection: &self.connection,
                time: UNIX_EPOCH + Duration::from_secs(1_793_484_445),
            }
        }

        fn page(entries: &str) -> S3Response {
            Self::ok(Bytes::from(format!(
                "<ListBucketResult><IsTruncated>false</IsTruncated>{entries}</ListBucketResult>"
            )))
        }

        fn ok(body: Bytes) -> S3Response {
            S3Response {
                status: StatusCode::OK,
                body,
            }
        }

        fn inventory(&self, entries: &str) -> anyhow::Result<S3PublisherHeads> {
            match self.scope().pages().accept(Self::page(entries))? {
                S3ManifestPage::More(_) => anyhow::bail!("unexpected continuation"),
                S3ManifestPage::Complete(directory) => Ok(directory),
            }
        }

        fn new_marker(&self) -> anyhow::Result<S3HeadMarker> {
            Ok(self.scope().publisher(&self.inventory("")?, &self.device)?)
        }

        fn entry(&self, tag: &str) -> anyhow::Result<String> {
            let publisher = self.new_marker()?.address.publisher;
            Ok(format!(
                "<Contents><Key>{}{}.json</Key><ETag>{tag}</ETag></Contents>",
                self.scope().listing().prefix,
                publisher.0
            ))
        }

        fn existing(&self, tag: &str) -> anyhow::Result<S3HeadMarker> {
            let directory = self.inventory(&self.entry(tag)?)?;
            Ok(self.scope().publisher(&directory, &self.device)?)
        }
    }

    #[test]
    fn competing_initial_publications_rebase_on_the_winning_immutable_segment() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let empty = fixture.new_marker()?;
        let winner = empty.first(&fixture.first)?;
        let loser = empty.first(&fixture.other)?;
        let initial = winner.publish(fixture.signer())?;
        let stale = loser.publish(fixture.signer())?;
        assert_eq!(initial.uri(), stale.uri());
        assert!(initial.uri().path().contains("/manifests/"));
        assert!(!initial.uri().path().contains(fixture.device.as_str()));
        assert_eq!(
            initial.headers().get(IF_NONE_MATCH),
            Some(&http::HeaderValue::from_static("*"))
        );
        let installed = fixture.existing("&#34;winner&#34;")?;
        let tip = installed.decode(Fixture::ok(initial.into_body()))?;
        assert!(tip == winner.segment());
        assert!(installed.first(&fixture.other).is_err());
        assert!(installed.append(&loser.segment(), &fixture.other).is_err());
        let rebased = installed.append(&tip, &fixture.other)?;
        let put = rebased.publish(fixture.signer())?;
        for request in [
            installed.read(fixture.signer())?,
            put,
            installed.delete(fixture.signer())?,
        ] {
            assert_eq!(
                request.headers().get(IF_MATCH),
                Some(&http::HeaderValue::from_static("\"winner\""))
            );
            let auth = request
                .headers()
                .get("authorization")
                .ok_or_else(|| anyhow::anyhow!("unsigned condition"))?;
            assert!(auth.to_str()?.contains("if-match"));
        }
        let segment = rebased.create(fixture.signer())?;
        assert!(segment.uri().path().contains("/segments/"));
        assert_eq!(
            segment.headers().get(IF_NONE_MATCH),
            Some(&http::HeaderValue::from_static("*"))
        );
        let bytes = segment.into_body();
        rebased.verify(Fixture::ok(bytes.clone()))?;
        assert!(
            rebased
                .verify(Fixture::ok(Bytes::from_static(b"corrupt")))
                .is_err()
        );
        let read = rebased.segment().decode_cached(&bytes)?;
        assert_eq!(read.event, fixture.other);
        let S3PreviousSegment::Prior(previous) = read.previous else {
            anyhow::bail!("lost winning branch")
        };
        assert!(previous == tip);
        assert!(installed.append(&previous, &fixture.first).is_err());
        assert!(
            fixture
                .existing("\"newer\"")?
                .append(&tip, &fixture.first)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn batch_publishes_one_constant_size_pointer_after_all_immutable_writes() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let marker = fixture.new_marker()?;
        let first = marker.first(&fixture.first)?;
        let last = marker.append(&first.segment(), &fixture.other)?;
        let pointer = last.publish(fixture.signer())?;
        assert_eq!(
            pointer.body().len(),
            first.publish(fixture.signer())?.body().len()
        );
        let installed = fixture.existing("\"tag\"")?;
        let tip = installed.decode(Fixture::ok(pointer.into_body()))?;
        assert!(tip == last.segment());
        assert!(
            tip.decode_cached(first.create(fixture.signer())?.body())
                .is_err()
        );
        let bytes = first.create(fixture.signer())?.into_body();
        let event = first.segment().decode(Fixture::ok(bytes))?;
        assert_eq!(event.event, fixture.first);
        assert!(matches!(event.previous, S3PreviousSegment::First));
        Ok(())
    }

    #[test]
    fn rehashed_segments_cannot_substitute_a_change_dependency_or_head() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let marker = fixture.new_marker()?;
        let first = marker.first(&fixture.first)?;
        let second = marker.append(&first.segment(), &fixture.other)?;
        let segment = second.segment();
        let body = second.create(fixture.signer())?.into_body();
        let entry = segment.decode_cached(&body)?;
        assert_eq!(entry.change.head(), second.change().head());
        let doc =
            nook_event_log::ManifestDocument::default().apply([first.change(), entry.change])?;
        assert_eq!(doc.event_ids()?, [fixture.first, fixture.other].into());
        let mut altered = segment.clone();
        altered.head = first.segment().head;
        assert!(altered != segment);
        assert_ne!(altered.cache_key(), segment.cache_key());
        assert!(altered.decode_cached(&body).is_err());
        for tamper in ["invalid-base64!".to_owned(), first.change().encoded()] {
            let mut wire: SegmentWire = serde_json::from_slice(&body)?;
            wire.change = tamper;
            let forged = Bytes::from(serde_json::to_vec(&wire)?);
            let mut target = segment.clone();
            target.digest = DigestKey::hash(&forged);
            assert!(target.decode_cached(&forged).is_err());
        }
        let mut wire: SegmentWire = serde_json::from_slice(&body)?;
        wire.previous = Previous::First;
        let forged = Bytes::from(serde_json::to_vec(&wire)?);
        let mut target = segment;
        target.digest = DigestKey::hash(&forged);
        assert!(target.decode_cached(&forged).is_err());
        Ok(())
    }

    #[test]
    fn placement_and_publisher_swaps_reject_even_hash_valid_foreign_segments() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let first = fixture.new_marker()?.first(&fixture.first)?;
        let pointer = first.publish(fixture.signer())?.into_body();
        let bytes = first.create(fixture.signer())?.into_body();
        let mut other = Fixture::new()?;
        other.device = AppId::parse("fedcba9876543210")?;
        let mut moved = Fixture::new()?;
        moved.placed = PlacedNamespace::vault(
            KeyringId::parse("idn_lmnopqrstuv")?,
            StoreId::parse("store_abcdefghijk")?,
        );
        assert_eq!(moved.scope().cache_key(), fixture.scope().cache_key());
        for foreign in [&other, &moved] {
            let marker = foreign.existing("\"tag\"")?;
            assert!(marker.decode(Fixture::ok(pointer.clone())).is_err());
            let swapped = S3Segment {
                address: marker.address,
                ..first.segment()
            };
            assert_ne!(swapped.cache_key(), first.segment().cache_key());
            assert!(swapped.decode_cached(&bytes).is_err());
        }
        let mut draft = S3ConnectionDraft::fixture();
        draft.secret_access_key.push('x');
        let rotated = S3Connection::try_from(draft)?;
        let changed = S3HeadNamespace {
            connection: &rotated,
            placed: &fixture.placed,
        };
        assert!(!changed.matches_scope(&fixture.inventory("")?));
        let original = fixture.scope().scope();
        assert!(original == other.scope().scope());
        assert!(original != moved.scope().scope());
        assert!(original != changed.scope());
        Ok(())
    }

    #[test]
    fn directory_tags_must_be_strong_and_existing_publishers_cannot_vanish() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        for tag in ["*", "weak", "W/\"v1\"", "\"one\",\"two\"", "\"\""] {
            assert!(fixture.inventory(&fixture.entry(tag)?).is_err());
        }
        let entry = fixture.entry("\"valid\"")?;
        let prior = fixture.inventory(&entry)?;
        assert!(fixture.scope().changed(&prior, &prior)?.is_empty());
        assert!(matches!(
            fixture.scope().changed(&fixture.inventory("")?, &prior),
            Err(S3RequestFailure::ManifestRollback)
        ));
        let mut truncated = Fixture::page(&entry);
        truncated.body = Bytes::from(String::from_utf8(truncated.body.to_vec())?.replace(
            "<IsTruncated>false</IsTruncated>",
            "<IsTruncated>true</IsTruncated><NextContinuationToken>abc</NextContinuationToken>",
        ));
        let S3ManifestPage::More(pages) = fixture.scope().pages().accept(truncated.clone())? else {
            anyhow::bail!("missing continuation")
        };
        assert!(pages.accept(Fixture::page(&entry)).is_err());
        let S3ManifestPage::More(pages) = fixture.scope().pages().accept(truncated)? else {
            anyhow::bail!("missing continuation")
        };
        assert!(
            matches!(pages.accept(Fixture::page(""))?, S3ManifestPage::Complete(current) if current == prior)
        );
        Ok(())
    }

    #[test]
    fn response_budget_includes_prior_chunks_and_accepts_the_exact_limit() -> anyhow::Result<()> {
        let bound = u32::try_from(MAX_MARKER_BYTES)?;
        assert!(S3SegmentSize::from(0).check().is_err());
        S3SegmentSize::from(bound).check()?;
        assert!(S3SegmentSize::from(bound + 1).check().is_err());
        for (payload, limit) in [
            (S3HeadPayload::Listing, MAX_LIST_BYTES),
            (S3HeadPayload::Marker, MAX_MARKER_BYTES),
            (S3HeadPayload::Segment, MAX_MARKER_BYTES),
        ] {
            let chunk = Bytes::from_static(b"x");
            let full = payload
                .body()
                .with_chunk(&Bytes::from(vec![0; limit - 1]))?
                .with_chunk(&chunk)?;
            assert!(matches!(
                full.with_chunk(&chunk),
                Err(S3RequestFailure::MalformedResponse)
            ));
        }
        Ok(())
    }
}
