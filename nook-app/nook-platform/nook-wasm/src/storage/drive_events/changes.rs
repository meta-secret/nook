//! A manager-local Drive file index. A cursor covers the account's change log,
//! but the index keeps only admitted files of the resolved namespace. Capture
//! the cursor before listing, then drain through the final newStartPageToken.
//! Neither failed reads nor cancelled futures can publish a partial index.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;

use nook_core::{DriveEventParent, EventId, EventLogLocation};
use reqwest::Client;
use serde::Deserialize;

use super::{DriveEventFile, DriveEventStore, ListedEvent, ListingQuality, PageCompletion};
use crate::NookError;
use crate::storage::event_store::EventStore;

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
    files: BTreeMap<String, EventId>,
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
                    self.files.insert(file_id, EventId::parse(&event_id)?);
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
                ("fields", "nextPageToken,newStartPageToken,changes(fileId,removed,file(id,name,parents,mimeType,trashed,appProperties,createdTime))"),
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
                index = match index.apply(change)? {
                    FeedResult::Current(updated) => updated,
                    FeedResult::InspectFolder => return Ok(FeedResult::InspectFolder),
                };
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

    /// Used only on vault pulls. Reads and checked uploads still use live files.
    pub(crate) async fn discover_event_ids(
        &self,
        discovery: &mut DriveDiscovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let client = Client::new();
        let (index, quality) = match mem::take(&mut discovery.0) {
            DiscoveryState::Current(index)
                if index.parent == self.parent && index.location == *self.location =>
            {
                (index, ListingQuality::Complete)
            }
            DiscoveryState::Current(_) | DiscoveryState::Cold => {
                let cursor = self.drive_start(&client).await?;
                let listing = self.drive_listing().await?;
                let mut files = BTreeMap::new();
                for event in listing.events {
                    if event.file_id.trim().is_empty()
                        || files.insert(event.file_id, event.event_id).is_some()
                    {
                        return Err(NookError::Drive(
                            "Invalid or duplicate Drive file ID".to_owned(),
                        ));
                    }
                }
                (
                    DriveIndex {
                        parent: self.parent.clone(),
                        location: self.location.clone(),
                        cursor,
                        files,
                    },
                    listing.quality,
                )
            }
        };
        match self.drain_changes(&client, index).await? {
            FeedResult::InspectFolder => self.event_ids().await,
            FeedResult::Current(index) => {
                let ids = index.files.values().cloned().collect();
                if matches!(quality, ListingQuality::Complete) {
                    discovery.0 = DiscoveryState::Current(index);
                }
                Ok(ids)
            }
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::{DiscoveryState, DriveEventStore};
    use crate::storage::drive_events::DriveDiscovery;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::{DriveEventParent, EventId, EventLogLocation, ProviderSecretText, StoreId};
    use serde_json::json;
    use std::collections::BTreeSet;
    use wasm_bindgen_test::wasm_bindgen_test;

    const START: &str = "drive/v3/changes/startPageToken";
    const FILES: &str = "drive/v3/files?";
    const FIRST: &str = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
    const SECOND: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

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

        fn start() -> FetchRoute {
            FetchRoute::ok("GET", START, r#"{"startPageToken":"initial"}"#)
        }

        fn file(id: &str, digest: &str, folder: &str) -> serde_json::Value {
            json!({
                "id":id, "name":format!("{digest}.yaml"), "parents":[folder],
                "mimeType":"application/octet-stream", "trashed":false,
                "appProperties":{"event_id":format!("sha256u:{digest}")},
                "createdTime":"2026-11-01T12:00:00Z"
            })
        }

        fn list() -> FetchRoute {
            FetchRoute::ok(
                "GET",
                FILES,
                &json!({"files":[Self::file("a", FIRST, "vault")]}).to_string(),
            )
        }

        fn page(token: &str, response: &serde_json::Value) -> FetchRoute {
            FetchRoute::ok(
                "GET",
                &format!("changes?pageToken={token}&"),
                &response.to_string(),
            )
        }

        fn idle(token: &str) -> FetchRoute {
            Self::page(token, &json!({"changes":[],"newStartPageToken":"warm"}))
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
            Fixture::start(),
            FetchRoute::ok("GET", FILES, r#"{"files":[],"nextPageToken":"second"}"#),
            Fixture::list(),
            Fixture::page(
                "initial",
                &json!({
                    "changes":[{"fileId":"b","removed":false,"file":Fixture::file("b",SECOND,"vault")}],
                    "nextPageToken":"drain"
                }),
            ),
            Fixture::page(
                "drain",
                &json!({
                    "changes":[{"fileId":"unrelated","removed":false,"file":Fixture::file("unrelated",FIRST,"another")}],
                    "newStartPageToken":"warm"
                }),
            ),
            Fixture::idle("warm"),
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
        let mut trash = Fixture::file("new", SECOND, "vault");
        *trash
            .get_mut("trashed")
            .ok_or_else(|| anyhow::anyhow!("missing trash flag"))? = json!(true);
        let stub = FetchStub::install(vec![
            Fixture::start(),
            Fixture::list(),
            Fixture::idle("initial"),
            Fixture::page(
                "warm",
                &json!({"changes":[
                {"fileId":"copy","removed":false,"file":Fixture::file("copy",FIRST,"vault")},
                {"fileId":"a","removed":true},
                {"fileId":"new","removed":false,"file":Fixture::file("new",SECOND,"vault")}
            ],"newStartPageToken":"move"}),
            ),
            Fixture::page(
                "move",
                &json!({"changes":[
                {"fileId":"copy","removed":false,"file":Fixture::file("copy",FIRST,"other")},
                {"fileId":"new","removed":false,"file":trash}
            ],"newStartPageToken":"trash"}),
            ),
        ])?;
        assert_eq!(
            store.discover_event_ids(&mut discovery).await?,
            Fixture::ids(&[FIRST])?
        );
        assert_eq!(
            store.discover_event_ids(&mut discovery).await?,
            Fixture::ids(&[FIRST, SECOND])?
        );
        assert!(store.discover_event_ids(&mut discovery).await?.is_empty());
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
            Fixture::page("last", &json!({"changes":[]})),
            Fixture::page("last", &json!({"changes":[],"nextPageToken":"warm"})),
            Fixture::page("last", &json!({"changes":[],"newStartPageToken":""})),
            Fixture::page(
                "last",
                &json!({"changes":[],"newStartPageToken":"next","nextPageToken":"more"}),
            ),
            Fixture::page(
                "last",
                &json!({"changes":[{"fileId":"b","removed":false}],"newStartPageToken":"next"}),
            ),
            Fixture::page(
                "last",
                &json!({"changes":[{"fileId":"b","removed":false,"file":Fixture::file("c", SECOND, "vault")}],"newStartPageToken":"next"}),
            ),
        ] {
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start(),
                Fixture::list(),
                Fixture::idle("initial"),
                Fixture::page(
                    "warm",
                    &json!({"changes":[{"fileId":"a","removed":true}],"nextPageToken":"last"}),
                ),
                fault,
                Fixture::start(),
                Fixture::list(),
                Fixture::idle("initial"),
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
    async fn folder_and_visibility_changes_inspect_the_current_inventory() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let store = fixture.store("vault");
        let mut folder = Fixture::file("root", FIRST, "another");
        *folder
            .get_mut("mimeType")
            .ok_or_else(|| anyhow::anyhow!("missing mime type"))? =
            json!("application/vnd.google-apps.folder");
        if let Some(fields) = folder.as_object_mut() {
            fields.remove("appProperties");
        }
        let mut invisible = Fixture::file("a", FIRST, "vault");
        *invisible
            .get_mut("parents")
            .ok_or_else(|| anyhow::anyhow!("missing parent list"))? = json!([]);
        for change in [
            json!({"fileId":"root","removed":false,"file":folder}),
            json!({"fileId":"a","removed":false,"file":invisible}),
            json!({"fileId":"unidentified","removed":true}),
        ] {
            let mut discovery = DriveDiscovery::default();
            let stub = FetchStub::install(vec![
                Fixture::start(),
                Fixture::list(),
                Fixture::idle("initial"),
                Fixture::page(
                    "warm",
                    &json!({"changes":[change],"newStartPageToken":"next"}),
                ),
                FetchRoute::ok("GET", FILES, r#"{"files":[]}"#),
            ])?;
            assert_eq!(
                store.discover_event_ids(&mut discovery).await?,
                Fixture::ids(&[FIRST])?
            );
            assert!(store.discover_event_ids(&mut discovery).await?.is_empty());
            assert!(matches!(discovery.0, DiscoveryState::Cold));
            assert!(stub.calls().last().is_some_and(|call| call.contains(FILES)));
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
            Fixture::start(),
            Fixture::list(),
            Fixture::idle("initial"),
            Fixture::start(),
            FetchRoute::ok("GET", FILES, r#"{"files":[]}"#),
            Fixture::idle("initial"),
            Fixture::start(),
            Fixture::list(),
            Fixture::idle("initial"),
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
            Fixture::start(),
            FetchRoute::ok("GET", FILES, r#"{"files":[],"incompleteSearch":true}"#),
            Fixture::start(),
            FetchRoute::ok("GET", FILES, r#"{"files":[],"nextPageToken":"repeat"}"#),
            FetchRoute::ok("GET", FILES, r#"{"files":[],"nextPageToken":"repeat"}"#),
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
        let unrelated =
            json!({"id":"note","name":"note.yaml","createdTime":"2026-11-01T12:00:00Z"});
        let incomplete = json!({"id":"truncated","name":format!("{FIRST}.yaml"),"appProperties":{"event_id":format!("sha256u:{FIRST}")}});
        let stub = FetchStub::install(vec![
            Fixture::start(),
            FetchRoute::ok("GET", FILES, &json!({"files":[incomplete]}).to_string()),
            Fixture::page(
                "initial",
                &json!({"changes":[{"fileId":"b","removed":false,"file":Fixture::file("b",SECOND,"vault")}],"newStartPageToken":"discard"}),
            ),
            Fixture::start(),
            FetchRoute::ok(
                "GET",
                FILES,
                &json!({"files":[unrelated,Fixture::file("b",SECOND,"vault")]}).to_string(),
            ),
            Fixture::idle("initial"),
            Fixture::idle("warm"),
        ])?;
        let expected = Fixture::ids(&[SECOND])?;
        assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
        assert!(matches!(discovery.0, DiscoveryState::Cold));
        assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
        assert_eq!(store.discover_event_ids(&mut discovery).await?, expected);
        assert_eq!(stub.calls().len(), 7);
        Ok(())
    }
}
