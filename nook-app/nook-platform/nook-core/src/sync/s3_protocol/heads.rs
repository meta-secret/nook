#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Optional S3 wake hints. A marker may be lost, overwritten or forged.
//! It nominates immutable events for verification, never a complete inventory.
use std::collections::BTreeMap;

use bytes::Bytes;
use http::Request;
use quick_xml::de;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::{
    S3HttpRequest, S3ListObjects, S3ListPage, S3RequestFailure, S3RequestSigner, S3Response,
    S3SigningError,
};
use crate::{DeviceId, EventId, PlacedNamespace, S3Connection};

const MAX_HEADS: usize = 128;
const MAX_LIST_BYTES: usize = 256 * 1024;
const MAX_MARKER_BYTES: usize = 16 * 1024;

/// Each advisory response has its own byte budget.
#[derive(Clone, Copy)]
pub enum S3HeadPayload {
    Listing,
    Marker,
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
            Self::Marker => MAX_MARKER_BYTES,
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
    pub fn with_chunk(mut self, chunk: Bytes) -> Result<Self, S3RequestFailure> {
        self.payload.check_chunk(&self.received, &chunk)?;
        self.received.extend_from_slice(&chunk);
        Ok(self)
    }
}

impl From<S3HeadBody> for Bytes {
    fn from(body: S3HeadBody) -> Self {
        body.received.into()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Placement(String);
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Publisher(String);
#[derive(Clone, PartialEq, Eq)]
struct Validator([u8; 32]);

/// Inputs from the authenticated local session after confirmed event uploads.
#[derive(Clone, Copy)]
pub struct S3HeadPublication<'a> {
    pub publisher: &'a DeviceId,
    pub heads: &'a [EventId],
}

/// A single placed namespace at its currently authorised S3 location.
#[derive(Clone, Copy)]
pub struct S3HeadNamespace<'a> {
    pub connection: &'a S3Connection,
    pub placed: &'a PlacedNamespace,
}

/// Local, session-only comparison state. Neither keys nor marker bodies are cached.
#[derive(Clone, PartialEq, Eq)]
pub struct S3PublisherHeads {
    generation: Zeroizing<[u8; 32]>,
    validators: BTreeMap<Publisher, Validator>,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "IsTruncated")]
    truncated: bool,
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

#[derive(Serialize, Deserialize)]
enum Version {
    V1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Announcement {
    version: Version,
    placement: Placement,
    publisher: Publisher,
    nonce: [u8; 16],
    heads: Vec<EventId>,
}

/// A verified *address* only. Its body and all nominated events remain untrusted.
pub struct S3HeadMarker {
    placement: Placement,
    publisher: Publisher,
}

impl S3HeadNamespace<'_> {
    fn placement(self) -> Placement {
        Placement(hex::encode(Sha256::digest(self.placed.root())))
    }

    fn prefix(self) -> String {
        self.connection
            .key_prefix
            .key_of(&format!("meta-secret-nook-heads/{}/", self.placement().0))
    }

    fn generation(self) -> Zeroizing<[u8; 32]> {
        let mut hash = Sha256::new();
        for part in [
            self.connection.endpoint.as_str(),
            self.connection.region.as_str(),
            self.connection.bucket.as_str(),
            &self.prefix(),
            self.connection.access_key_id.as_str(),
            self.connection.secret_access_key.expose(),
        ] {
            hash.update(part.len().to_be_bytes());
            hash.update(part.as_bytes());
        }
        Zeroizing::new(hash.finalize().into())
    }

    #[must_use]
    pub fn matches_scope(self, prior: &S3PublisherHeads) -> bool {
        self.generation() == prior.generation
    }

    #[must_use]
    pub fn listing(self) -> S3ListObjects {
        S3ListObjects {
            prefix: self.prefix(),
            page: S3ListPage::First,
        }
    }

