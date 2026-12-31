//! A manager-local Drive file index. A cursor covers the account's change log,
//! but the index keeps only admitted files of the resolved namespace. Capture
//! the cursor before listing, then drain through the final newStartPageToken.
//! Neither failed reads nor cancelled futures can publish a partial index.

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::DriveRequest;
use std::collections::{BTreeMap, BTreeSet};
use std::mem;
mod checkpoint;
pub(crate) use checkpoint::DriveCheckpoint;
mod feed;
mod reconcile;
mod verification;
use feed::{ChangeToken, FeedResult};
pub(crate) use reconcile::DriveProbe;

use nook_core::{DriveEventParent, EventId, EventLogLocation};
use reqwest::Client;

use super::{DriveChecksum, DriveEventStore, DriveFileId};
use crate::NookError;

/// The manager scopes this to the exact prepared connection, including its
/// authorization. A newly resolved namespace must also match before reuse.
#[derive(Default)]
pub(crate) struct DriveDiscovery(DiscoveryState);

#[derive(Default)]
enum DiscoveryState {
    #[default]
    Cold,
    Restored(DriveIndex),
    Current(DriveIndex),
}

struct DriveIndex {
    parent: DriveEventParent,
    location: EventLogLocation,
    cursor: ChangeToken,
    // Drive names are not unique. Removing one copy must leave its siblings.
    files: BTreeMap<DriveFileId, IndexedEvent>,
    verified: BTreeMap<EventId, nook_core::Sha256Hex>,
}

#[derive(Clone)]
struct IndexedEvent {
    id: EventId,
    checksum: DriveChecksum,
}

impl DriveDiscovery {
    pub(super) fn confirms(&self, id: &EventId, digest: &nook_core::Sha256Hex) -> bool {
        matches!(&self.0, DiscoveryState::Current(index) if index.verified.get(id) == Some(digest))
    }
}

