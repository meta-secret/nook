//! Google Drive cursor and page transport, scoped to the indexed event folder.
use super::{DriveEventStore, DriveIndex, IndexedEvent, NookError};
use crate::DriveStorageClient;
use crate::storage::drive_events::{DriveEventFile, ListedEvent};
use nook_core::{EventId, ProviderSecretText, Sha256Hex};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use zeroize::Zeroize;

// Opaque query parameter. Bound both encrypted hints and live feed responses.
const MAX_CHANGE_TOKEN_BYTES: usize = 16 * 1024;
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(try_from = "String")]
pub(super) struct ChangeToken(ProviderSecretText);

impl ChangeToken {
    pub(super) fn revision(&self) -> Sha256Hex {
        Sha256Hex::from_bytes(self.0.expose().as_bytes())
    }
}

impl TryFrom<String> for ChangeToken {
    type Error = &'static str;

    fn try_from(mut token: String) -> Result<Self, Self::Error> {
        if token.is_empty() || token.trim() != token || token.len() > MAX_CHANGE_TOKEN_BYTES {
            token.zeroize();
            return Err("Invalid Drive change token");
        }
        ProviderSecretText::try_from(token)
            .map(Self)
            .map_err(|_| "Invalid Drive change token")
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
    next_page_token: CursorField,
    new_start_page_token: CursorField,
}

/// Boundary conversion: Drive supplies exactly one continuation or terminal cursor.
#[derive(Deserialize)]
#[serde(from = "Option<ChangeToken>")]
enum CursorField {
    Absent,
    Present(ChangeToken),
}
impl From<Option<ChangeToken>> for CursorField {
    fn from(value: Option<ChangeToken>) -> Self {
        match value {
            Some(token) => Self::Present(token),
            None => Self::Absent,
        }
    }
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

enum PageRead {
    Expired,
    Received(Page),
}

pub(super) enum FeedResult {
    Expired(DriveIndex),
    Current(DriveIndex),
    // Folder updates can change inherited visibility without one child change
    // per event. An unidentified removal could itself have been a folder.
    InspectFolder(DriveIndex),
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
            (true, ChangeDetails::Removed) => return Ok(FeedResult::InspectFolder(self)),
            (false, ChangeDetails::Present(file)) if file.metadata.id == file_id => {
                if file.mime_type == "application/vnd.google-apps.folder"
                    || file_id == self.parent.folder_id
                    || file.parents.is_empty()
                {
                    return Ok(FeedResult::InspectFolder(self));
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
    pub(super) async fn drive_start(&self, client: &Client) -> Result<ChangeToken, NookError> {
        let response = DriveStorageClient::fresh(
            client.get("https://www.googleapis.com/drive/v3/changes/startPageToken"),
        )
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
    ) -> Result<PageRead, NookError> {
        let response = DriveStorageClient::fresh(client.get("https://www.googleapis.com/drive/v3/changes"))
            .bearer_auth(self.token.expose())
            .query(&[
                ("pageToken", token.0.expose()),
                ("includeRemoved", "true"),
                ("pageSize", "1000"),
                ("fields", "nextPageToken,newStartPageToken,changes(fileId,removed,file(id,name,parents,mimeType,trashed,appProperties,createdTime,sha256Checksum))"),
            ])
            .send()
            .await.map_err(|_| NookError::Drive("Drive changes request failed".to_owned()))?;
        if response.status() == reqwest::StatusCode::GONE {
            return Ok(PageRead::Expired);
        }
        if !response.status().is_success() {
            return Err(NookError::Drive(format!(
                "Drive changes failed: {}",
                response.status()
            )));
        }
        response
            .json()
            .await
            .map(PageRead::Received)
            .map_err(|_| NookError::Drive("Invalid Drive changes response".to_owned()))
    }

    pub(super) async fn drain_changes(
        &self,
        client: &Client,
        mut index: DriveIndex,
        dirty: &mut BTreeSet<EventId>,
    ) -> Result<FeedResult, NookError> {
        let mut seen = BTreeSet::new();
        loop {
            if !seen.insert(index.cursor.revision()) {
                return Err(NookError::Drive("Repeated Drive change page".to_owned()));
            }
            let PageRead::Received(page) = self.drive_change_page(client, &index.cursor).await?
            else {
                return Ok(FeedResult::Expired(index));
            };
            let continuation = match (page.next_page_token, page.new_start_page_token) {
                (CursorField::Present(next), CursorField::Absent) => PageAdvance::Continue(next),
                (CursorField::Absent, CursorField::Present(start)) => PageAdvance::Finish(start),
                _ => return Err(NookError::Drive("Incomplete Drive change page".to_owned())),
            };
            for change in page.changes {
                let file_id = change.file_id.clone();
                if let Some(file) = index.files.get(&file_id) {
                    dirty.insert(file.id.clone());
                }
                index = match index.apply(change)? {
                    FeedResult::Current(updated) => updated,
                    other @ (FeedResult::InspectFolder(_) | FeedResult::Expired(_)) => {
                        return Ok(other);
                    }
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
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::{ChangeToken, MAX_CHANGE_TOKEN_BYTES};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn bounds_encrypted_and_live_cursors_before_request_construction() -> anyhow::Result<()> {
        for value in [
            String::new(),
            " ".to_owned(),
            " padded ".to_owned(),
            "x".repeat(MAX_CHANGE_TOKEN_BYTES + 1),
        ] {
            assert!(serde_json::from_str::<ChangeToken>(&serde_json::to_string(&value)?).is_err());
        }
        assert!(ChangeToken::try_from("x".repeat(MAX_CHANGE_TOKEN_BYTES)).is_ok());
        Ok(())
    }
}
