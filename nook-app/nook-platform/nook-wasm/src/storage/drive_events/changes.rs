//! A manager-local Drive file index. A cursor covers the account's change log,
//! but the index keeps only admitted files of the resolved namespace. Capture
//! the cursor before listing, then drain through the final newStartPageToken.
//! Neither failed reads nor cancelled futures can publish a partial index.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
mod verification;

use nook_core::{DriveEventParent, EventId, EventLogLocation};
use reqwest::Client;
use serde::Deserialize;

use super::{
    DriveChecksum, DriveEventFile, DriveEventStore, ListedEvent, ListingQuality, PageCompletion,
};
use crate::NookError;

/// The manager scopes this to the exact prepared connection, including its
/// authorization. A newly resolved namespace must also match before reuse.
#[derive(Default)]
pub(crate) struct DriveDiscovery(DiscoveryState);

#[derive(Default)]
enum DiscoveryState {
    #[default]
    Cold,
    Current(DriveIndex),
}

struct DriveIndex {
    parent: DriveEventParent,
    location: EventLogLocation,
    cursor: ChangeToken,
    // Drive names are not unique. Removing one copy must leave its siblings.
    files: BTreeMap<String, IndexedEvent>,
    verified: BTreeMap<EventId, nook_core::Sha256Hex>,
}

#[derive(Clone)]
struct IndexedEvent {
    id: EventId,
    checksum: DriveChecksum,
}

#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord, Clone)]
#[serde(try_from = "String")]
struct ChangeToken(String);

impl TryFrom<String> for ChangeToken {
    type Error = &'static str;