impl DriveEventStore<'_> {
    /// The same scoped discovery guards both pulls and checked publication.
    pub(crate) async fn discover_event_ids(
        &self,
        discovery: &mut DriveDiscovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        self.discover_with_probe(discovery, DriveProbe::Publication)
            .await
    }

    pub(crate) async fn discover_with_probe(
        &self,
        discovery: &mut DriveDiscovery,
        probe: DriveProbe<'_>,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let client = Client::new();
        let mut dirty = BTreeSet::new();
        let result = match mem::take(&mut discovery.0) {
            DiscoveryState::Restored(index) | DiscoveryState::Current(index)
                if index.parent == self.parent && index.location == *self.location =>
            {
                match self.drain_changes(&client, index, &mut dirty).await? {
                    // A refused cursor is no longer evidence. Discard partial pages
                    // but keep the prior immutable digests through one fresh listing.
                    FeedResult::Expired(index) => {
                        dirty.clear();
                        self.bootstrap(
                            &client,
                            &mut dirty,
                            index.verified,
                            self.drive_start(&client).await?,
                        )
                        .await?
                    }
                    FeedResult::InspectFolder(index) => {
                        dirty.clear();
                        self.reconcile_folder(&client, &mut dirty, index, probe)
                            .await?
                    }
                    result @ FeedResult::Current(_) => result,
                }
            }
            DiscoveryState::Current(_) | DiscoveryState::Restored(_) | DiscoveryState::Cold => {
                self.bootstrap(
                    &client,
                    &mut dirty,
                    BTreeMap::new(),
                    self.drive_start(&client).await?,
                )
                .await?
            }
        };
        match result {
            FeedResult::Expired(_) => {
                Err(DriveRequest::ChangesList.answered(reqwest::StatusCode::GONE))
            }
            // A parent or visibility change requires a new authenticated
            // resolution, never another read through the old folder ID.
            FeedResult::InspectFolder(_) => Err(NookError::CloudInventoryConflict),
            FeedResult::Current(index) => {
                let index = index.verified_changes(self, &dirty).await?;
                let ids = index.verified.keys().cloned().collect();
                discovery.0 = DiscoveryState::Current(index);
                Ok(ids)
            }
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    mod publication {
        use super::{
            Continuation, Delta, DriveDiscovery, FIRST, FetchRoute, FetchStub, File, Fixture,
            InventoryEnd, SECOND,
        };
        use crate::NookError;
        use crate::storage::checked_event_write::tests::EventFixture;
        use crate::storage::drive_events::DrivePublication;
        use nook_core::Sha256Hex;
        use std::{collections::BTreeSet, str};
        use wasm_bindgen_test::wasm_bindgen_test;

        const UPLOAD: &str = "upload/drive/v3/files?uploadType=multipart";
        const MEDIA: &str = "files/created?alt=media";

        impl Fixture {
            pub(in crate::storage::drive_events::changes) fn created_event(
                event: &EventFixture,
            ) -> anyhow::Result<FetchRoute> {
                let file = File::signed("created", event);
                let body = serde_json::to_string(&file)?;
                Ok(FetchRoute::ok("POST", UPLOAD, &body))
            }
        }

        impl File {
            fn signed(id: &'static str, event: &EventFixture) -> Self {
                Self {
                    sha256_checksum: Sha256Hex::from_bytes(&event.bytes).into_inner(),
                    ..Self::event(id, event.event_id.encoded_digest())
                }
            }
        }

        #[wasm_bindgen_test]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                unowned_function,
                reason = "framework boundary: wasm-bindgen-test callback"
            )
        )]
        async fn publication_accepts_verified_upload_before_its_change_feed_entry()
        -> anyhow::Result<()> {
            let fixture = Fixture::new()?;
            let store = fixture.store("vault");
            let event = EventFixture::new()?;
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::list()?,
                Fixture::idle("initial")?,
                Fixture::idle("warm")?,
                Fixture::empty()?,
                Fixture::created_event(&event)?,
                FetchRoute::ok("GET", MEDIA, str::from_utf8(&event.bytes)?),
                Fixture::idle("warm")?,
                Fixture::page(
                    "warm",
                    vec![File::signed("created", &event).change()],
                    Continuation::NewStartPageToken("saved"),
                )?,
            ])?;
            let approved = store.discover_event_ids(&mut discovery).await?;
            store
                .publish_events(DrivePublication {
                    root: &fixture.root,
                    placed: &fixture.placed,
                    approved: &approved,
                    discovery: &mut discovery,
                    events: &[event.checked(fixture.placed.location())?],
                })
                .await?;
            let mut expected = approved;
            expected.insert(event.event_id);
            assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
            let calls = stub.calls();
            let [_, _, _, pre, lookup, create, read, post, next] = calls.as_slice() else {
                anyhow::bail!("unexpected Drive traffic")
            };
            assert!(pre.contains("pageToken=warm"));
            assert!(urlencoding::decode(lookup)?.contains("?q=name = '"));
            assert!(create.contains(UPLOAD) && read.contains(MEDIA));
            assert!(post.contains("pageToken=warm") && next.contains("pageToken=warm"));
            Ok(())
        }

        #[wasm_bindgen_test]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                unowned_function,
                reason = "framework boundary: wasm-bindgen-test callback"
            )
        )]
        async fn new_unapproved_event_and_failed_readback_never_acknowledge_an_upload()
        -> anyhow::Result<()> {
            let fixture = Fixture::new()?;
            let store = fixture.store("vault");
            let event = EventFixture::new()?;
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::empty()?,
                Fixture::idle("initial")?,
                Fixture::page(
                    "warm",
                    vec![File::event("b", SECOND).change()],
                    Continuation::NewStartPageToken("peer"),
                )?,
                Fixture::idle("peer")?,
                Fixture::empty()?,
                Fixture::created_event(&event)?,
                FetchRoute::ok("GET", MEDIA, "corrupt"),
            ])?;
            let approved = store.discover_event_ids(&mut discovery).await?;
            let checked = [event.checked(fixture.placed.location())?];
            assert!(matches!(
                store
                    .publish_events(DrivePublication {
                        root: &fixture.root,
                        placed: &fixture.placed,
                        approved: &approved,
                        discovery: &mut discovery,
                        events: &checked
                    })
                    .await,
                Err(NookError::CloudInventoryConflict)
            ));
            assert!(stub.calls().iter().all(|call| call.starts_with("GET")));
            assert!(matches!(
                store
                    .publish_events(DrivePublication {
                        root: &fixture.root,
                        placed: &fixture.placed,
                        approved: &Fixture::ids(&[SECOND])?,
                        discovery: &mut discovery,
                        events: &checked
                    })
                    .await,
                Err(NookError::Provider(_))
            ));
            assert!(stub.calls().last().is_some_and(|call| call.contains(MEDIA)));
            Ok(())
        }

        #[wasm_bindgen_test]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                unowned_function,
                reason = "framework boundary: wasm-bindgen-test callback"
            )
        )]
        async fn paginated_duplicates_check_every_copy_before_accepting_a_retry()
        -> anyhow::Result<()> {
            let fixture = Fixture::new()?;
            let store = fixture.store("vault");
            let event = EventFixture::new()?;
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::empty()?,
                Fixture::idle("initial")?,
                Fixture::inventory(
                    vec![File::signed("a", &event)],
                    InventoryEnd::Next {
                        next_page_token: "second",
                    },
                )?,
                Fixture::inventory(vec![File::signed("b", &event)], InventoryEnd::Complete {})?,
                FetchRoute::ok("GET", "files/a?alt=media", "junk"),
                FetchRoute::ok("GET", "files/b?alt=media", str::from_utf8(&event.bytes)?),
                Fixture::idle("warm")?,
            ])?;
            store
                .publish_events(DrivePublication {
                    root: &fixture.root,
                    placed: &fixture.placed,
                    events: &[event.checked(fixture.placed.location())?],
                    discovery: &mut DriveDiscovery::default(),
                    approved: &BTreeSet::new(),
                })
                .await?;
            let calls = stub.calls();
            assert_eq!(calls.len(), 8);
            assert!(
                calls
                    .get(4)
                    .is_some_and(|call| call.contains("pageToken=second"))
            );
            assert!(calls.iter().all(|call| call.starts_with("GET")));
            Ok(())
        }

        #[wasm_bindgen_test]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                unowned_function,
                reason = "framework boundary: wasm-bindgen-test callback"
            )
        )]
        async fn a_new_junk_duplicate_cannot_replace_a_valid_copy_in_a_later_page()
        -> anyhow::Result<()> {
            let fixture = Fixture::new()?;
            let store = fixture.store("vault");
            let event = EventFixture::new()?;
            let mut discovery = DriveDiscovery::default();
            let junk = File {
                sha256_checksum: Sha256Hex::from_bytes(b"junk").into_inner(),
                ..File::signed("b", &event)
            };
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::inventory(vec![File::signed("a", &event)], InventoryEnd::Complete {})?,
                Fixture::idle("initial")?,
                Fixture::page(
                    "warm",
                    vec![junk.change()],
                    Continuation::NewStartPageToken("copied"),
                )?,
                FetchRoute::ok("GET", "files/a?alt=media", str::from_utf8(&event.bytes)?),
                FetchRoute::ok("GET", "files/b?alt=media", "junk"),
                Fixture::page(
                    "copied",
                    vec![Delta::remove("a")],
                    Continuation::NewStartPageToken("removed"),
                )?,
            ])?;
            for _ in 0..2 {
                assert_eq!(
                    store.discover_event_ids(&mut discovery).await?,
                    BTreeSet::from([event.event_id.clone()])
                );
            }
            assert!(matches!(
                store.discover_event_ids(&mut discovery).await,
                Err(NookError::Provider(_))
            ));
            assert_eq!(stub.calls().len(), 7);
            Ok(())
        }

        #[wasm_bindgen_test]
        #[cfg_attr(
            dylint_lib = "nook_domain_api",
            expect(
                unowned_function,
                reason = "framework boundary: wasm-bindgen-test callback"
            )
        )]
        async fn a_changed_checksum_is_not_a_new_admission_for_the_same_event() -> anyhow::Result<()>
        {
            let fixture = Fixture::new()?;
            let mut discovery = DriveDiscovery::default();
            let store = fixture.store("vault");
            let edited = File {
                sha256_checksum: Sha256Hex::from_bytes(b"tampered").into_inner(),
                ..File::event("a", FIRST)
            };
            let _stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::list()?,
                Fixture::idle("initial")?,
                Fixture::page(
                    "warm",
                    vec![edited.change()],
                    Continuation::NewStartPageToken("edited"),
                )?,
            ])?;
            assert_eq!(
                store.discover_event_ids(&mut discovery).await?,
                Fixture::ids(&[FIRST])?
            );
            assert!(matches!(
                store.discover_event_ids(&mut discovery).await,
                Err(NookError::Provider(_))
            ));
            Ok(())
        }
    }

    use super::{DiscoveryState, DriveEventStore};
    use crate::storage::drive_events::DriveDiscovery;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        DriveEventParent, EventId, KeyringId, PlacedNamespace, ProviderSecretText, StoreId,
    };
    use serde::Serialize;
    use std::collections::BTreeSet;
    use wasm_bindgen_test::wasm_bindgen_test;

    const START: &str = "drive/v3/changes/startPageToken";
    const FILES: &str = "drive/v3/files?";
    pub(super) const FIRST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
    const SECOND: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    #[derive(Serialize)]
    #[serde(untagged)]
    enum Properties {
        Event { event_id: String },
        Other { other: &'static str },
        Empty {},
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct File {
        id: &'static str,
        name: String,
        parents: Vec<&'static str>,
        mime_type: &'static str,
        trashed: bool,
        app_properties: Properties,
        created_time: &'static str,
        sha256_checksum: String,
    }
    impl File {
        fn event(id: &'static str, digest: &str) -> Self {
            Self {
                id,
                name: format!("{digest}.yaml"),
                parents: vec!["vault"],
                mime_type: "application/octet-stream",
                trashed: false,
                app_properties: Properties::Event {
                    event_id: format!("sha256u:{digest}"),
                },
                created_time: "2026-11-01T12:00:00Z",
                sha256_checksum: nook_core::Sha256Hex::from_bytes(digest.as_bytes()).into_inner(),
            }
        }
        fn change(self) -> Delta {
            Delta::Present {
                file_id: self.id,
                removed: false,
                file: self,
            }
        }
    }
    #[derive(Serialize)]
    #[serde(untagged, rename_all_fields = "camelCase")]
    enum Delta {
        Present {
            file_id: &'static str,
            removed: bool,
            file: File,
        },
        Removed {
            file_id: &'static str,
            removed: bool,
        },
    }
    impl Delta {
        fn remove(file_id: &'static str) -> Self {
            Self::Removed {
                file_id,
                removed: true,
            }
        }
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    enum Continuation {
        NextPageToken(&'static str),
        NewStartPageToken(&'static str),
    }
    #[derive(Serialize)]
    struct Feed {
        changes: Vec<Delta>,
        #[serde(flatten)]
        continuation: Continuation,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct StartPage {
        start_page_token: &'static str,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Inventory {
        files: Vec<File>,
        #[serde(flatten)]
        completion: InventoryEnd,
    }
    #[derive(Serialize)]
    #[serde(untagged, rename_all_fields = "camelCase")]
    enum InventoryEnd {
        Complete {},
        Next { next_page_token: &'static str },
        Truncated { incomplete_search: bool },
    }

    pub(super) struct Fixture {
        token: ProviderSecretText,
        pub(super) root: DriveEventParent,
        pub(super) placed: PlacedNamespace,
    }

    impl Fixture {
        pub(super) fn new() -> anyhow::Result<Self> {
            Self::for_store("store_testtoken11")
        }
        fn for_store(id: &str) -> anyhow::Result<Self> {
            Ok(Self {
                token: WasmFixture::secret("drive-test")?,
                root: DriveEventParent::shared_folder_id("root"),
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::parse(id)?,
                ),
            })
        }

        pub(super) fn store(&self, folder: &str) -> DriveEventStore<'_> {
            DriveEventStore {
                token: &self.token,
                parent: DriveEventParent::shared_folder_id(folder),
                location: self.placed.location(),
            }
        }

        pub(super) fn start() -> anyhow::Result<FetchRoute> {
            let response = StartPage {
                start_page_token: "initial",
            };
            let body = serde_json::to_string(&response)?;
            Ok(FetchRoute::ok("GET", START, &body))
        }
        fn inventory(files: Vec<File>, completion: InventoryEnd) -> anyhow::Result<FetchRoute> {
            let response = Inventory { files, completion };
            let body = serde_json::to_string(&response)?;
            Ok(FetchRoute::ok("GET", FILES, &body))
        }
        pub(super) fn list() -> anyhow::Result<FetchRoute> {
            Self::inventory(vec![File::event("a", FIRST)], InventoryEnd::Complete {})
        }
        pub(super) fn empty() -> anyhow::Result<FetchRoute> {
            Self::inventory(vec![], InventoryEnd::Complete {})
        }
        pub(super) fn remove(
            token: &str,
            file: &'static str,
            next: &'static str,
        ) -> anyhow::Result<FetchRoute> {
            Self::page(
                token,
                vec![Delta::remove(file)],
                Continuation::NewStartPageToken(next),
            )
        }
        pub(super) fn sibling(token: &str, name: &str) -> anyhow::Result<FetchRoute> {
            let folder = File {
                name: name.to_owned(),
                parents: vec!["identity-folder"],
                mime_type: "application/vnd.google-apps.folder",
                app_properties: Properties::Empty {},
                ..File::event("sibling", FIRST)
            };
            Self::page(
                token,
                vec![folder.change()],
                Continuation::NewStartPageToken("after"),
            )
        }
        pub(super) fn partial_removal() -> anyhow::Result<FetchRoute> {
            Self::page(
                "warm",
                vec![Delta::remove("a")],
                Continuation::NextPageToken("last"),
            )
        }
        fn page(
            token: &str,
            changes: Vec<Delta>,
            continuation: Continuation,
        ) -> anyhow::Result<FetchRoute> {
            let response = Feed {
                changes,
                continuation,
            };
            let path = format!("changes?pageToken={token}&");
            let body = serde_json::to_string(&response)?;
            Ok(FetchRoute::ok("GET", &path, &body))
        }
        pub(super) fn idle(token: &str) -> anyhow::Result<FetchRoute> {
            Self::page(token, vec![], Continuation::NewStartPageToken("warm"))
        }
        pub(super) fn ids(digests: &[&str]) -> anyhow::Result<BTreeSet<EventId>> {
            digests
                .iter()
                .map(|digest| Ok(EventId::parse(&format!("sha256u:{digest}"))?))
                .collect()
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn captures_before_listing_and_drains_before_publishing_a_warm_baseline()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = DriveDiscovery::default();
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::inventory(
                vec![],
                InventoryEnd::Next {
                    next_page_token: "second",
                },
            )?,
            Fixture::list()?,
            Fixture::page(
                "initial",
                vec![File::event("b", SECOND).change()],
                Continuation::NextPageToken("drain"),
            )?,
            Fixture::page(
                "drain",
                vec![
                    File {
                        parents: vec!["another"],
                        name: "personal.txt".to_owned(),
                        app_properties: Properties::Other { other: "value" },
                        ..File::event("unrelated", FIRST)
                    }
                    .change(),
                ],
                Continuation::NewStartPageToken("warm"),
            )?,
            Fixture::idle("warm")?,
        ])?;
        let both = Fixture::ids(&[FIRST, SECOND])?;
        assert_eq!(store.discover_event_ids(&mut discovery).await?, both);
        assert_eq!(store.discover_event_ids(&mut discovery).await?, both);
        let calls = stub.calls();
        let [start, first, second, initial, drain, warm] = calls.as_slice() else {
            anyhow::bail!("expected two listing pages and three changes pages")
        };
        assert!(start.contains(START));
        for list in [first, second] {
            assert!(list.contains(FILES));
            let decoded = urlencoding::decode(list)?;
            assert!(decoded.contains("?q='vault' in parents and trashed=false&"));
            assert!(!decoded.contains("name contains"));
        }
        assert!(second.contains("pageToken=second"));
        assert!(initial.contains("pageToken=initial"));
        assert!(drain.contains("pageToken=drain"));
        assert!(warm.contains("pageToken=warm"));
        assert!(warm.contains("includeRemoved=true"));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn duplicate_removal_moves_and_trash_follow_file_ids() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = DriveDiscovery::default();
        let trash = File {
            trashed: true,
            ..File::event("new", SECOND)
        };
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::list()?,
            Fixture::idle("initial")?,
            Fixture::page(
                "warm",
                vec![
                    File::event("copy", FIRST).change(),
                    Delta::remove("a"),
                    File::event("new", SECOND).change(),
                ],
                Continuation::NewStartPageToken("move"),
            )?,
            Fixture::page(
                "move",
                vec![
                    File {
                        parents: vec!["other"],
                        ..File::event("copy", FIRST)
                    }
                    .change(),
                    trash.change(),
                ],
                Continuation::NewStartPageToken("trash"),
            )?,
        ])?;
        assert_eq!(
            store.discover_event_ids(&mut discovery).await?,
            Fixture::ids(&[FIRST])?
        );
        assert_eq!(
            store.discover_event_ids(&mut discovery).await?,
            Fixture::ids(&[FIRST, SECOND])?
        );
        assert!(store.discover_event_ids(&mut discovery).await.is_err());
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(stub.calls().len(), 5);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn an_incomplete_or_refused_feed_cannot_publish_partial_results() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        for fault in [
            FetchRoute::failing("GET", "pageToken=last", 403),
            FetchRoute::ok("GET", "pageToken=last", r#"{"changes":[]}"#),
            Fixture::page("last", vec![], Continuation::NextPageToken("warm"))?,
            FetchRoute::ok(
                "GET",
                "pageToken=last",
                r#"{"changes":[],"newStartPageToken":""}"#,
            ),
            FetchRoute::ok(
                "GET",
                "pageToken=last",
                r#"{"changes":[],"newStartPageToken":"next","nextPageToken":"more"}"#,
            ),
            FetchRoute::ok(
                "GET",
                "pageToken=last",
                r#"{"changes":[{"fileId":"b","removed":false}],"newStartPageToken":"next"}"#,
            ),
            Fixture::page(
                "last",
                vec![Delta::Present {
                    file_id: "b",
                    removed: false,
                    file: File::event("c", SECOND),
                }],
                Continuation::NewStartPageToken("next"),
            )?,
        ] {
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::list()?,
                Fixture::idle("initial")?,
                Fixture::page(
                    "warm",
                    vec![Delta::remove("a")],
                    Continuation::NextPageToken("last"),
                )?,
                fault,
                Fixture::start()?,
                Fixture::list()?,
                Fixture::idle("initial")?,
            ])?;
            let expected = Fixture::ids(&[FIRST])?;
            assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
            assert!(store.discover_event_ids(&mut discovery).await.is_err());
            assert!(matches!(discovery.0, DiscoveryState::Cold));
            assert_eq!(stub.calls().len(), 5);
            assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
            assert!(stub.calls().get(5).is_some_and(|call| call.contains(START)));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn folder_and_visibility_changes_require_a_fresh_resolution() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let folder = File {
            mime_type: "application/vnd.google-apps.folder",
            parents: vec!["another"],
            app_properties: Properties::Empty {},
            ..File::event("root", FIRST)
        };
        let invisible = File {
            parents: vec![],
            ..File::event("a", FIRST)
        };
        for change in [
            folder.change(),
            invisible.change(),
            Delta::remove("unidentified"),
        ] {
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start()?,
                Fixture::list()?,
                Fixture::idle("initial")?,
                Fixture::page(
                    "warm",
                    vec![change],
                    Continuation::NewStartPageToken("next"),
                )?,
            ])?;
            assert_eq!(
                store.discover_event_ids(&mut discovery).await?,
                Fixture::ids(&[FIRST])?
            );
            assert!(store.discover_event_ids(&mut discovery).await.is_err());
            assert!(matches!(discovery.0, DiscoveryState::Cold));
            assert_eq!(stub.calls().len(), 4);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn a_different_resolved_folder_or_log_cannot_reuse_the_previous_cursor()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let other = Fixture::for_store("store_testtoken22")?;
        let mut discovery = DriveDiscovery::default();
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::list()?,
            Fixture::idle("initial")?,
            Fixture::start()?,
            Fixture::empty()?,
            Fixture::idle("initial")?,
            Fixture::start()?,
            Fixture::list()?,
            Fixture::idle("initial")?,
        ])?;
        assert_eq!(
            fixture
                .store("vault")
                .discover_event_ids(&mut discovery)
                .await?,
            Fixture::ids(&[FIRST])?
        );
        assert!(
            fixture
                .store("another")
                .discover_event_ids(&mut discovery)
                .await?
                .is_empty()
        );
        assert_eq!(
            other
                .store("another")
                .discover_event_ids(&mut discovery)
                .await?,
            Fixture::ids(&[FIRST])?
        );
        assert_eq!(
            stub.calls()
                .iter()
                .filter(|url| url.contains(START))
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
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn truncated_bootstrap_and_repeated_tokens_never_anchor_a_cursor() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = DriveDiscovery::default();
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            Fixture::inventory(
                vec![],
                InventoryEnd::Truncated {
                    incomplete_search: true,
                },
            )?,
            Fixture::start()?,
            Fixture::inventory(
                vec![],
                InventoryEnd::Next {
                    next_page_token: "repeat",
                },
            )?,
            Fixture::inventory(
                vec![],
                InventoryEnd::Next {
                    next_page_token: "repeat",
                },
            )?,
            FetchRoute::failing("GET", START, 401),
        ])?;
        for expected in [2, 5, 6] {
            assert!(store.discover_event_ids(&mut discovery).await.is_err());
            assert!(matches!(discovery.0, DiscoveryState::Cold));
            assert_eq!(stub.calls().len(), expected);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn unrelated_files_stay_out_and_malformed_rows_cannot_seed_the_next_pull()
    -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut discovery = DriveDiscovery::default();
        let unrelated = File {
            name: "note.yaml".to_owned(),
            app_properties: Properties::Empty {},
            ..File::event("note", FIRST)
        };
        let stub = FetchStub::install(vec![
            Fixture::start()?,
            FetchRoute::ok(
                "GET",
                FILES,
                r#"{"files":[{"id":"truncated","name":"ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml","appProperties":{"event_id":"sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0"}}]}"#,
            ),
            Fixture::start()?,
            Fixture::inventory(
                vec![unrelated, File::event("b", SECOND)],
                InventoryEnd::Complete {},
            )?,
            Fixture::idle("initial")?,
            Fixture::idle("warm")?,
        ])?;
        let expected = Fixture::ids(&[SECOND])?;
        assert!(store.discover_event_ids(&mut discovery).await.is_err());
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
        assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
        assert_eq!(stub.calls().len(), 6);
        Ok(())
    }
}
