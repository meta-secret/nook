#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! S3-compatible storage: the core's signed requests, sent with `reqwest`.
//!
//! nook-core addresses, signs, and classifies every request; this module only
//! sends each one exactly as built and hands the status and body back. A
//! failure keeps its category and status: never the request URL, the
//! `Authorization` header, the secret, or the response body. Requests address
//! only keys the event layout builds; a listed key is read back, never sent.

mod heads;
mod placement;
mod segment_cache;
mod vault_listing;

pub(crate) use heads::{S3Discovery, S3Publication};
pub(crate) use segment_cache::SegmentCache;

use std::collections::BTreeSet;
use std::future;
use std::time::{Duration, UNIX_EPOCH};

use js_sys::Date;
use nook_core::{
    EventId, EventLogNamespaceKind, EventStorageBytes, PlacedNamespace, S3Connection,
    S3EventAddress, S3ExistingEvent, S3HttpRequest, S3IdentityFolder, S3ListObjects, S3ListPage,
    S3ListedEvent, S3ListedKey, S3ListedNamespace, S3ListingContinuation, S3ObjectListing,
    S3ObjectRead, S3ObjectUpload, S3ObjectWrite, S3RequestFailure, S3RequestSigner, S3Response,
};
use reqwest::{Client, Request, Response};

use super::checked_event_write::CheckedEventWrite;
use super::event_store::EventStore;
use super::remote_event::RemoteEventRead;
use crate::NookError;

pub(crate) use vault_listing::S3VaultListing;

/// One S3 location, reached with this device's key.
#[derive(Clone, Copy)]
pub(crate) struct S3Storage<'a> {
    pub(crate) connection: &'a S3Connection,
}

impl S3Storage<'_> {
    /// Signs at the browser clock's current instant. Each request is signed
    /// when it is built, so a long listing never sends a stale signature.
    fn signer(&self) -> S3RequestSigner<'_> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Date.now() is a whole, non-negative millisecond count far below u64::MAX; \
                      `as` saturates otherwise, and the signer refuses an unsignable time"
        )]
        let milliseconds = Date::now() as u64;
        S3RequestSigner {
            connection: self.connection,
            time: UNIX_EPOCH + Duration::from_millis(milliseconds),
        }
    }

    /// Send one signed request exactly as built. The URL sets `Host`; a
    /// failed fetch, a refused CORS preflight included, is a network failure
    /// without the URL.
    async fn execute(request: S3HttpRequest) -> Result<Response, NookError> {
        let request =
            Request::try_from(request).map_err(|error| NookError::Network(error.without_url()))?;
        Client::new()
            .execute(request)
            .await
            .map_err(|error| NookError::Network(error.without_url()))
    }

    async fn send(request: S3HttpRequest) -> Result<S3Response, NookError> {
        let response = Self::execute(request).await?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|error| NookError::Network(error.without_url()))?;
        Ok(S3Response { status, body })
    }

    /// Consume each page before fetching the next. A continuation belongs
    /// only to this listing, never to a later sync or another prefix.
    async fn list(
        &self,
        prefix: String,
        mut visit: impl FnMut(&S3ObjectListing),
    ) -> Result<(), NookError> {
        let mut continuations = BTreeSet::new();
        let mut listing = S3ListObjects {
            prefix,
            page: S3ListPage::First,
        };
        loop {
            let answer = Self::send(self.signer().list_objects(&listing)?)
                .await?
                .into_listing()?;
            visit(&answer);
            match answer.continuation {
                S3ListingContinuation::Complete => return Ok(()),
                S3ListingContinuation::Continues(token) => {
                    if !continuations.insert(token.clone()) {
                        return Err(S3RequestFailure::MalformedResponse.into());
                    }
                    listing.page = S3ListPage::After(token);
                }
            }
        }
    }

    /// Every namespace of one kind at this location, each in the identity
    /// folder that files it; unrelated folders are ignored.
    pub(crate) async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        let connection = self.connection;
        let mut identities = BTreeSet::new();
        self.list(connection.identity_folders_listing(), |page| {
            for folder in &page.folders {
                if let S3IdentityFolder::Identity(identity) =
                    connection.listed_identity_folder(folder)
                {
                    identities.insert(identity);
                }
            }
        })
        .await?;
        let mut placed = Vec::new();
        for identity in identities {
            self.list(connection.identity_namespaces_listing(&identity), |page| {
                placed.extend(
                    page.folders
                        .iter()
                        .filter_map(|folder| match connection.listed_namespace(folder) {
                            S3ListedNamespace::Namespace(namespace) => Some(namespace),
                            S3ListedNamespace::Unrelated => None,
                        })
                        .filter(|namespace| {
                            namespace.identity() == &identity && namespace.location().kind() == kind
                        }),
                );
            })
            .await?;
        }
        Ok(placed)
    }
}

