//! A file name and event ID do not identify the signature. Retain one
//! whole-file checksum per observed event, not a vote from each duplicate.
use std::collections::{BTreeMap, BTreeSet};

use nook_core::{EventId, LocalEventBytes, LocalEventStore, Sha256Hex};
use reqwest::Client;

use super::{DriveChecksum, DriveEventStore, DriveIndex, NookError};
use crate::storage::drive_events::{ListedEventRead, ParsedLogEvent, RemoteEventRead};

#[derive(Default)]
struct Copies {
    files: Vec<String>,
    digests: BTreeSet<Sha256Hex>,
    missing_digest: bool,
}

impl DriveIndex {
    pub(super) async fn verified_changes(
        mut self,
        store: &DriveEventStore<'_>,
        dirty: &BTreeSet<EventId>,
        local: &LocalEventStore,
    ) -> Result<Self, NookError> {
        if dirty.is_empty() {
            return Ok(self);
        }
        let mut groups = BTreeMap::<EventId, Copies>::new();
        for (file_id, file) in &self.files {
            if dirty.contains(&file.id) {
                let copies = groups.entry(file.id.clone()).or_default();
                copies.files.push(file_id.clone());
                match &file.checksum {
                    DriveChecksum::Known(checksum) => {
                        copies.digests.insert(checksum.clone());
                    }
                    DriveChecksum::Unknown => copies.missing_digest = true,
                }
            }
        }
        for id in dirty {
            let Some(copies) = groups.remove(id) else {
                if self.verified.contains_key(id) {
                    return Err(NookError::Drive(
                        "Drive lost the last copy of an event".to_owned(),
                    ));
                }
                continue;
            };
            let digest = copies.resolve(store, id, local.get_bytes(id)).await?;
            if let Some(prior) = self.verified.insert(id.clone(), digest.clone())
                && prior != digest
            {
                return Err(NookError::Drive(
                    "Drive changed an immutable event".to_owned(),
                ));
            }
        }
        Ok(self)
    }
}

impl Copies {
    /// Only equal, present checksums can stand in for complete reads. For
    /// mixed duplicates, reject differing signed events and ignore junk
    /// exactly as the ordinary per-event read does.
    async fn resolve(
        self,
        store: &DriveEventStore<'_>,
        id: &EventId,
        local: LocalEventBytes,
    ) -> Result<Sha256Hex, NookError> {
        if !self.missing_digest
            && self.digests.len() == 1
            && let Some(digest) = self.digests.first()
            && match &local {
                LocalEventBytes::UnknownEvent => true,
                LocalEventBytes::Stored(bytes) => Sha256Hex::from_bytes(bytes.as_ref()) == *digest,
            }
        {
            return Ok(digest.clone());
        }
        let read = store
            .read_listed_event(ListedEventRead {
                client: &Client::new(),
                event_id: id.clone(),
                file_ids: self.files,
            })
            .await?;
        let RemoteEventRead::Retrieved(bytes) = read.read else {
            return Err(NookError::Drive("Missing attested Drive event".to_owned()));
        };
        if let LocalEventBytes::Stored(local) = local
            && ParsedLogEvent::parse(local.as_ref(), store.location)?
                != ParsedLogEvent::parse(bytes.as_ref(), store.location)?
        {
            return Err(NookError::Drive(
                "Drive event differs from the local signed event".to_owned(),
            ));
        }
        Ok(Sha256Hex::from_bytes(bytes.as_ref()))
    }
}
