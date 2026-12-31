//! Requests and outcomes for owned local event-store transitions.
use super::LocalEventStore;
use crate::graph::VerifiedVaultEvent;
use crate::{EventError, EventId, EventInsertStatus, EventStorageBytes, VaultEvent};

pub struct LocalEventWrite {
    pub event_id: EventId,
    pub bytes: EventStorageBytes,
}
pub struct LocalOutboxWrite<'a> {
    pub provider_id: &'a str,
    pub event: LocalEventWrite,
}
#[derive(Clone, Copy)]
pub struct LocalOutboxRemoval<'a> {
    pub provider_id: &'a str,
    pub event_id: &'a EventId,
}
#[derive(Clone, Copy)]
pub struct LocalEventAppend<'a> {
    pub event: &'a VaultEvent,
    pub store_id: &'a str,
}
#[derive(Debug)]
pub struct LocalEventAppendOutcome {
    pub store: LocalEventStore,
    pub event_id: EventId,
    pub status: EventInsertStatus,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalOutboxRemovalResult {
    NotQueued,
    Removed(EventStorageBytes),
}
#[derive(Debug)]
pub struct LocalOutboxRemoved {
    pub store: LocalEventStore,
    pub removal: LocalOutboxRemovalResult,
}
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct LocalEventStoreRejection {
    pub store: LocalEventStore,
    #[source]
    pub cause: EventError,
}
impl LocalEventStoreRejection {
    #[must_use]
    pub fn into_cause(self) -> EventError {
        self.cause
    }
}

/// A stored row must match both its signed envelope and its index key.
pub(super) struct StoredEvent<'a> {
    pub(super) id: EventId,
    pub(super) request: crate::EventGraphInsert<'a>,
}

struct LocalEventIdMismatch {
    indexed: EventId,
    signed: EventId,
}

impl From<LocalEventIdMismatch> for EventError {
    fn from(mismatch: LocalEventIdMismatch) -> Self {
        debug_assert!(mismatch.indexed != mismatch.signed);
        Self::ParseStoredEvent("stored event address mismatch".to_owned())
    }
}

impl TryFrom<StoredEvent<'_>> for VerifiedVaultEvent {
    type Error = EventError;

    fn try_from(row: StoredEvent<'_>) -> crate::EventResult<Self> {
        let verified = Self::try_from(row.request)?;
        if verified.id() != &row.id {
            return Err(LocalEventIdMismatch {
                indexed: row.id,
                signed: verified.id().clone(),
            }
            .into());
        }
        Ok(verified)
    }
}

/// Only appendable states retain bytes to publish.
pub(super) enum PreparedLocalAppend {
    AlreadyPresent(EventId),
    Rejected {
        id: EventId,
        reason: crate::EventQuarantineReason,
    },
    Applied(LocalEventWrite),
    Pending {
        write: LocalEventWrite,
        reason: crate::EventPendingReason,
    },
}

impl PreparedLocalAppend {
    pub(super) fn commit(self, store: LocalEventStore) -> LocalEventAppendOutcome {
        match self {
            Self::AlreadyPresent(event_id) => LocalEventAppendOutcome {
                store,
                event_id,
                status: EventInsertStatus::Duplicate,
            },
            Self::Rejected { id, reason } => LocalEventAppendOutcome {
                store,
                event_id: id,
                status: EventInsertStatus::Quarantined(reason),
            },
            Self::Applied(write) => LocalEventAppendOutcome {
                event_id: write.event_id.clone(),
                store: store.put_event(write),
                status: EventInsertStatus::Applied,
            },
            Self::Pending { write, reason } => LocalEventAppendOutcome {
                event_id: write.event_id.clone(),
                store: store.put_event(write),
                status: EventInsertStatus::Pending(reason),
            },
        }
    }
}