    fn try_from(token: String) -> Result<Self, Self::Error> {
        if token.trim().is_empty() {
            return Err("Missing Drive change token");
        }
        Ok(Self(token))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    start_page_token: ChangeToken,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    changes: Vec<Change>,
    next_page_token: PageCompletion,
    new_start_page_token: PageCompletion,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    file_id: String,
    removed: bool,
    file: ChangeDetails,
}

/// Boundary conversion: Drive omits the file for a deletion or loss of access.
#[derive(Deserialize)]
#[serde(from = "Option<ChangedFile>")]
enum ChangeDetails {
    Removed,
    Present(ChangedFile),
}

impl From<Option<ChangedFile>> for ChangeDetails {
    fn from(value: Option<ChangedFile>) -> Self {
        match value {
            Some(file) => Self::Present(file),
            None => Self::Removed,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangedFile {
    mime_type: String,
    trashed: bool,
    // Drive can omit parents when the user cannot see the containing folder.
    #[serde(default)]
    parents: Vec<String>,
    #[serde(flatten)]
    metadata: DriveEventFile,
}

enum PageAdvance {
    Continue(ChangeToken),
    Finish(ChangeToken),
}

enum FeedResult {
    Current(DriveIndex),
    // Folder updates can change inherited visibility without one child change
    // per event. An unidentified removal could itself have been a folder.
    InspectFolder,
}

impl DriveIndex {
    fn apply(mut self, change: Change) -> Result<FeedResult, NookError> {
        let Change {
            file_id,
            removed,
            file,
        } = change;
        if file_id.trim().is_empty() {
            return Err(NookError::Drive("Drive change has no file ID".to_owned()));
        }
        let known = self.files.remove(&file_id).is_some();
        match (removed, file) {
            (true, ChangeDetails::Removed) if known => {}
            (true, ChangeDetails::Removed) => return Ok(FeedResult::InspectFolder),
            (false, ChangeDetails::Present(file)) if file.metadata.id == file_id => {
                if file.mime_type == "application/vnd.google-apps.folder"
                    || file_id == self.parent.folder_id
                    || file.parents.is_empty()
                {
                    return Ok(FeedResult::InspectFolder);
                }
                if !file.trashed
                    && file.parents.contains(&self.parent.folder_id)
                    && let ListedEvent::Event(event_id) =
                        DriveEventStore::drive_listed_event_id(&file.metadata)
                {
                    self.files.insert(
                        file_id,
                        IndexedEvent {
                            id: EventId::parse(&event_id)?,
                            checksum: file.metadata.sha256_checksum,
                        },
                    );
                }
            }
            _ => {
                return Err(NookError::Drive(
                    "Inconsistent Drive file change".to_owned(),
                ));
            }
        }
        Ok(FeedResult::Current(self))
    }
}

impl DriveEventStore<'_> {
    async fn drive_start(&self, client: &Client) -> Result<ChangeToken, NookError> {
        let response = client
            .get("https://www.googleapis.com/drive/v3/changes/startPageToken")
            .bearer_auth(self.token.expose())
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(NookError::Drive(format!(
                "Drive start cursor failed: {}",
                response.status()
            )));
        }
        let start: Start = response
            .json()
            .await
            .map_err(|_| NookError::Drive("Invalid Drive start cursor".to_owned()))?;
        Ok(start.start_page_token)
    }

    async fn drive_change_page(
        &self,
        client: &Client,
        token: &ChangeToken,
    ) -> Result<Page, NookError> {
        let response = client
            .get("https://www.googleapis.com/drive/v3/changes")
            .bearer_auth(self.token.expose())
            .query(&[
                ("pageToken", token.0.as_str()),
                ("includeRemoved", "true"),
                ("pageSize", "1000"),
                ("fields", "nextPageToken,newStartPageToken,changes(fileId,removed,file(id,name,parents,mimeType,trashed,appProperties,createdTime,sha256Checksum))"),
            ])
            .send()
            .await.map_err(|_| NookError::Drive("Drive changes request failed".to_owned()))?;
        if !response.status().is_success() {
            return Err(NookError::Drive(format!(
                "Drive changes failed: {}",
                response.status()
            )));
        }
        response
            .json()
            .await
            .map_err(|_| NookError::Drive("Invalid Drive changes response".to_owned()))
    }

    async fn drain_changes(
        &self,
        client: &Client,
        mut index: DriveIndex,
        dirty: &mut BTreeSet<EventId>,
    ) -> Result<FeedResult, NookError> {
        let mut seen = BTreeSet::new();
        loop {
            if !seen.insert(index.cursor.clone()) {
                return Err(NookError::Drive("Repeated Drive change page".to_owned()));
            }
            let page = self.drive_change_page(client, &index.cursor).await?;
            let continuation = match (page.next_page_token, page.new_start_page_token) {
                (PageCompletion::Continue(next), PageCompletion::Complete) => {
                    PageAdvance::Continue(
                        ChangeToken::try_from(next)
                            .map_err(|message| NookError::Drive(message.to_owned()))?,
                    )
                }
                (PageCompletion::Complete, PageCompletion::Continue(start)) => PageAdvance::Finish(
                    ChangeToken::try_from(start)
                        .map_err(|message| NookError::Drive(message.to_owned()))?,
                ),
                _ => return Err(NookError::Drive("Incomplete Drive change page".to_owned())),
            };
            for change in page.changes {
                let file_id = change.file_id.clone();
                if let Some(file) = index.files.get(&file_id) {
                    dirty.insert(file.id.clone());
                }
                index = match index.apply(change)? {
                    FeedResult::Current(updated) => updated,
                    FeedResult::InspectFolder => return Ok(FeedResult::InspectFolder),
                };
                if let Some(file) = index.files.get(&file_id) {
                    dirty.insert(file.id.clone());
                }
            }
            match continuation {
                PageAdvance::Continue(next) => index.cursor = next,
                PageAdvance::Finish(start) => {
                    index.cursor = start;
                    return Ok(FeedResult::Current(index));
                }
            }
        }
    }

    /// The same scoped discovery guards both pulls and checked publication.
    pub(crate) async fn discover_event_ids(
        &self,
        discovery: &mut DriveDiscovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let client = Client::new();
        let mut dirty = BTreeSet::new();
        let mut local = nook_core::LocalEventStore::new();
        let index = match mem::take(&mut discovery.0) {
            DiscoveryState::Current(index)
                if index.parent == self.parent && index.location == *self.location =>
            {
                index
            }
            DiscoveryState::Current(_) | DiscoveryState::Cold => {
                let cursor = self.drive_start(&client).await?;
                let listing = self.drive_listing().await?;
                if let EventLogLocation::Vault(store) = self.location {
                    local =
                        crate::NookDatabase::load_local_event_store_strict(store.as_str()).await?;
                }
                if matches!(listing.quality, ListingQuality::SkippedRows) {
                    return Err(NookError::Drive("Incomplete Drive inventory".to_owned()));
                }
                let mut files = BTreeMap::new();
                for event in listing.events {
                    dirty.insert(event.event_id.clone());
                    if event.file_id.trim().is_empty()
                        || files
                            .insert(
                                event.file_id,
                                IndexedEvent {
                                    id: event.event_id,
                                    checksum: event.checksum,
                                },
                            )
                            .is_some()
                    {
                        return Err(NookError::Drive(
                            "Invalid or duplicate Drive file ID".to_owned(),
                        ));
                    }
                }
                DriveIndex {
                    parent: self.parent.clone(),
                    location: self.location.clone(),
                    cursor,
                    files,
                    verified: BTreeMap::new(),
                }
            }
        };
        match self.drain_changes(&client, index, &mut dirty).await? {
            // A parent or visibility change requires a new authenticated
            // resolution, never another read through the old folder ID.
            FeedResult::InspectFolder => Err(NookError::Drive(
                "Drive inventory changed or lost visibility".to_owned(),
            )),
            FeedResult::Current(index) => {
                let index = index.verified_changes(self, &dirty, &local).await?;
                let ids = index.verified.keys().cloned().collect();
                discovery.0 = DiscoveryState::Current(index);
                Ok(ids)
            }
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    mod publication;

    use super::{DiscoveryState, DriveEventStore};
    use crate::storage::drive_events::DriveDiscovery;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::{DriveEventParent, EventId, EventLogLocation, ProviderSecretText, StoreId};
    use serde::Serialize;
    use std::collections::BTreeSet;
    use wasm_bindgen_test::wasm_bindgen_test;

    const START: &str = "drive/v3/changes/startPageToken";
    const FILES: &str = "drive/v3/files?";
    const FIRST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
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

    struct Fixture {
        token: ProviderSecretText,
        location: EventLogLocation,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                token: WasmFixture::secret("drive-test")?,
                location: EventLogLocation::Vault(StoreId::parse("store_testtoken11")?),
            })
        }

        fn store(&self, folder: &str) -> DriveEventStore<'_> {
            DriveEventStore {
                token: &self.token,
                parent: DriveEventParent::shared_folder_id(folder),
                location: &self.location,
            }
        }