/// One namespace's events at an S3 location.
#[derive(Clone, Copy)]
pub(crate) struct S3EventStore<'a> {
    pub(crate) storage: S3Storage<'a>,
    pub(crate) placed: &'a PlacedNamespace,
}

impl S3EventStore<'_> {
    /// Only explicit removal enumerates raw objects, including interrupted uploads.
    async fn admin_event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        let connection = self.storage.connection;
        let mut ids = BTreeSet::new();
        self.storage
            .list(connection.namespace_listing(self.placed), |page| {
                ids.extend(page.keys.iter().filter_map(|key| {
                    match connection.listed_event(S3ListedKey {
                        placed: self.placed,
                        key,
                    }) {
                        S3ListedEvent::Event(event_id) => Some(event_id),
                        S3ListedEvent::Unrelated => None,
                    }
                }));
            })
            .await?;
        Ok(ids)
    }

    /// Create one event object. A key already taken is read back: the same
    /// bytes mean the event is stored, any other bytes fail the write.
    async fn upload_event(&self, checked: &CheckedEventWrite<'_>) -> Result<(), NookError> {
        let event_id = checked.event_id();
        let event = S3EventAddress {
            placed: self.placed,
            event_id,
        };
        let requested = EventStorageBytes::from(checked.bytes().to_vec());
        let request = self.storage.signer().put_object_if_absent(S3ObjectUpload {
            event,
            body: &requested,
        })?;
        match S3Storage::head_status(request).await?.into_object_write()? {
            S3ObjectWrite::Created => Ok(()),
            S3ObjectWrite::AlreadyExists => {
                let stored = S3Storage::send(self.storage.signer().get_object(event)?)
                    .await?
                    .into_object_read()?;
                Ok(S3ExistingEvent {
                    event_id,
                    requested: &requested,
                }
                .settle(stored)?)
            }
        }
    }
}

