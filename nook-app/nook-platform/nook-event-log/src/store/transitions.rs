//! Requests and outcomes for owned local event-store transitions.
use super::{LocalEventBytes, LocalEventStore};
use crate::SignedVaultEvent;
use crate::graph::{
    EventGraphInsertion, EventGraphRejection, SelectedVaultEvent, VerifiedGraphInsert,
    VerifiedVaultEvent,
};
use crate::{
    EventError, EventId, EventInsertStatus, EventResult, EventStorageBytes, StoreId, VaultEvent,
};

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

pub(crate) struct LocalEventAddress<'a> {
    pub(crate) id: EventId,
    pub(crate) store: &'a StoreId,
}

/// A stored row must match both its signed envelope and its index key.
pub(super) struct StoredEvent<'a> {
    pub(super) id: EventId,
    pub(super) request: SelectedVaultEvent<'a>,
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
        match verified.id() {
            signed if signed == &row.id => Ok(verified),
            signed => Err(LocalEventIdMismatch {
                indexed: row.id,
                signed: signed.clone(),
            }
            .into()),
        }
    }
}

/// Only appendable states retain bytes to publish.
enum AppendDecision {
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

/// The destination and admission decision leave preparation together.
struct PreparedLocalAppend {
    store: LocalEventStore,
    decision: AppendDecision,
}

impl LocalEventStore {
    /// Verify the copy at this exact signed address. Other rows may be malformed.
    pub fn checked_local_copy(&self, signed: &SignedVaultEvent) -> EventResult<LocalEventBytes> {
        self.stored_copy(LocalEventAddress::try_from(signed)?)
    }

    fn stored_copy(&self, address: LocalEventAddress<'_>) -> EventResult<LocalEventBytes> {
        let bytes = self.get_bytes(&address.id);
        let LocalEventBytes::Stored(stored) = &bytes else {
            return Ok(LocalEventBytes::UnknownEvent);
        };
        VerifiedVaultEvent::try_from(StoredEvent {
            id: address.id,
            request: SelectedVaultEvent {
                event: VaultEvent::parse_event_storage_bytes(stored)?,
                expected_store_id: address.store,
            },
        })?;
        Ok(bytes)
    }

    pub fn append_event(
        self,
        request: LocalEventAppend<'_>,
    ) -> Result<LocalEventAppendOutcome, LocalEventStoreRejection> {
        let prepared = match self.admit_append(request) {
            Ok(decision) => PreparedLocalAppend {
                store: self,
                decision,
            },
            Err(cause) => return Err(LocalEventStoreRejection { store: self, cause }),
        };
        Ok(prepared.commit())
    }

    fn admit_append(&self, request: LocalEventAppend<'_>) -> EventResult<AppendDecision> {
        let LocalEventAppend { event, store_id } = request;
        let selected = StoreId::parse(store_id)?;
        let verified = VerifiedVaultEvent::try_from(SelectedVaultEvent {
            event: event.clone(),
            expected_store_id: &selected,
        })?;
        let event_id = verified.id().clone();
        let bytes = VaultEvent::serialize_event_storage_yaml(event)?;
        let address = LocalEventAddress {
            id: event_id.clone(),
            store: &selected,
        };
        let LocalEventBytes::UnknownEvent = self.stored_copy(address)? else {
            return Ok(AppendDecision::AlreadyPresent(event_id));
        };
        let inserted = EventGraphInsertion::try_from(VerifiedGraphInsert {
            graph: self.load_graph(store_id)?,
            verified,
        })
        .map_err(EventGraphRejection::into_cause)?;
        Ok(match inserted.status {
            EventInsertStatus::Applied => {
                AppendDecision::Applied(LocalEventWrite { event_id, bytes })
            }
            EventInsertStatus::Pending(reason) => AppendDecision::Pending {
                write: LocalEventWrite { event_id, bytes },
                reason,
            },
            EventInsertStatus::Quarantined(reason) => AppendDecision::Rejected {
                id: event_id,
                reason,
            },
            EventInsertStatus::Duplicate => AppendDecision::AlreadyPresent(event_id),
        })
    }
}

impl PreparedLocalAppend {
    fn commit(self) -> LocalEventAppendOutcome {
        let Self { store, decision } = self;
        match decision {
            AppendDecision::AlreadyPresent(event_id) => LocalEventAppendOutcome {
                store,
                event_id,
                status: EventInsertStatus::Duplicate,
            },
            AppendDecision::Rejected { id, reason } => LocalEventAppendOutcome {
                store,
                event_id: id,
                status: EventInsertStatus::Quarantined(reason),
            },
            AppendDecision::Applied(write) => LocalEventAppendOutcome {
                event_id: write.event_id.clone(),
                store: store.put_event(write),
                status: EventInsertStatus::Applied,
            },
            AppendDecision::Pending { write, reason } => LocalEventAppendOutcome {
                event_id: write.event_id.clone(),
                store: store.put_event(write),
                status: EventInsertStatus::Pending(reason),
            },
        }
    }
}
