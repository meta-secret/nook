#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! An S3 location as the provider vault listing reads it: the setup and
//! recovery listings, Check access, and identity joins read it the way they
//! read a Google Drive account or a local folder.
//!
//! S3 reports how many event objects a namespace holds, not when they were
//! made, so each vault is observed by its event count. S3 has no folders of
//! its own: an identity's log is at the location only while it holds an
//! event. Nothing is decrypted.

use nook_core::{
    EventId, EventLogLocation, EventLogNamespaceKind, IdentityId, LocalEventWrite, PlacedNamespace,
    ProviderVaultObservation, S3Request, S3RequestFailure, StoreId, VaultPlacement,
};

use super::{S3Discovery, S3EventStore, S3Publication, S3Storage};
use crate::NookError;
use crate::storage::event_store::EventStore;
use crate::storage::provider_vault_listing::{
    CountedVaultNamespace, DirectLog, ListedVault, NamespaceWrite, ProviderLocation,
};
use crate::storage::remote_event::RemoteEventRead;
use futures_util::{StreamExt, TryStreamExt, stream};
use std::{collections::BTreeSet, future, slice};

#[derive(Clone, Copy)]
pub(crate) struct S3VaultListing<'a> {
    pub(crate) storage: S3Storage<'a>,
}

pub(crate) struct S3Namespace {
    placed: PlacedNamespace,
    inventory: Option<Inventory>,
}

struct Inventory {
    ids: BTreeSet<EventId>,
    discovery: S3Discovery,
}

impl S3EventStore<'_> {
    async fn inventory(&self) -> Result<Inventory, NookError> {
        let mut discovery = S3Discovery::default();
        let ids = self.discover_event_ids(&mut discovery).await?;
        Ok(Inventory { ids, discovery })
    }

    async fn verified_events(
        &self,
        inventory: &Inventory,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        if inventory.ids.is_empty()
            && self.placed.location().kind() == EventLogNamespaceKind::Identity
        {
            return Ok(Vec::new());
        }
        let events: Vec<_> = stream::iter(inventory.ids.iter())
            .map(|event_id| async move {
                let RemoteEventRead::Retrieved(bytes) = self.read(event_id).await? else {
                    return Err(NookError::S3Request {
                        request: S3Request::ObjectRead,
                        failure: S3RequestFailure::MalformedResponse,
                    });
                };
                Ok(LocalEventWrite {
                    event_id: event_id.clone(),
                    bytes,
                })
            })
            .buffered(Self::READ_CONCURRENCY)
            .try_collect()
            .await?;
        DirectLog {
            placed: self.placed,
            events: &events,
        }
        .validate()?;
        inventory.discovery.admit(self).await?;
        Ok(events)
    }
}

