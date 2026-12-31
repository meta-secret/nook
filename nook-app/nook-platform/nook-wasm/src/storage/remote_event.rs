//! Outcome of reading content-addressed event bytes from a provider.
use super::checked_event_write::CheckedEventWrite;
use super::cloud_floor::CloudFloor;
use crate::NookError;
use nook_core::{CloudInventory, EventId, EventStorageBytes};
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RemoteEventRead {
    Unavailable,
    Retrieved(EventStorageBytes),
}

/// Complete provider evidence after conditional publication or verified replay.
/// Neither a successful request nor the submitted IDs alone establish it.
pub(crate) struct ConfirmedHistory(BTreeSet<EventId>);

pub(super) struct PublicationObservation<'a> {
    pub(super) approved: &'a BTreeSet<EventId>,
    pub(super) submitted: &'a [CheckedEventWrite<'a>],
    pub(super) observed: BTreeSet<EventId>,
}

impl TryFrom<PublicationObservation<'_>> for ConfirmedHistory {
    type Error = NookError;

    fn try_from(observation: PublicationObservation<'_>) -> Result<Self, Self::Error> {
        let PublicationObservation {
            approved,
            submitted,
            observed,
        } = observation;
        let mut expected = approved.clone();
        expected.extend(submitted.iter().map(|event| event.event_id().clone()));
        match observed {
            ids if ids == expected => Ok(Self(ids)),
            _ => Err(NookError::CloudInventoryConflict),
        }
    }
}

impl ConfirmedHistory {
    pub(crate) fn reconcile(self, next: CloudInventory) -> Result<CloudInventory, NookError> {
        match self {
            Self(ids) if ids == next.event_ids() => Ok(next),
            _ => Err(NookError::CloudInventoryConflict),
        }
    }

    pub(super) async fn publish(self, floor: &CloudFloor) -> Result<(), NookError> {
        let Self(ids) = self;
        floor.published(&ids).await
    }
}
