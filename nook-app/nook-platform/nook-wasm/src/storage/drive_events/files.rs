//! Drive event files keep their identity across listing, upload and discovery.
use nook_core::DriveEventParent;
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use std::iter;

/// A Drive file ID, distinct from the event digest and authorization token.
#[derive(Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(try_from = "String")]
pub(super) struct DriveFileId {
    value: String,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum DriveFileIdError {
    #[error("Drive file ID is blank")]
    Blank,
    #[error("Checkpoint file ID is padded")]
    Padded,
}

impl TryFrom<String> for DriveFileId {
    type Error = DriveFileIdError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.trim() {
            "" => Err(DriveFileIdError::Blank),
            _ => Ok(Self { value }),
        }
    }
}

impl DriveFileId {
    pub(super) fn media_request(&self, client: &Client) -> RequestBuilder {
        client.get(format!(
            "https://www.googleapis.com/drive/v3/files/{}?alt=media",
            urlencoding::encode(&self.value)
        ))
    }
}

// A change can refer to the namespace folder itself.
impl PartialEq<DriveEventParent> for DriveFileId {
    fn eq(&self, parent: &DriveEventParent) -> bool {
        self.value == parent.folder_id
    }
}

/// Preserve the checkpoint's string encoding. Validate restored copies when
/// they enter the index so invalid IDs still report `InvalidCheckpoint`.
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct CheckpointCopy {
    value: String,
}

impl From<DriveFileId> for CheckpointCopy {
    fn from(file: DriveFileId) -> Self {
        Self { value: file.value }
    }
}

impl TryFrom<CheckpointCopy> for DriveFileId {
    type Error = DriveFileIdError;

    fn try_from(copy: CheckpointCopy) -> Result<Self, Self::Error> {
        match copy.value.trim() {
            id if id == copy.value => Self::try_from(copy.value),
            _ => Err(DriveFileIdError::Padded),
        }
    }
}

/// A listed event always has a first file, and may have duplicates.
pub(super) struct ListedEventFiles {
    pub(super) first: DriveFileId,
    pub(super) additional: Vec<DriveFileId>,
}

impl From<DriveFileId> for ListedEventFiles {
    fn from(first: DriveFileId) -> Self {
        Self {
            first,
            additional: Vec::new(),
        }
    }
}

impl ListedEventFiles {
    pub(super) fn ids(&self) -> impl Iterator<Item = &DriveFileId> {
        iter::once(&self.first).chain(&self.additional)
    }
}
