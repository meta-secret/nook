//! Only the encrypted, authenticated manager envelope may supply this snapshot.
//! Its account, mounted root and placement are authenticated before restoration.
//! The live lookup independently checks the parent folder and drains the feed.
use super::{ChangeToken, DiscoveryState, DriveChecksum, DriveDiscovery, DriveIndex, IndexedEvent};
use crate::{NookError, storage::ResumeEvidence};
use nook_core::{
    DriveEventParent, EventId, EventLogLocation, IdentityId, PlacedNamespace, Sha256Hex, StoreId,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DriveCheckpoint {
    parent: String,
    log: CheckpointLog,
    cursor: ChangeToken,
    events: Vec<CheckpointEvent>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
enum CheckpointLog {
    Vault(StoreId),
    Identity(IdentityId),
}

impl From<&EventLogLocation> for CheckpointLog {
    fn from(location: &EventLogLocation) -> Self {
        match location {
            EventLogLocation::Vault(id) => Self::Vault(id.clone()),
            EventLogLocation::Identity(id) => Self::Identity(id.clone()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointEvent {
    id: EventId,
    digest: Sha256Hex,
    copies: Vec<String>,
}

impl DriveCheckpoint {
    fn invalid() -> NookError {
        NookError::Drive("Invalid Drive inventory checkpoint".to_owned())
    }
}

impl DriveDiscovery {
    pub(crate) fn revision(&self) -> ResumeEvidence<Sha256Hex> {
        match &self.0 {
            DiscoveryState::Cold => ResumeEvidence::Cold,
            DiscoveryState::Current(index) => ResumeEvidence::Available(index.cursor.revision()),
        }
    }

    pub(crate) fn checkpoint(&self) -> Result<ResumeEvidence<DriveCheckpoint>, NookError> {
        let DiscoveryState::Current(index) = &self.0 else {
            return Ok(ResumeEvidence::Cold);
        };
        let mut grouped = BTreeMap::<&EventId, Vec<String>>::new();
        for (file, event) in &index.files {
            grouped.entry(&event.id).or_default().push(file.clone());
        }
        let mut events = Vec::with_capacity(index.verified.len());
        for (id, digest) in &index.verified {
            events.push(CheckpointEvent {
                id: id.clone(),
                digest: digest.clone(),
                copies: grouped.remove(id).ok_or_else(DriveCheckpoint::invalid)?,
            });
        }
        if !grouped.is_empty() {
            return Err(DriveCheckpoint::invalid());
        }
        Ok(ResumeEvidence::Available(DriveCheckpoint {
            parent: index.parent.folder_id.clone(),
            log: CheckpointLog::from(&index.location),
            cursor: index.cursor.clone(),
            events,
        }))
    }

    pub(crate) fn restore(
        checkpoint: DriveCheckpoint,
        placed: &PlacedNamespace,
        ids: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let parent = DriveEventParent::parse_folder_id(&checkpoint.parent)?;
        if checkpoint.parent != parent.folder_id
            || checkpoint.log != CheckpointLog::from(placed.location())
            || checkpoint.events.len() != ids.len()
        {
            return Err(DriveCheckpoint::invalid());
        }
        let mut verified = BTreeMap::new();
        let mut files = BTreeMap::new();
        for event in checkpoint.events {
            if !ids.contains(&event.id)
                || event.copies.is_empty()
                || verified.insert(event.id.clone(), event.digest).is_some()
            {
                return Err(DriveCheckpoint::invalid());
            }
            for file in event.copies {
                // The accepted whole-file digest belongs to the event, not every
                // duplicate. Recheck surviving copies on the next relevant delta.
                let indexed = IndexedEvent {
                    id: event.id.clone(),
                    checksum: DriveChecksum::Unknown,
                };
                if file.is_empty()
                    || file.trim() != file
                    || file == parent.folder_id
                    || files.insert(file, indexed).is_some()
                {
                    return Err(DriveCheckpoint::invalid());
                }
            }
        }
        Ok(Self(DiscoveryState::Current(DriveIndex {
            parent,
            location: placed.location().clone(),
            cursor: checkpoint.cursor,
            files,
            verified,
        })))
    }
}