        fn start() -> anyhow::Result<FetchRoute> {
            let response = StartPage {
                start_page_token: "initial",
            };
            Ok(FetchRoute::ok(
                "GET",
                START,
                &serde_json::to_string(&response)?,
            ))
        }
        fn inventory(files: Vec<File>, completion: InventoryEnd) -> anyhow::Result<FetchRoute> {
            let response = Inventory { files, completion };
            Ok(FetchRoute::ok(
                "GET",
                FILES,
                &serde_json::to_string(&response)?,
            ))
        }
        fn list() -> anyhow::Result<FetchRoute> {
            Self::inventory(vec![File::event("a", FIRST)], InventoryEnd::Complete {})
        }
        fn empty() -> anyhow::Result<FetchRoute> {
            Self::inventory(vec![], InventoryEnd::Complete {})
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
            Ok(FetchRoute::ok(
                "GET",
                &format!("changes?pageToken={token}&"),
                &serde_json::to_string(&response)?,
            ))
        }
        fn idle(token: &str) -> anyhow::Result<FetchRoute> {
            Self::page(token, vec![], Continuation::NewStartPageToken("warm"))
        }
        fn ids(digests: &[&str]) -> anyhow::Result<BTreeSet<EventId>> {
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
            FetchRoute::failing("GET", "pageToken=last", 410),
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
        let other = Fixture {
            token: WasmFixture::secret("drive-test")?,
            location: EventLogLocation::Vault(StoreId::parse("store_testtoken22")?),
        };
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
