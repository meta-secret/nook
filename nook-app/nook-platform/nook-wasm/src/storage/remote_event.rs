//! Outcome of reading content-addressed event bytes from a provider.
use super::checked_event_write::CheckedEventWrite;
use super::cloud_floor::{CloudFloor, ProviderFloorRef};
use super::drive_events::{DriveEventStore, DrivePublication};
use super::github_events::{GitHubEventStore, GitHubPublication};
use super::icloud::{ICloudEventStore, ICloudLocation, ICloudPublication};
use crate::NookError;
use crate::storage::provider_request::InventoryError;
use nook_core::{
    CloudInventory, CloudInventoryUpdate, EventId, EventStorageBytes, PlacedNamespace, Sha256Hex,
};
use std::borrow::Cow;
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RemoteEventRead {
    Unavailable,
    Retrieved(EventStorageBytes),
}

/// A confirmation covers one resolved provider and namespace, even if another
/// destination holds exactly the same set of events.
struct PublicationTarget {
    provider: ProviderFloorRef,
    placed: PlacedNamespace,
}

pub(super) struct PendingPublication {
    target: PublicationTarget,
    expected: BTreeSet<EventId>,
}

pub(crate) struct ConfirmedHistory {
    target: PublicationTarget,
    ids: BTreeSet<EventId>,
}

/// The approved history and submitted writes from a single provider request.
#[derive(Clone, Copy)]
struct PublicationBatch<'a> {
    approved: &'a BTreeSet<EventId>,
    events: &'a [CheckedEventWrite<'a>],
}

impl PublicationTarget {
    fn pending(self, batch: PublicationBatch<'_>) -> PendingPublication {
        let mut expected = batch.approved.clone();
        expected.extend(batch.events.iter().map(|event| event.event_id().clone()));
        PendingPublication {
            target: self,
            expected,
        }
    }
}

impl GitHubEventStore<'_> {
    pub(super) fn pending_publication(
        &self,
        request: &GitHubPublication<'_>,
    ) -> PendingPublication {
        PublicationTarget {
            provider: ProviderFloorRef::github(self.repo),
            placed: self.placed.clone(),
        }
        .pending(PublicationBatch {
            approved: request.approved,
            events: request.events,
        })
    }
}

impl ICloudEventStore<'_> {
    pub(super) fn pending_publication(
        &self,
        request: &ICloudPublication<'_>,
    ) -> Result<PendingPublication, NookError> {
        let cloud = ICloudLocation {
            token: self.web_auth_token,
            share: Cow::Borrowed(self.target),
        };
        Ok(PublicationTarget {
            provider: ProviderFloorRef::try_from(&cloud)?,
            placed: self.placed.clone(),
        }
        .pending(PublicationBatch {
            approved: request.approved,
            events: request.events,
        }))
    }
}

impl DriveEventStore<'_> {
    pub(super) fn pending_publication(&self, request: &DrivePublication<'_>) -> PendingPublication {
        PublicationTarget {
            provider: ProviderFloorRef::from(self.target.root()),
            placed: self.target.placement().clone(),
        }
        .pending(PublicationBatch {
            approved: request.approved,
            events: request.events,
        })
    }
}

impl PendingPublication {
    pub(super) fn confirm(
        self,
        observed: BTreeSet<EventId>,
    ) -> Result<ConfirmedHistory, NookError> {
        if self.expected != observed {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(ConfirmedHistory {
            target: self.target,
            ids: observed,
        })
    }
}

impl ConfirmedHistory {
    pub(crate) fn reconcile(self, next: CloudInventory) -> Result<CloudInventory, NookError> {
        next.confirm(CloudInventoryUpdate {
            scope: &Sha256Hex::from(&self.target.provider),
            placement: &self.target.placed,
            ids: &self.ids,
        })
        .map_err(InventoryError::Confirmation)
        .map_err(NookError::from)
    }

    pub(super) async fn publish(self, floor: &CloudFloor) -> Result<(), NookError> {
        if !floor.matches(&self.target.provider, &self.target.placed) {
            return Err(NookError::CloudInventoryConflict);
        }
        floor.published(&self.ids).await
    }
}