impl EventStore for S3EventStore<'_> {
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        self.discover_event_ids(&mut S3Discovery::default()).await
    }

    /// A published immutable event disappearing invalidates the entire read.
    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        let request = self.storage.signer().get_object(S3EventAddress {
            placed: self.placed,
            event_id,
        })?;
        Ok(match S3Storage::send(request).await?.into_object_read()? {
            S3ObjectRead::Found(bytes) => RemoteEventRead::Retrieved(bytes),
            S3ObjectRead::Absent => {
                return Err(S3RequestFailure::EventConflictUnresolved {
                    event_id: event_id.clone(),
                }
                .into());
            }
        })
    }

    /// Only a publisher-bound batch can make an S3 write discoverable.
    fn put_checked(
        &self,
        _checked: CheckedEventWrite<'_>,
    ) -> impl Future<Output = Result<(), NookError>> {
        future::ready(Err(NookError::Serialization(
            "S3 publication requires a device".to_owned(),
        )))
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        let pins = SegmentCache::before_removal(self).await?;
        let events = self.admin_event_ids().await?;
        self.remove_heads().await?;
        for event_id in events {
            let request = self.storage.signer().delete_object(S3EventAddress {
                placed: self.placed,
                event_id: &event_id,
            })?;
            S3Storage::head_status(request)
                .await?
                .into_object_deletion()?;
        }
        self.require_removed().await?;
        self.remove_placement().await?;
        SegmentCache::retire(self, pins).await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::{S3Discovery, S3EventStore, S3Publication, S3Storage};
    use crate::NookError;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::event_store::EventStore;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};

    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        DeviceId, EventLogNamespaceKind, IdentityId, PlacedNamespace, S3Connection, S3HeadMarker,
        S3ManifestPage, S3RequestFailure, S3Response, S3SegmentWrite, StoreId,
    };
    use std::{collections::BTreeSet, str};
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    /// The digest of an event the listing names but no object holds.
    const DIGEST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
    const KEYS: &str = "e2e/meta-secret-nook/idn_abcdefghijk/store_testtoken11/events";

    pub(super) struct Fixture {
        connection: S3Connection,
        vault: PlacedNamespace,
        event: EventFixture,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                connection: {
                    let mut draft = WasmFixture::s3_draft();
                    draft.key_prefix = StoreId::generate()?.to_string();
                    S3Connection::try_from(draft)?
                },
                vault: PlacedNamespace::vault(
                    IdentityId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_testtoken11")?,
                ),
                event: EventFixture::new()?,
            })
        }

        fn body(&self) -> anyhow::Result<&str> {
            Ok(str::from_utf8(&self.event.bytes)?)
        }

        fn store(&self) -> S3EventStore<'_> {
            S3EventStore {
                storage: S3Storage {
                    connection: &self.connection,
                },
                placed: &self.vault,
            }
        }
    }

    /// An S3 answer: a status and an XML or event body.
    fn answer(method: &'static str, url_contains: &str, status: u16, body: &str) -> FetchRoute {
        FetchRoute {
            method,
            url_contains: url_contains.to_owned(),
            status,
            body: body.to_owned(),
        }
    }

    fn listing(keys: &[String]) -> String {
        let contents = keys.iter().fold(String::new(), |contents, key| {
            contents + "<Contents><Key>" + key + "</Key></Contents>"
        });
        format!("<ListBucketResult><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>")
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn cyclic_pages_fail_before_a_partial_inventory_can_delete_events() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let page = |token: &str| {
            format!(
                "<ListBucketResult><IsTruncated>true</IsTruncated>\
             <Contents><Key>{KEYS}/{DIGEST}.yaml</Key></Contents>\
             <NextContinuationToken>{token}</NextContinuationToken></ListBucketResult>"
            )
        };
        let stub = FetchStub::install(vec![
            answer("GET", "list-type=2", 200, &page("a")),
            answer("GET", "continuation-token=a", 200, &page("b")),
            answer("GET", "continuation-token=b", 200, &page("a")),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        let result = fixture.store().delete_events().await;
        assert!(matches!(
            result,
            Err(NookError::S3Request(S3RequestFailure::MalformedResponse))
        ));
        assert_eq!(stub.calls().len(), 3);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn namespaces_are_read_from_identity_folders_and_unrelated_folders_ignored()
    -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        fixture.connection = WasmFixture::s3_connection()?;
        let _stub = FetchStub::install(vec![
            answer(
                "GET",
                "prefix=e2e%2Fmeta-secret-nook%2F",
                200,
                "<ListBucketResult><IsTruncated>false</IsTruncated>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_abcdefghijk/</Prefix></CommonPrefixes>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_abcdefghijk/</Prefix></CommonPrefixes>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/backups/</Prefix></CommonPrefixes>\
                 </ListBucketResult>",
            ),
            answer(
                "GET",
                "prefix=e2e%2Fmeta-secret-nook%2Fidn_abcdefghijk%2F",
                200,
                "<ListBucketResult><IsTruncated>false</IsTruncated>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_abcdefghijk/log/</Prefix></CommonPrefixes>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/</Prefix></CommonPrefixes>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_lmnopqrstuv/store_abcdefghijk/</Prefix></CommonPrefixes>\
                 <CommonPrefixes><Prefix>e2e/meta-secret-nook/idn_abcdefghijk/archive/</Prefix></CommonPrefixes>\
                 </ListBucketResult>",
            ),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        let vaults = S3Storage {
            connection: &fixture.connection,
        }
        .namespaces(EventLogNamespaceKind::Vault)
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(
            vaults,
            vec![PlacedNamespace::vault(
                IdentityId::parse("idn_abcdefghijk")?,
                StoreId::parse("store_abcdefghijk")?,
            )]
        );
        Ok(())
    }
}
