//! Google Drive cursor and page transport, scoped to the indexed event folder.
use super::{DriveEventStore, DriveIndex, IndexedEvent, NookError};
use crate::storage::drive_events::{DriveEventFile, ListedEvent, PageCompletion};
use nook_core::EventId;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Clone)]
#[serde(try_from = "String")]
pub(super) struct ChangeToken(String);

impl ChangeToken {
    pub(super) fn revision(&self) -> nook_core::Sha256Hex {
        nook_core::Sha256Hex::from_bytes(self.0.as_bytes())
    }
}

impl TryFrom<String> for ChangeToken {
    type Error = &'static str;

    fn try_from(token: String) -> Result<Self, Self::Error> {
        if token.is_empty() || token.trim() != token {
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

enum PageRead {
    Expired,
    Received(Page),
}

pub(super) enum FeedResult {
    Expired(DriveIndex),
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
    pub(super) async fn drive_start(&self, client: &Client) -> Result<ChangeToken, NookError> {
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
    ) -> Result<PageRead, NookError> {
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
            if !seen.insert(index.cursor.clone()) {
                return Err(NookError::Drive("Repeated Drive change page".to_owned()));
            }
            let PageRead::Received(page) = self.drive_change_page(client, &index.cursor).await?
            else {
                return Ok(FeedResult::Expired(index));
            };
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
                    other @ (FeedResult::InspectFolder | FeedResult::Expired(_)) => {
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
