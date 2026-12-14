//! Metadata and required reads come from the same complete Drive listing.
use super::{CreatedTime, DriveEventStore, EventStore, ListedDriveEvent, ListedEventRead};
use crate::NookError;
use crate::storage::cloud_floor::CloudFloor;
use futures_util::{StreamExt, TryStreamExt, stream};
use nook_core::{LocalEventWrite, ProviderVaultTime};
use reqwest::Client;
use std::collections::BTreeMap;

pub(crate) struct DriveVaultEventListing {
    pub(super) files: Vec<ListedDriveEvent>,
}

impl DriveVaultEventListing {
    /// Count each ID once and check prior history without admitting new IDs.
    pub(crate) async fn times(
        &self,
        floor: CloudFloor,
    ) -> Result<Vec<ProviderVaultTime>, NookError> {
        let mut events = BTreeMap::new();
        for listed in &self.files {
            events
                .entry(listed.event_id.clone())
                .or_insert(&listed.created);
        }
        floor.check(&events.keys().cloned().collect()).await?;
        events
            .into_values()
            .map(CreatedTime::provider_time)
            .collect()
    }

    /// Require a matching copy for every observed ID before admitting any
    /// history, even when the browser has no previously admitted IDs.
    pub(crate) async fn read(
        self,
        store: &DriveEventStore<'_>,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let client = Client::new();
        stream::iter(DriveEventStore::files_by_event(self.files))
            .map(|(event_id, file_ids)| {
                store.read_listed_event(ListedEventRead {
                    client: &client,
                    event_id,
                    file_ids,
                })
            })
            .buffered(DriveEventStore::READ_CONCURRENCY)
            .try_collect()
            .await
    }
}