    /// A larger directory simply cannot be used for a bounded interactive wake.
    /// No prefix or partial page is ever treated as a complete set of publishers.
    pub fn inventory(self, response: S3Response) -> Result<S3PublisherHeads, S3RequestFailure> {
        let malformed = S3RequestFailure::MalformedResponse;
        let body = response.successful_body()?;
        S3HeadPayload::Listing.check_chunk(&[], &body)?;
        let listing: Listing = de::from_reader(body.as_ref()).map_err(|_| malformed.clone())?;
        if listing.truncated || listing.entries.len() > MAX_HEADS {
            return Err(malformed);
        }
        let prefix = self.prefix();
        let mut validators = BTreeMap::new();
        for entry in listing.entries {
            let id = entry
                .key
                .strip_prefix(&prefix)
                .and_then(|key| key.strip_suffix(".json"))
                .ok_or_else(|| malformed.clone())?;
            if id.len() != 64
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                || entry.tag.trim().is_empty()
                || entry.tag.len() > 256
            {
                return Err(malformed);
            }
            let tag = Validator(Sha256::digest(entry.tag).into());
            if validators.insert(Publisher(id.to_owned()), tag).is_some() {
                return Err(malformed);
            }
        }
        Ok(S3PublisherHeads {
            generation: self.generation(),
            validators,
        })
    }

    pub fn changed(
        self,
        latest: &S3PublisherHeads,
        previous: &S3PublisherHeads,
    ) -> Result<Vec<S3HeadMarker>, S3RequestFailure> {
        if !self.matches_scope(latest) || !latest.same_scope(previous) {
            return Err(S3RequestFailure::MalformedResponse);
        }
        let placement = self.placement();
        Ok(latest
            .validators
            .iter()
            .filter(|(publisher, tag)| previous.validators.get(*publisher) != Some(*tag))
            .map(|(publisher, _)| S3HeadMarker {
                placement: placement.clone(),
                publisher: publisher.clone(),
            })
            .collect())
    }

