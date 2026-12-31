//! Outcome of reading content-addressed event bytes from a provider.
use super::checked_event_write::CheckedEventWrite;
use super::cloud_floor::CloudFloor;
use super::drive_events::{DriveEventStore, DrivePublication};
use super::github_events::{GitHubEventStore, GitHubPublication};
use super::icloud::{ICloudEventStore, ICloudLocation, ICloudPublication};
use crate::NookError;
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
    provider: String,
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

impl PublicationTarget {
    fn pending(
        self,
        approved: &BTreeSet<EventId>,
        events: &[CheckedEventWrite<'_>],
    ) -> PendingPublication {
        let mut expected = approved.clone();
        expected.extend(events.iter().map(|event| event.event_id().clone()));
        PendingPublication {
            target: self,
            expected,
        }
    }
}

impl GitHubEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: GitHubPublication<'_>,
    ) -> Result<ConfirmedHistory, NookError> {
        let pending = PublicationTarget {
            provider: format!("github:{}:", self.repo.to_ascii_lowercase()),
            placed: self.placed.clone(),
        }
        .pending(request.approved, request.events);
        self.publish_scoped(request, pending).await
    }
}

impl ICloudEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: ICloudPublication<'_>,
    ) -> Result<ConfirmedHistory, NookError> {
        let cloud = ICloudLocation {
            token: self.web_auth_token,
            share: Cow::Borrowed(self.target),
        };
        let pending = PublicationTarget {
            provider: cloud.floor_ref()?,
            placed: self.placed.clone(),
        }
        .pending(request.approved, request.events);
        self.publish_scoped(request, pending).await
    }
}

impl DriveEventStore<'_> {
    pub(crate) async fn publish_events(
        &self,
        request: DrivePublication<'_>,
    ) -> Result<ConfirmedHistory, NookError> {
        if request.placed.location() != self.location {
            return Err(NookError::CloudInventoryConflict);
        }
        let pending = PublicationTarget {
            provider: format!("drive:{}", request.root.folder_id),
            placed: request.placed.clone(),
        }
        .pending(request.approved, request.events);
        self.publish_scoped(request, pending).await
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
            scope: &Sha256Hex::from_bytes(self.target.provider.as_bytes()),
            placement: &self.target.placed,
            ids: &self.ids,
        })
        .map_err(|_| NookError::CloudInventoryConflict)
    }

    pub(super) async fn publish(self, floor: &CloudFloor) -> Result<(), NookError> {
        if !floor.matches(&self.target.provider, &self.target.placed) {
            return Err(NookError::CloudInventoryConflict);
        }
        floor.published(&self.ids).await
    }
}
