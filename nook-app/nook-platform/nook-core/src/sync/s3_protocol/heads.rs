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
use quick_xml::de;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

use super::{
    S3HttpRequest, S3ListObjects, S3ListPage, S3RequestFailure, S3RequestSigner, S3Response,
    S3SigningError,
};
use crate::{DeviceId, EventId, EventLogLocation, PlacedNamespace, S3Connection, StoreId};
const MAX_PUBLISHERS: usize = 4096;
const MAX_PAGES: usize = 128;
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

#[derive(Clone, PartialEq, Eq)]
pub struct S3PublisherHeads {
    generation: Zeroizing<[u8; 32]>,
    validators: BTreeMap<DigestKey, Validator>,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "IsTruncated")]
    truncated: bool,
    #[serde(rename = "NextContinuationToken", default)]
    next: String,
    #[serde(rename = "Contents", default)]
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "Key")]
    key: String,
    #[serde(rename = "ETag")]
    tag: String,
}

pub struct S3ManifestPages {
    listing: S3ListObjects,
    seen: BTreeSet<String>,
    inventory: S3PublisherHeads,
}

pub enum S3ManifestPage {
    More(S3ManifestPages),
    Complete(S3PublisherHeads),
}

impl S3ManifestPages {
    #[must_use]
    pub fn listing(&self) -> S3ListObjects {
        self.listing.clone()
    }

    pub fn accept(mut self, response: S3Response) -> Result<S3ManifestPage, S3RequestFailure> {
        let body = response.successful_body()?;
        S3HeadPayload::Listing.check_chunk(&[], &body)?;
        let page: Listing =
            de::from_reader(body.as_ref()).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if self
            .inventory
            .validators
            .len()
            .saturating_add(page.entries.len())
            > MAX_PUBLISHERS
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        for entry in page.entries {
            let publisher = DigestKey::listed(&entry.key, &self.listing.prefix)?;
            let validator = Validator::try_from(entry.tag)?;
            if self
                .inventory
                .validators
                .insert(publisher, validator)
                .is_some()
            {
                return Err(S3RequestFailure::MalformedResponse);
            }
        }
        match (page.truncated, page.next.is_empty()) {
            (false, true) => Ok(S3ManifestPage::Complete(self.inventory)),
            (true, false) => {
                if self.seen.len() + 1 >= MAX_PAGES
                    || page.next.len() > 4096
                    || !self.seen.insert(page.next.clone())
                {
                    return Err(S3RequestFailure::MalformedResponse);
                }
                self.listing.page = S3ListPage::After(page.next);
                Ok(S3ManifestPage::More(self))
            }
            (true, true) | (false, false) => Err(S3RequestFailure::MalformedResponse),
        }
    }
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
            &connection.identity_folders_listing(),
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
    /// A restart must still detect a vault moved under a different identity.
    /// Its denial-only floor uses the logical log, while every segment binds
    /// the full placement. Neither key contains provider credentials.
    #[must_use]
    pub fn cache_key(self) -> String {
        match self.placed.location() {
            EventLogLocation::Vault(store) => Self::vault_cache_key(self.connection, store),
            EventLogLocation::Identity(identity) => hex::encode(
                Sha256::new()
                    .chain_update(Address::provider(self.connection).0)
                    .chain_update(b"identity:")
                    .chain_update(identity.as_str())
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
            self.placed.identity_dir(),
            self.placed.folder_name()
        ))
    }

    fn generation(self) -> Zeroizing<[u8; 32]> {
        let hash = Sha256::new()
            .chain_update(Address::provider(self.connection).0)
            .chain_update(Sha256::digest(self.placed.root()))
            .chain_update(self.connection.secret_access_key.expose());
        Zeroizing::new(hash.finalize().into())
    }

    #[must_use]
    pub fn matches_scope(self, prior: &S3PublisherHeads) -> bool {
        self.generation() == prior.generation
    }

    #[must_use]
    pub fn listing(self) -> S3ListObjects {
        S3ListObjects {
            prefix: format!("{}/manifests/", self.directory()),
            page: S3ListPage::First,
        }
    }

    #[must_use]
    pub fn pages(self) -> S3ManifestPages {
        S3ManifestPages {
            listing: self.listing(),
            seen: BTreeSet::new(),
            inventory: S3PublisherHeads {
                generation: self.generation(),
                validators: BTreeMap::new(),
            },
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
        device: &DeviceId,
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
        self.generation == other.generation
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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pointer {
    version: Version,
    placement: DigestKey,
    publisher: DigestKey,
    tip: DigestKey,
}

#[derive(Serialize, Deserialize)]
enum Previous {
    First,
    Prior(DigestKey),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SegmentWire {
    version: Version,
    placement: DigestKey,
    publisher: DigestKey,
    event: EventId,
    previous: Previous,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct S3Segment {
    address: Address,
    digest: DigestKey,
}

pub struct S3SegmentEntry {
    pub event: EventId,
    pub previous: S3PreviousSegment,
}

pub enum S3PreviousSegment {
    First,
    Prior(S3Segment),
}

pub struct S3SegmentWrite {
    marker: S3HeadMarker,
    segment: S3Segment,
    body: Bytes,
}

/// Checked before allocating a browser cache value.
pub struct S3SegmentSize;

impl TryFrom<u32> for S3SegmentSize {
    type Error = S3RequestFailure;
    fn try_from(length: u32) -> Result<Self, Self::Error> {
        if length == 0 || length as usize > MAX_MARKER_BYTES {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(Self)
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
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(S3Segment {
            address: self.address.clone(),
            digest: wire.tip,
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
        self.prepare(Previous::Prior(prior.digest.clone()), event)
    }

    fn prepare(
        &self,
        previous: Previous,
        event: &EventId,
    ) -> Result<S3SegmentWrite, S3RequestFailure> {
        let wire = SegmentWire {
            version: Version::V1,
            placement: self.address.placement.clone(),
            publisher: self.address.publisher.clone(),
            event: event.clone(),
            previous,
        };
        let body = Bytes::from(
            serde_json::to_vec(&wire).map_err(|_| S3RequestFailure::MalformedResponse)?,
        );
        let segment = S3Segment {
            address: self.address.clone(),
            digest: DigestKey::hash(&body),
        };
        Ok(S3SegmentWrite {
            marker: self.clone(),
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
        let previous = match wire.previous {
            Previous::First => S3PreviousSegment::First,
            Previous::Prior(digest) => S3PreviousSegment::Prior(Self {
                address: self.address.clone(),
                digest,
            }),
        };
        Ok(S3SegmentEntry {
            event: wire.event,
            previous,
        })
    }
}

impl S3SegmentWrite {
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
            version: Version::V1,
            placement: self.marker.address.placement.clone(),
            publisher: self.marker.address.publisher.clone(),
            tip: self.segment.digest.clone(),
        };
        let body = serde_json::to_vec(&pointer).map_err(|_| S3SigningError::Unsignable)?;
        let request = Request::put(self.marker.url(signer)?);
        let conditional = match &self.marker.condition {
            Condition::Missing => request.header(IF_NONE_MATCH, "*"),
            Condition::Existing(tag) => request.header(IF_MATCH, tag.0.as_str()),
        };
        signer.sign(conditional.body(Bytes::from(body)))
    }
}