    /// Explicit removal can address only the validated publishers from this scope.
    pub fn removal(
        self,
        current: &S3PublisherHeads,
    ) -> Result<Vec<S3HeadMarker>, S3RequestFailure> {
        self.changed(
            current,
            &S3PublisherHeads {
                generation: self.generation(),
                validators: BTreeMap::new(),
            },
        )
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

impl S3HeadMarker {
    pub fn delete(self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer
            .sign(Request::delete(signer.key_url(&self.key(signer.connection))).body(Bytes::new()))
    }

    fn key(&self, connection: &S3Connection) -> String {
        connection.key_prefix.key_of(&format!(
            "meta-secret-nook-heads/{}/{}.json",
            self.placement.0, self.publisher.0
        ))
    }

    pub fn read(&self, signer: S3RequestSigner<'_>) -> Result<S3HttpRequest, S3SigningError> {
        signer.sign(Request::get(signer.key_url(&self.key(signer.connection))).body(Bytes::new()))
    }

    /// Accumulate only a complete, bounded set of candidates for the graph verifier.
    pub fn collect(
        self,
        response: S3Response,
        mut candidates: Vec<EventId>,
    ) -> Result<Vec<EventId>, S3RequestFailure> {
        let body = response.successful_body()?;
        S3HeadPayload::Marker.check_chunk(&[], &body)?;
        let marker: Announcement =
            serde_json::from_slice(&body).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if marker.placement != self.placement
            || marker.publisher != self.publisher
            || marker.heads.is_empty()
            || marker.heads.len() > MAX_HEADS
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        candidates.extend(marker.heads);
        if candidates.len() > MAX_HEADS {
            return Err(S3RequestFailure::MalformedResponse);
        }
        Ok(candidates)
    }
}

impl S3RequestSigner<'_> {
    /// Same-device races can overwrite this hint, never an immutable event.
    /// A nonce gives repeated publications of the same tips distinct bodies.
    pub fn publish_head(
        self,
        placed: &PlacedNamespace,
        request: S3HeadPublication<'_>,
    ) -> Result<S3HttpRequest, S3SigningError> {
        if request.heads.is_empty() || request.heads.len() > MAX_HEADS {
            return Err(S3SigningError::Unsignable);
        }
        let placement = S3HeadNamespace {
            connection: self.connection,
            placed,
        }
        .placement();
        let publisher = Publisher(hex::encode(
            Sha256::new()
                .chain_update(&placement.0)
                .chain_update(request.publisher.as_str())
                .finalize(),
        ));
        let marker = S3HeadMarker {
            placement,
            publisher,
        };
        let url = self.key_url(&marker.key(self.connection));
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| S3SigningError::Unsignable)?;
        let announcement = Announcement {
            version: Version::V1,
            placement: marker.placement,
            publisher: marker.publisher,
            nonce,
            heads: request.heads.to_vec(),
        };
        let body = serde_json::to_vec(&announcement).map_err(|_| S3SigningError::Unsignable)?;
        self.sign(Request::put(url).body(Bytes::from(body)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IdentityId, S3ConnectionDraft, StoreId};
    use http::StatusCode;
    use std::time::{Duration, UNIX_EPOCH};
    use std::{slice, str};

    #[test]
    fn response_budget_includes_prior_chunks_and_accepts_the_exact_limit() -> anyhow::Result<()> {
        for (payload, limit) in [
            (S3HeadPayload::Listing, MAX_LIST_BYTES),
            (S3HeadPayload::Marker, MAX_MARKER_BYTES),
        ] {
            let chunk = Bytes::from_static(b"x");
            let full = payload
                .body()
                .with_chunk(Bytes::from(vec![0; limit - 1]))?
                .with_chunk(chunk.clone())?;
            assert!(matches!(
                full.with_chunk(chunk),
                Err(S3RequestFailure::MalformedResponse)
            ));
        }
        Ok(())
    }

    struct Fixture {
        connection: S3Connection,
        placed: PlacedNamespace,
        device: DeviceId,
        head: EventId,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                connection: S3Connection::try_from(S3ConnectionDraft::fixture())?,
                placed: PlacedNamespace::vault(
                    IdentityId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_abcdefghijk")?,
                ),
                device: DeviceId::parse("0123456789abcdef")?,
                head: EventId::from_sha256_hex(&"ac".repeat(32))?,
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

        fn put(&self) -> Result<S3HttpRequest, S3SigningError> {
            self.signer().publish_head(
                &self.placed,
                S3HeadPublication {
                    publisher: &self.device,
                    heads: slice::from_ref(&self.head),
                },
            )
        }

        fn inventory(&self, entries: &str) -> Result<S3PublisherHeads, S3RequestFailure> {
            self.scope().inventory(S3Response {
                status: StatusCode::OK,
                body: Bytes::from(format!(
                    "<ListBucketResult><IsTruncated>false</IsTruncated>{entries}</ListBucketResult>"
                )),
            })
        }

        fn entry(&self, tag: &str) -> anyhow::Result<String> {
            let marker: Announcement = serde_json::from_slice(self.put()?.body())?;
            Ok(format!(
                "<Contents><Key>{}{}.json</Key><ETag>&#34;{tag}&#34;</ETag></Contents>",
                self.scope().prefix(),
                marker.publisher.0
            ))
        }
    }

    #[test]
    fn same_device_republishes_only_a_hint_and_only_changed_publishers_are_read()
    -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let first = fixture.put()?;
        let next = fixture.put()?;
        assert_eq!(first.uri(), next.uri());
        assert_ne!(first.body(), next.body());
        assert!(!first.headers().contains_key("if-none-match"));
        assert!(first.headers().contains_key("authorization"));
        assert!(first.uri().path().contains("/meta-secret-nook-heads/"));
        assert!(!first.uri().path().contains("/events/"));
        for value in [
            fixture.device.as_str(),
            fixture.placed.identity().as_str(),
            fixture.connection.secret_access_key.expose(),
        ] {
            assert!(!first.uri().path().contains(value));
            assert!(!str::from_utf8(first.body())?.contains(value));
        }
        let old = fixture.entry("v1")?;
        let new = fixture.entry("v2")?;
        fixture.device = DeviceId::parse("fedcba9876543210")?;
        let other = fixture.entry("stable")?;
        let before = fixture.inventory(&format!("{old}{other}"))?;
        let latest = fixture.inventory(&format!("{other}{new}"))?;
        assert!(fixture.scope().changed(&before, &before)?.is_empty());
        let mut changes = fixture.scope().changed(&latest, &before)?;
        assert_eq!(changes.len(), 1);
        let marker = changes
            .pop()
            .ok_or_else(|| anyhow::anyhow!("missing publisher"))?;
        assert_eq!(marker.read(fixture.signer())?.uri(), first.uri());
        let candidates = marker.collect(
            S3Response {
                status: StatusCode::OK,
                body: next.into_body(),
            },
            Vec::new(),
        )?;
        assert_eq!(candidates, Vec::from([fixture.head]));
        Ok(())
    }

    #[test]
    fn authorization_and_placement_changes_isolate_prior_markers() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let baseline = fixture.inventory("")?;
        let mut rotated = S3ConnectionDraft::fixture();
        rotated.secret_access_key.push('x');
        let other = S3Connection::try_from(rotated)?;
        let changed = S3HeadNamespace {
            connection: &other,
            placed: &fixture.placed,
        };
        assert!(!changed.matches_scope(&baseline));
        assert!(changed.changed(&baseline, &baseline).is_err());
        let other_log = PlacedNamespace::identity_log(fixture.placed.identity().clone());
        let moved = S3HeadNamespace {
            placed: &other_log,
            ..fixture.scope()
        };
        assert!(!moved.matches_scope(&baseline));
        assert!(moved.changed(&baseline, &baseline).is_err());
        Ok(())
    }