impl ProviderLocation for S3VaultListing<'_> {
    type Namespace = S3Namespace;
    const PROVIDER: &'static str = "S3";

    async fn namespaces(&self, kind: EventLogNamespaceKind) -> Result<Vec<S3Namespace>, NookError> {
        let mut visible = Vec::new();
        for placed in self.storage.namespaces(kind).await? {
            let store = S3EventStore {
                storage: self.storage,
                placed: &placed,
            };
            let inventory = store.inventory().await?;
            if inventory.ids.is_empty() {
                continue;
            }
            if let EventLogLocation::Vault(id) = placed.location()
                && self.storage.vault_placement(id).await? != VaultPlacement::Filed(placed.clone())
            {
                return Err(NookError::S3Request {
                    request: S3Request::PlacementRead,
                    failure: S3RequestFailure::ManifestRollback,
                });
            }
            visible.push(S3Namespace {
                placed,
                inventory: Some(inventory),
            });
        }
        Ok(visible)
    }

    fn placed(namespace: &S3Namespace) -> &PlacedNamespace {
        &namespace.placed
    }

    fn observation(
        &self,
        vault: ListedVault<S3Namespace>,
    ) -> impl Future<Output = Result<ProviderVaultObservation, NookError>> {
        future::ready(
            vault
                .namespace
                .inventory
                .ok_or_else(|| NookError::S3Request {
                    request: S3Request::HeadRead,
                    failure: S3RequestFailure::MalformedResponse,
                })
                .map(|inventory| {
                    CountedVaultNamespace {
                        identity: vault.namespace.placed.identity().clone(),
                        store_id: vault.store_id,
                        event_count: inventory.ids.len(),
                    }
                    .observation()
                }),
        )
    }

    async fn events(&self, namespace: &S3Namespace) -> Result<Vec<LocalEventWrite>, NookError> {
        let store = S3EventStore {
            storage: self.storage,
            placed: &namespace.placed,
        };
        match &namespace.inventory {
            Some(inventory) => store.verified_events(inventory).await,
            None => store.verified_events(&store.inventory().await?).await,
        }
    }

    async fn listed_vault_events(&self, id: &StoreId) -> Result<Vec<LocalEventWrite>, NookError> {
        let VaultPlacement::Filed(placed) = self.storage.vault_placement(id).await? else {
            return Err(NookError::S3Request {
                request: S3Request::PlacementRead,
                failure: S3RequestFailure::ManifestRollback,
            });
        };
        self.events(&S3Namespace {
            placed,
            inventory: None,
        })
        .await
    }

    fn identity_log(
        &self,
        identity_id: &IdentityId,
    ) -> impl Future<Output = Result<S3Namespace, NookError>> {
        future::ready(Ok(S3Namespace {
            placed: PlacedNamespace::identity_log(identity_id.clone()),
            inventory: None,
        }))
    }

    async fn put_event(&self, write: NamespaceWrite<'_, S3Namespace>) -> Result<(), NookError> {
        S3EventStore {
            storage: self.storage,
            placed: &write.namespace.placed,
        }
        .publish_events(S3Publication {
            publisher: write.publisher,
            approved: write.approved,
            events: slice::from_ref(&write.event),
            discovery: &mut S3Discovery::default(),
        })
        .await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::super::browser_tests::Published;
    use super::S3EventStore;
    use std::{collections::BTreeSet, slice, str};

    use super::{ProviderLocation, S3VaultListing};
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::storage::provider_vault_listing::IdentityEventPut;
    use crate::storage::s3::S3Storage;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, DeviceId, EventId, EventStorageBytes, IdentityEvent, IdentityEventSigning,
        IdentityGenesisRequest, IdentityId, IdentityMemberKeys, IsoTimestamp, MemberLabel,
        PlacedNamespace, S3Connection, S3Placement, SigningIdentity, StoreId,
    };
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    const DIGEST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
    const ROOT: &str = "e2e/meta-secret-nook";
    /// The query value of a listing prefix below the root.
    const ROOT_QUERY: &str = "prefix=e2e%2Fmeta-secret-nook%2F";

    /// A listing page with these keys and folders.
    fn page(keys: &[String], folders: &[String]) -> String {
        let keys = keys.iter().fold(String::new(), |page, key| {
            page + "<Contents><Key>" + key + "</Key></Contents>"
        });
        let folders = folders.iter().fold(String::new(), |page, folder| {
            page + "<CommonPrefixes><Prefix>" + folder + "</Prefix></CommonPrefixes>"
        });
        format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>{keys}{folders}</ListBucketResult>"
        )
    }

    fn listed(url_contains: &str, body: String) -> FetchRoute {
        FetchRoute {
            method: "GET",
            url_contains: url_contains.to_owned(),
            status: 200,
            body,
        }
    }

    /// A listing that lists the given identities' folders.
    fn identity_folders(identities: &[&str]) -> FetchRoute {
        let folders = identities
            .iter()
            .map(|identity| format!("{ROOT}/{identity}/"))
            .collect::<Vec<_>>();
        // Every later listing URL contains this prefix too; routes are taken
        // in order, so this one answers the first request, the root listing.
        listed(ROOT_QUERY, page(&[], &folders))
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn an_identity_log_is_listed_once_per_read_and_an_absent_one_is_empty()
    -> anyhow::Result<()> {
        let connection = WasmFixture::s3_connection()?;
        let location = S3VaultListing {
            storage: S3Storage {
                connection: &connection,
            },
        };
        let stub = FetchStub::install(vec![listed(
            "idn_strangerabc%2Flog%2Fmanifests%2F",
            page(&[], &[]),
        )])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        let stranger = IdentityId::parse("idn_strangerabc")?;
        // A log the location does not hold reads as empty; core refuses an
        // empty log before any flow writes into it.
        assert!(
            location
                .identity_events(&stranger)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?
                .is_empty()
        );
        let event_id = EventId::parse(&format!("sha256u:{DIGEST}"))?;
        // A malformed event is refused before any request.
        assert!(
            location
                .put_identity_event(IdentityEventPut {
                    identity_id: &stranger,
                    approved: &BTreeSet::new(),
                    publisher: &DeviceId::parse("0123456789abcdef")?,
                    event_id: &event_id,
                    bytes: &EventStorageBytes::from(b"kind: join\n".to_vec()),
                })
                .await
                .is_err()
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(
            calls.iter().all(|call| !call.starts_with("PUT ")),
            "{calls:?}"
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
    async fn each_vault_is_observed_by_its_event_count() -> anyhow::Result<()> {
        let connection = WasmFixture::s3_connection()?;
        let store_id = StoreId::parse("store_abcdefghijk")?;
        let vault = format!("{ROOT}/idn_abcdefghijk/store_abcdefghijk/");
        let placed =
            PlacedNamespace::vault(IdentityId::parse("idn_abcdefghijk")?, store_id.clone());
        let store = S3EventStore {
            storage: S3Storage {
                connection: &connection,
            },
            placed: &placed,
        };
        let marker = Published::marker(&store, &page(&[], &[]))?;
        let first = marker.first(&EventId::parse(&format!("sha256u:{DIGEST}"))?)?;
        let published = Published::new(&store, &first)?;
        let S3Placement::Vault(claim) = store.head_namespace().placement() else {
            anyhow::bail!("missing vault claim")
        };
        let body = claim.create(store.storage.signer())?;
        let mut routes = vec![
            identity_folders(&["idn_abcdefghijk"]),
            listed("idn_abcdefghijk%2F", page(&[], slice::from_ref(&vault))),
            FetchRoute::ok("GET", "/placements/", str::from_utf8(body.body())?),
        ];
        routes.extend(published.routes());
        let _stub = FetchStub::install(routes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let observations = S3VaultListing {
            storage: S3Storage {
                connection: &connection,
            },
        }
        .observations()
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        let [observation] = observations.as_slice() else {
            anyhow::bail!("one vault is listed: {observations:?}");
        };
        assert_eq!(observation.store_id, store_id);
        assert_eq!(observation.identity, IdentityId::parse("idn_abcdefghijk")?);
        assert_eq!(observation.events.len(), 1);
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
    async fn empty_orphan_folders_do_not_advertise_a_vault() -> anyhow::Result<()> {
        let connection = WasmFixture::s3_connection()?;
        let _stub = FetchStub::install(vec![
            identity_folders(&["idn_abcdefghijk", "idn_strangerabc"]),
            listed(
                "idn_abcdefghijk%2F",
                page(&[], &[format!("{ROOT}/idn_abcdefghijk/store_abcdefghijk/")]),
            ),
            listed(
                "idn_strangerabc%2F",
                page(&[], &[format!("{ROOT}/idn_strangerabc/store_abcdefghijk/")]),
            ),
            listed("manifests%2F", page(&[], &[])),
            listed("manifests%2F", page(&[], &[])),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        let observed = S3VaultListing {
            storage: S3Storage {
                connection: &connection,
            },
        }
        .observations()
        .await;
        assert!(
            observed
                .map_err(|error| anyhow::anyhow!("{error}"))?
                .is_empty()
        );
        Ok(())
    }
    impl WasmFixture {
        fn s3_identity_genesis(
            identity_id: &IdentityId,
            founder: &AppKey,
        ) -> anyhow::Result<IdentityEvent> {
            let (signer, _) = SigningIdentity::generate()?;
            let event = IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id,
                founder: IdentityMemberKeys {
                    app_id: founder.app_id().clone(),
                    encryption_public_key: founder.public_key(),
                    signing_public_key: signer.public_key(),
                    label: MemberLabel::from_trusted("Founder".to_owned()),
                },
                signing: IdentityEventSigning {
                    signing_key: signer.signing_key(),
                    created_at: &IsoTimestamp::from_trusted("2026-10-12T00:00:00Z".to_owned()),
                },
            })?;
            Ok(event)
        }

        pub(crate) fn s3_identity_routes(
            connection: &S3Connection,
            identity_id: &IdentityId,
        ) -> anyhow::Result<Vec<FetchRoute>> {
            let founder = AppKey::generate()?;
            let event = Self::s3_identity_genesis(identity_id, &founder)?;
            let placed = PlacedNamespace::identity_log(identity_id.clone());
            let store = S3EventStore {
                storage: S3Storage { connection },
                placed: &placed,
            };
            let marker =
                Published::publisher(&store, &page(&[], &[]), founder.device_id().as_str())?;
            let committed = Published::new(&store, &marker.first(&event.id()?)?)?;
            let mut routes = Vec::from(committed.routes());
            routes.push(FetchRoute::ok(
                "GET",
                "/events/",
                str::from_utf8(event.serialize_storage_yaml()?.as_ref())?,
            ));
            Ok(routes)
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
    async fn identity_publication_requires_the_pointer_even_on_an_exact_event_retry()
    -> anyhow::Result<()> {
        let identity_id = IdentityId::generate()?;
        let founder = AppKey::generate()?;
        let event = WasmFixture::s3_identity_genesis(&identity_id, &founder)?;
        let bytes = event.serialize_storage_yaml()?;
        let put = IdentityEventPut {
            identity_id: &identity_id,
            publisher: founder.device_id(),
            approved: &BTreeSet::new(),
            event_id: &event.id()?,
            bytes: &bytes,
        };
        let connection = WasmFixture::s3_connection()?;
        let location = S3VaultListing {
            storage: S3Storage {
                connection: &connection,
            },
        };
        let stub = FetchStub::install(vec![
            listed("manifests%2F", page(&[], &[])),
            FetchRoute::ok("PUT", "/events/", ""),
            FetchRoute::ok("PUT", "/segments/", ""),
            FetchRoute::failing("PUT", "/manifests/", 403),
            listed("manifests%2F", page(&[], &[])),
            FetchRoute::failing("PUT", "/events/", 412),
            FetchRoute::ok("GET", "/events/", str::from_utf8(bytes.as_ref())?),
            FetchRoute::ok("PUT", "/segments/", ""),
            FetchRoute::ok("PUT", "/manifests/", ""),
        ])
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert!(location.put_identity_event(put).await.is_err());
        location
            .put_identity_event(put)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        assert_eq!(stub.calls().len(), 9);
        Ok(())
    }
}
