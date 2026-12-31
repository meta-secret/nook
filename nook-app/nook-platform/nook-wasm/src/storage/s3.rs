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
mod transport;
use transport::{Classified, SignedFor};
mod vault_listing;

pub(crate) use heads::{S3Discovery, S3Publication};
pub(crate) use segment_cache::SegmentCache;

use std::collections::BTreeSet;
use std::time::{Duration, UNIX_EPOCH};

use js_sys::Date;
use nook_core::{
    EventId, EventLogNamespaceKind, EventStorageBytes, PlacedNamespace, S3Connection,
    S3EventAddress, S3ExistingEvent, S3KeyringFolder, S3ListObjects, S3ListPage, S3ListedEvent,
    S3ListedKey, S3ListedNamespace, S3ListingContinuation, S3ObjectDeletion, S3ObjectListing,
    S3ObjectRead, S3ObjectUpload, S3ObjectWrite, S3Request, S3RequestFailure, S3RequestSigner,
    S3Response,
};
use reqwest::StatusCode;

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
            let answer = S3ObjectListing::try_from(
                self.signer()
                    .list_objects(&listing)
                    .signed_for(S3Request::ObjectList)?
                    .send()
                    .await?,
            )
            .at(S3Request::ObjectList)?;
            visit(&answer);
            match answer.continuation {
                S3ListingContinuation::Complete => return Ok(()),
                S3ListingContinuation::Continues(token) => {
                    if !continuations.insert(token.clone()) {
                        return Err(NookError::S3Request {
                            request: S3Request::ObjectList,
                            failure: S3RequestFailure::MalformedResponse,
                        });
                    }
                    listing.page = S3ListPage::After(token);
                }
            }
        }
    }

    /// Every namespace of one kind at this location, each in the keyring
    /// folder that files it; unrelated folders are ignored.
    pub(crate) async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        let connection = self.connection;
        let mut keyrings = BTreeSet::new();
        self.list(connection.keyring_folders_listing(), |page| {
            for folder in &page.folders {
                if let S3KeyringFolder::Keyring(keyring) = connection.listed_keyring_folder(folder)
                {
                    keyrings.insert(keyring);
                }
            }
        })
        .await?;
        let mut placed = Vec::new();
        for keyring in keyrings {
            self.list(connection.keyring_namespaces_listing(&keyring), |page| {
                placed.extend(
                    page.folders
                        .iter()
                        .filter_map(|folder| match connection.listed_namespace(folder) {
                            S3ListedNamespace::Namespace(namespace) => Some(namespace),
                            S3ListedNamespace::Unrelated => None,
                        })
                        .filter(|namespace| {
                            namespace.keyring() == &keyring
                                && nook_core::EventLogNamespaceKind::from(namespace.location())
                                    == kind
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
        for _ in 0..3 {
            let request = self
                .storage
                .signer()
                .put_object_if_absent(S3ObjectUpload {
                    event,
                    body: &requested,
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
                        self.storage
                            .signer()
                            .get_object(event)
                            .signed_for(S3Request::ObjectRead)?
                            .send()
                            .await?,
                    )
                    .at(S3Request::ObjectRead)?;
                    S3ExistingEvent {
                        event_id,
                        requested: &requested,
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

impl EventStore for S3EventStore<'_> {
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        self.discover_event_ids(&mut S3Discovery::default()).await
    }

    /// A published immutable event disappearing invalidates the entire read.
    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        let request = self.storage.signer().get_object(S3EventAddress {
            placed: self.placed,
            event_id,
        });
        Ok(
            match S3ObjectRead::try_from(request.signed_for(S3Request::ObjectRead)?.send().await?)
                .at(S3Request::ObjectRead)?
            {
                S3ObjectRead::Found(bytes) => RemoteEventRead::Retrieved(bytes),
                S3ObjectRead::Absent => {
                    return Err(NookError::S3Request {
                        request: S3Request::ObjectRead,
                        failure: S3RequestFailure::EventConflictUnresolved {
                            event_id: event_id.clone(),
                        },
                    });
                }
            },
        )
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        let pins = SegmentCache::before_removal(self).await?;
        let events = self.admin_event_ids().await?;
        let placement = self.placement_removal().await?;
        self.remove_heads().await?;
        for event_id in events {
            let request = self.storage.signer().delete_object(S3EventAddress {
                placed: self.placed,
                event_id: &event_id,
            });
            S3ObjectDeletion::try_from(
                request
                    .signed_for(S3Request::ObjectDelete)?
                    .head_status()
                    .await?,
            )
            .at(S3Request::ObjectDelete)?;
        }
        self.require_removed().await?;
        if let placement::PlacementRemoval::Vault(delete) = placement {
            S3ObjectDeletion::try_from(delete.head_status().await?).at(S3Request::ObjectDelete)?;
        }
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
        AppId, EventLogNamespaceKind, KeyringId, PlacedNamespace, S3Connection, S3HeadMarker,
        S3HeadNamespace, S3ListObjects, S3ManifestPage, S3ManifestPages, S3Request,
        S3RequestFailure, S3Response, S3SegmentWrite, StoreId,
    };
    use std::{collections::BTreeSet, mem, str};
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
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_testtoken11")?,
                ),
                event: EventFixture::new()?,
            })
        }
    }

    impl<'a> From<&'a Fixture> for S3EventStore<'a> {
        fn from(fixture: &'a Fixture) -> Self {
            Self {
                storage: S3Storage {
                    connection: &fixture.connection,
                },
                placed: &fixture.vault,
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
        let result = S3EventStore::from(&fixture).delete_events().await;
        assert!(matches!(
            result,
            Err(NookError::S3Request {
                failure: S3RequestFailure::MalformedResponse,
                ..
            })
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
    async fn namespaces_are_read_from_keyring_folders_and_unrelated_folders_ignored()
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
        let vaults = S3EventStore::from(&fixture)
            .storage
            .namespaces(EventLogNamespaceKind::Vault)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(
            vaults,
            vec![PlacedNamespace::vault(
                KeyringId::parse("idn_abcdefghijk")?,
                StoreId::parse("store_abcdefghijk")?,
            )]
        );
        Ok(())
    }
    const EMPTY: &str = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
    const LIST: &str = "%2Fmanifests%2F";
    const DEVICE: &str = "0123456789abcdef";

    pub(super) struct Published {
        pub(super) page: String,
        pub(super) pointer: String,
        pub(super) segment: String,
        path: String,
        marker_path: String,
    }

    impl Published {
        pub(super) fn new(
            store: &S3EventStore<'_>,
            write: &S3SegmentWrite,
        ) -> anyhow::Result<Self> {
            let request = write.publish(store.storage.signer())?;
            let key = request
                .uri()
                .path()
                .strip_prefix("/nook-dev/")
                .ok_or_else(|| anyhow::anyhow!("unexpected test bucket"))?;
            let segment = write.create(store.storage.signer())?;
            Ok(Self {
                page: format!(
                    "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>{key}</Key><ETag>&quot;v1&quot;</ETag></Contents></ListBucketResult>"
                ),
                pointer: str::from_utf8(request.body())?.to_owned(),
                segment: str::from_utf8(segment.body())?.to_owned(),
                path: segment.uri().path().to_owned(),
                marker_path: request.uri().path().to_owned(),
            })
        }

        pub(super) fn marker(store: &S3EventStore<'_>, page: &str) -> anyhow::Result<S3HeadMarker> {
            Self::publisher(store, page, DEVICE)
        }

        pub(super) fn publisher(
            store: &S3EventStore<'_>,
            page: &str,
            device: &str,
        ) -> anyhow::Result<S3HeadMarker> {
            let namespace = S3HeadNamespace::from(store);
            let S3ManifestPage::Complete(heads) =
                S3ManifestPages::from(namespace).accept(Self::response(page))?
            else {
                anyhow::bail!("test listing incomplete")
            };
            Ok(namespace.publisher(&heads, &AppId::parse(device)?)?)
        }

        fn response(body: &str) -> S3Response {
            S3Response {
                status: reqwest::StatusCode::OK,
                body: body.to_owned().into(),
            }
        }
    }
    impl From<&Published> for [FetchRoute; 3] {
        fn from(value: &Published) -> Self {
            [
                FetchRoute::ok("GET", LIST, &value.page),
                FetchRoute::ok("GET", &value.marker_path, &value.pointer),
                FetchRoute::ok("GET", &value.path, &value.segment),
            ]
        }
    }

    impl Fixture {
        fn placement(&self) -> anyhow::Result<FetchRoute> {
            let store = S3EventStore::from(self);
            let nook_core::S3Placement::Vault(claim) =
                nook_core::S3Placement::from(S3HeadNamespace::from(&store))
            else {
                anyhow::bail!("expected vault placement")
            };
            let body = claim.create(store.storage.signer())?;
            Ok(FetchRoute::ok(
                "GET",
                "/placements/",
                str::from_utf8(body.body())?,
            ))
        }
        fn published(&self) -> anyhow::Result<Published> {
            let store = S3EventStore::from(self);
            Published::new(
                &store,
                &Published::marker(&store, EMPTY)?.first(&self.event.event_id)?,
            )
        }
        async fn publish(&self) -> Result<(), NookError> {
            let location = self.vault.location();
            let event = self
                .event
                .checked(location)
                .map_err(|_| NookError::S3Request {
                    request: S3Request::ObjectWrite,
                    failure: S3RequestFailure::MalformedResponse,
                })?;
            S3EventStore::from(self)
                .publish_events(S3Publication {
                    publisher: &AppId::parse(DEVICE)?,
                    events: &[event],
                    approved: &BTreeSet::new(),
                    discovery: &mut S3Discovery::default(),
                })
                .await
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn warm_discovery_uses_only_the_manifest_list_and_rejects_disappearing_history()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = S3EventStore::from(&fixture);
        let first = fixture.published()?;
        let mut routes = Vec::from(<[FetchRoute; 3]>::from(&first));
        routes.extend([
            FetchRoute::ok("GET", LIST, &first.page),
            FetchRoute::ok("GET", LIST, &first.page),
            FetchRoute::ok("GET", LIST, EMPTY),
        ]);
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut discovery = S3Discovery::default();
        let ids = store
            .discover_event_ids(&mut discovery)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(ids, BTreeSet::from([fixture.event.event_id.clone()]));
        discovery
            .admit(&store)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(
            discovery
                .unchanged(&store)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?
        );
        assert_eq!(
            store
                .discover_event_ids(&mut discovery)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?,
            ids
        );
        assert!(matches!(
            store.event_ids().await,
            Err(NookError::S3Request {
                failure: S3RequestFailure::ManifestRollback,
                ..
            })
        ));
        assert_eq!(stub.calls().len(), 6);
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
    async fn lost_success_is_recovered_by_verifying_the_existing_event_without_republishing()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let first = fixture.published()?;
        let mut routes = vec![
            FetchRoute::ok("PUT", "/placements/", ""),
            FetchRoute::ok("GET", LIST, EMPTY),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::ok("PUT", &first.path, ""),
            FetchRoute::failing("PUT", "/manifests/", 503),
            FetchRoute::ok("PUT", "/placements/", ""),
        ];
        routes.extend(<[FetchRoute; 3]>::from(&first));
        routes.extend([
            FetchRoute::failing("PUT", "/events/", 412),
            FetchRoute::ok("GET", "/events/", str::from_utf8(&fixture.event.bytes)?),
        ]);
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(fixture.publish().await.is_err());
        fixture
            .publish()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let calls = stub.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("PUT ") && call.contains("/manifests/"))
                .count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.contains("/events/"))
                .count(),
            3
        );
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
    async fn a_conditional_conflict_rebases_the_batch_on_the_winning_verified_tip()
    -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let mut rival = EventFixture::new()?;
        // The first attempted actor sequence must differ from the winner.
        if fixture.event.event_id > rival.event_id {
            mem::swap(&mut fixture.event, &mut rival);
        }
        let store = S3EventStore::from(&fixture);
        let first = Published::new(
            &store,
            &Published::marker(&store, EMPTY)?.first(&rival.event_id)?,
        )?;
        let marker = Published::marker(&store, &first.page)?;
        let tip = marker.decode(Published::response(&first.pointer))?;
        let rebased = Published::new(&store, &marker.append(&tip, &fixture.event.event_id)?)?;
        let mut routes = vec![
            FetchRoute::ok("PUT", "/placements/", ""),
            FetchRoute::ok("GET", LIST, EMPTY),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::ok("PUT", "/segments/", ""),
            FetchRoute::ok("PUT", "/segments/", ""),
            FetchRoute::failing("PUT", "/manifests/", 412),
            FetchRoute::failing("GET", "/placements/", 404),
            fixture.placement()?,
        ];
        routes.extend(<[FetchRoute; 3]>::from(&first));
        routes.extend([
            FetchRoute::failing("PUT", &rebased.path, 412),
            FetchRoute::ok("GET", &rebased.path, &rebased.segment),
            FetchRoute::ok("PUT", "/manifests/", ""),
            FetchRoute::ok("GET", LIST, &rebased.page),
            FetchRoute::ok("GET", &rebased.marker_path, &rebased.pointer),
        ]);
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let location = fixture.vault.location();
        let mut discovery = S3Discovery::default();
        store
            .publish_events(S3Publication {
                publisher: &AppId::parse(DEVICE)?,
                events: &[fixture.event.checked(location)?, rival.checked(location)?],
                approved: &BTreeSet::new(),
                discovery: &mut discovery,
            })
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let ids = store
            .discover_event_ids(&mut discovery)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(
            ids,
            BTreeSet::from([fixture.event.event_id.clone(), rival.event_id])
        );
        let calls = stub.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("PUT ") && call.contains("/manifests/"))
                .count(),
            2
        );
        assert!(
            calls
                .iter()
                .any(|call| call.starts_with("GET ") && call.contains(&rebased.path))
        );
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
    async fn a_competing_unknown_event_requires_manager_readmission_before_retry()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = S3EventStore::from(&fixture);
        let other = EventFixture::new()?;
        let first = Published::new(
            &store,
            &Published::marker(&store, EMPTY)?.first(&other.event_id)?,
        )?;
        let mut routes = vec![
            FetchRoute::ok("PUT", "/placements/", ""),
            FetchRoute::ok("GET", LIST, EMPTY),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::ok("PUT", "/segments/", ""),
            FetchRoute::failing("PUT", "/manifests/", 412),
            FetchRoute::failing("GET", "/placements/", 404),
            fixture.placement()?,
        ];
        routes.extend(<[FetchRoute; 3]>::from(&first));
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(matches!(
            fixture.publish().await,
            Err(NookError::S3Request {
                failure: S3RequestFailure::ManifestConflict,
                ..
            })
        ));
        assert_eq!(stub.calls().len(), 10);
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
    async fn write_denials_and_divergent_content_are_never_acknowledged() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let stub = FetchStub::install(vec![
            FetchRoute::failing("PUT", "/placements/", 403),
            FetchRoute::ok("PUT", "/placements/", ""),
            FetchRoute::ok("GET", LIST, EMPTY),
            FetchRoute::failing("PUT", "/events/", 412),
            FetchRoute::ok("GET", "/events/", "different content"),
            FetchRoute::failing("GET", "/events/", 404),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(matches!(
            fixture.publish().await,
            Err(NookError::S3Request { request: S3Request::PlacementWrite, failure: S3RequestFailure::Answered(answer) }) if answer.status() == reqwest::StatusCode::FORBIDDEN
        ));
        assert!(matches!(
            fixture.publish().await,
            Err(NookError::S3Request {
                request: S3Request::ObjectWrite,
                failure: S3RequestFailure::EventContentDiverged { .. }
            })
        ));
        let store = S3EventStore::from(&fixture);
        assert!(store.read(&fixture.event.event_id).await.is_err());
        assert_eq!(stub.calls().len(), 8);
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
    async fn admin_removal_checks_current_placement_before_any_deletion() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = S3EventStore::from(&fixture);
        let nook_core::S3Placement::Vault(claim) =
            nook_core::S3Placement::from(S3HeadNamespace::from(&store))
        else {
            anyhow::bail!("expected vault")
        };
        let key = S3ListObjects::from(&claim).prefix;
        let listing = format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>{key}</Key><ETag>&quot;owner&quot;</ETag></Contents></ListBucketResult>"
        );
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", "events%2F", EMPTY),
            FetchRoute::ok("GET", "placements%2F", &listing),
            FetchRoute::failing("GET", "/placements/", 412),
            FetchRoute::ok("GET", "events%2F", EMPTY),
            FetchRoute::ok("GET", "placements%2F", EMPTY),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(store.delete_events().await.is_err());
        assert!(matches!(
            store.delete_events().await,
            Err(NookError::S3Request {
                failure: S3RequestFailure::ManifestRollback,
                ..
            })
        ));
        let calls = stub.calls();
        assert_eq!(calls.len(), 5);
        assert!(calls.iter().all(|call| call.starts_with("GET ")));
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
    async fn a_mismatching_immutable_segment_cannot_advance_a_pointer() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let stub = FetchStub::install(vec![
            FetchRoute::ok("PUT", "/placements/", ""),
            FetchRoute::ok("GET", LIST, EMPTY),
            FetchRoute::failing("PUT", "/events/", 409),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::failing("PUT", "/segments/", 412),
            FetchRoute::ok("GET", "/segments/", "different content"),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(fixture.publish().await.is_err());
        let calls = stub.calls();
        assert_eq!(calls.len(), 7);
        assert!(!calls.iter().any(|call| call.contains("/manifests/")));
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
    async fn admitted_placement_and_listing_are_reused_once_even_when_the_upload_fails()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = S3EventStore::from(&fixture);
        let first = fixture.published()?;
        let mut routes = vec![fixture.placement()?];
        routes.extend(<[FetchRoute; 3]>::from(&first));
        routes.extend([
            FetchRoute::failing("PUT", "/events/", 403),
            FetchRoute::failing("GET", "/placements/", 403),
        ]);
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut discovery = S3Discovery::default();
        let id = StoreId::parse("store_testtoken11")?;
        S3Discovery::vault_placement(&mut discovery, &store.storage, &id)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let approved = store
            .discover_event_ids(&mut discovery)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        discovery
            .admit(&store)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let next = EventFixture::new()?;
        for expected in [S3Request::ObjectWrite, S3Request::PlacementRead] {
            assert!(matches!(
                store
                    .publish_events(S3Publication {
                        publisher: &AppId::parse(DEVICE)?,
                        events: &[next.checked(fixture.vault.location())?],
                        discovery: &mut discovery,
                        approved: &approved
                    })
                    .await,
                Err(NookError::S3Request { request, failure: S3RequestFailure::Answered(answer) }) if request == expected && answer.status() == reqwest::StatusCode::FORBIDDEN
            ));
        }
        let calls = stub.calls();
        assert_eq!(calls.len(), 6);
        assert!(calls[4].starts_with("PUT ") && calls[4].contains("/events/"));
        assert!(calls[5].starts_with("GET ") && calls[5].contains("/placements/"));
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
    async fn automerge_replays_only_new_suffixes_and_merges_overlapping_publishers()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = S3EventStore::from(&fixture);
        let a = fixture.published()?;
        let next = EventFixture::new()?;
        let peer = EventFixture::new()?;
        let marker = Published::marker(&store, &a.page)?;
        let tip = marker.decode(Published::response(&a.pointer))?;
        let a2 = Published::new(&store, &marker.append(&tip, &next.event_id)?)?;
        // Both devices published the same first event. The second device's
        // own dependency must be replayed despite the existing event ID.
        let other = Published::publisher(&store, EMPTY, "fedcba9876543210")?;
        let base = other.first(&fixture.event.event_id)?;
        let b = Published::new(&store, &base)?;
        let b2 = Published::new(&store, &other.append(base.segment(), &peer.event_id)?)?;
        let merged = a2.page.replace("quot;v1", "quot;v2").replace(
            "</ListBucketResult>",
            &b2.page
                .replace("<ListBucketResult><IsTruncated>false</IsTruncated>", ""),
        );
        let mut routes = Vec::from(<[FetchRoute; 3]>::from(&a));
        routes.extend([
            FetchRoute::ok("GET", LIST, &merged),
            FetchRoute::ok("GET", &a2.marker_path, &a2.pointer),
            FetchRoute::ok("GET", &a2.path, &a2.segment),
            FetchRoute::ok("GET", &b2.marker_path, &b2.pointer),
            FetchRoute::ok("GET", &b2.path, &b2.segment),
            FetchRoute::ok("GET", &b.path, &b.segment),
            FetchRoute::ok("GET", LIST, &merged),
            FetchRoute::ok("GET", LIST, &merged),
            FetchRoute::ok("GET", &b2.marker_path, &b2.pointer),
            FetchRoute::ok("GET", &a2.marker_path, &a2.pointer),
        ]);
        let stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut discovery = S3Discovery::default();
        let initial = store
            .discover_event_ids(&mut discovery)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(initial.len(), 1);
        let expected =
            BTreeSet::from([fixture.event.event_id.clone(), next.event_id, peer.event_id]);
        for count in [9, 10] {
            let ids = store
                .discover_event_ids(&mut discovery)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            assert_eq!(ids, expected);
            assert_eq!(stub.calls().len(), count);
        }
        discovery
            .admit(&store)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(
            store
                .event_ids()
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?,
            expected
        );
        assert_eq!(stub.calls().len(), 13);
        Ok(())
    }
}