    #[test]
    fn malformed_or_partial_marker_sets_never_produce_candidate_events() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let entry = fixture.entry("v1")?;
        assert!(fixture.inventory(&format!("{entry}{entry}")).is_err());
        assert!(
            fixture
                .inventory(&entry.replace(".json", "/../evil.json"))
                .is_err()
        );
        assert!(
            fixture
                .scope()
                .inventory(S3Response {
                    status: StatusCode::OK,
                    body: Bytes::from_static(
                        b"<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>"
                    ),
                })
                .is_err()
        );
        let baseline = fixture.inventory("")?;
        let latest = fixture.inventory(&entry)?;
        let mut other = Fixture::new()?;
        other.device = DeviceId::parse("fedcba9876543210")?;
        for body in [
            other.put()?.into_body(),
            Bytes::from(vec![0; MAX_MARKER_BYTES + 1]),
            Bytes::from_static(b"{}"),
        ] {
            let marker = fixture
                .scope()
                .changed(&latest, &baseline)?
                .pop()
                .ok_or_else(|| anyhow::anyhow!("missing marker"))?;
            assert!(
                marker
                    .collect(
                        S3Response {
                            status: StatusCode::OK,
                            body
                        },
                        Vec::new()
                    )
                    .is_err()
            );
        }
        let candidates = (0..MAX_HEADS)
            .map(|index| EventId::from_sha256_hex(&format!("{index:064x}")))
            .collect::<Result<Vec<_>, _>>()?;
        let marker = fixture
            .scope()
            .changed(&latest, &baseline)?
            .pop()
            .ok_or_else(|| anyhow::anyhow!("missing marker"))?;
        assert!(
            marker
                .collect(
                    S3Response {
                        status: StatusCode::OK,
                        body: fixture.put()?.into_body()
                    },
                    candidates
                )
                .is_err()
        );
        Ok(())
    }
}
