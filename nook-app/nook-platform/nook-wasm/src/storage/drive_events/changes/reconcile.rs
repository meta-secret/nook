//! The Drive change feed spans the whole account. A folder change can be
//! an unrelated namespace creation or an ancestor losing access. Only a
//! fresh, unambiguous lookup can distinguish a still-mounted event folder.
use super::{ChangeToken, DriveEventStore, DriveIndex, FeedResult, IndexedEvent};
use crate::NookError;
use crate::storage::drive_namespace::DriveNamespace;
use nook_core::{DriveEventParent, EventId, PlacedNamespace, Sha256Hex};
use reqwest::Client;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum DriveProbe<'a> {
    /// During a write, return contention to the owner of the signed plan.
    Publication,
    Mounted {
        root: &'a DriveEventParent,
        placed: &'a PlacedNamespace,
    },
}

impl DriveEventStore<'_> {
    pub(super) async fn reconcile_folder(
        &self,
        client: &Client,
        dirty: &mut BTreeSet<EventId>,
        index: DriveIndex,
        probe: DriveProbe<'_>,
    ) -> Result<FeedResult, NookError> {
        let DriveProbe::Mounted { root, placed } = probe else {
            return Err(NookError::CloudInventoryConflict);
        };
        // Capture before re-resolution so a second change during the scope
        // check or listing is still observed by the terminal drain.
        let cursor = self.drive_start(client).await?;
        let listed = DriveNamespace::list_folders(self.token, root, self.location.kind()).await?;
        let mut matches = listed
            .iter()
            .filter(|candidate| candidate.placed.location() == self.location);
        let Some(folder) = matches.next() else {
            return Err(NookError::Drive(
                "Drive namespace is no longer visible".to_owned(),
            ));
        };
        if matches.next().is_some() || &folder.placed != placed || folder.folder != self.parent {
            return Err(NookError::Drive(
                "Drive namespace changed or is ambiguous".to_owned(),
            ));
        }
        match self
            .bootstrap(client, dirty, index.verified, cursor)
            .await?
        {
            FeedResult::InspectFolder(_) => Err(NookError::Drive(
                "Drive namespace changed again during verification".to_owned(),
            )),
            result => Ok(result),
        }
    }

    pub(super) async fn bootstrap(
        &self,
        client: &Client,
        dirty: &mut BTreeSet<EventId>,
        verified: BTreeMap<EventId, Sha256Hex>,
        cursor: ChangeToken,
    ) -> Result<FeedResult, NookError> {
        dirty.extend(verified.keys().cloned());
        let listing = self.list_drive_events().await?;
        let mut files = BTreeMap::new();
        for event in listing {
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
        let index = DriveIndex {
            parent: self.parent.clone(),
            location: self.location.clone(),
            cursor,
            files,
            verified,
        };
        self.drain_changes(client, index, dirty).await
    }
}
