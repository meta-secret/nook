use super::{AdmittedEventRow, AdmittedEventRows};
use crate::storage::StorageError;
use crate::{NookDatabase, NookError};
use nook_core::{
    EventGraph, EventId, EventLookup, EventStorageBytes, EventStorageDocument, VaultEvent,
    VaultOperation,
};
use std::slice;

/// An event proposal and its exact serialized storage bytes.
pub(crate) struct EventAppend<'a> {
    pub(crate) event: &'a VaultEvent,
    pub(crate) bytes: EventStorageBytes,
}

/// Atomic trigger and checkpoint append for one security-epoch transition.
pub(crate) struct EpochPairAppend<'a> {
    pub(crate) trigger: EventAppend<'a>,
    pub(crate) checkpoint: EventAppend<'a>,
}

/// Immutable remote event bytes admitted as one union operation.
#[derive(Clone, Copy)]
pub(crate) struct RemoteEventUnion<'a> {
    pub(crate) events: &'a [(EventId, Vec<u8>)],
}

/// Match both supplied values before opening the write transaction.
pub(super) struct MatchedEventDocument<'a> {
    event: &'a VaultEvent,
    document: EventStorageDocument,
}

impl<'a> TryFrom<EventAppend<'a>> for MatchedEventDocument<'a> {
    type Error = NookError;

    fn try_from(request: EventAppend<'a>) -> Result<Self, Self::Error> {
        if NookDatabase::checked_vault_event(&request.bytes)? != *request.event {
            return Err(NookError::Serialization(
                "Stored bytes do not match the admitted event".to_owned(),
            ));
        }
        let document =
            EventStorageDocument::try_from(request.bytes).map_err(StorageError::EventText)?;
        Ok(Self {
            event: request.event,
            document,
        })
    }
}

impl MatchedEventDocument<'_> {
    pub(super) fn event(&self) -> &VaultEvent {
        self.event
    }
}

/// Derive the row ID only after loading the live graph. It cannot be replaced
/// when a validated graph publishes the original storage document.
pub(super) struct CheckedEventAppend<'a> {
    matched: MatchedEventDocument<'a>,
    event_id: EventId,
}

impl<'a> TryFrom<MatchedEventDocument<'a>> for CheckedEventAppend<'a> {
    type Error = NookError;

    fn try_from(matched: MatchedEventDocument<'a>) -> Result<Self, Self::Error> {
        let event_id = matched.event.id()?;
        Ok(Self { matched, event_id })
    }
}

impl CheckedEventAppend<'_> {
    pub(super) fn event(&self) -> &VaultEvent {
        self.matched.event
    }

    pub(super) fn event_id(&self) -> &EventId {
        &self.event_id
    }
}

impl From<CheckedEventAppend<'_>> for AdmittedEventRow {
    fn from(request: CheckedEventAppend<'_>) -> Self {
        Self {
            event_id: request.event_id,
            document: request.matched.document,
        }
    }
}

pub(super) struct EpochPairDocuments<'a> {
    trigger: MatchedEventDocument<'a>,
    checkpoint: MatchedEventDocument<'a>,
}

impl<'a> TryFrom<EpochPairAppend<'a>> for EpochPairDocuments<'a> {
    type Error = NookError;

    fn try_from(request: EpochPairAppend<'a>) -> Result<Self, Self::Error> {
        Ok(Self {
            trigger: request.trigger.try_into()?,
            checkpoint: request.checkpoint.try_into()?,
        })
    }
}

/// Both bytes have been checked, and the only admissible transition is a
/// single revocation directly followed by a single checkpoint for its epoch.
pub(super) struct CheckedEpochPair<'a> {
    trigger: CheckedEventAppend<'a>,
    checkpoint: CheckedEventAppend<'a>,
}

impl<'a> TryFrom<EpochPairDocuments<'a>> for CheckedEpochPair<'a> {
    type Error = NookError;

    fn try_from(documents: EpochPairDocuments<'a>) -> Result<Self, Self::Error> {
        let trigger = CheckedEventAppend::try_from(documents.trigger)?;
        let checkpoint = CheckedEventAppend::try_from(documents.checkpoint)?;
        let body = &checkpoint.event().body;
        if body.parents.as_slice() != slice::from_ref(trigger.event_id())
            || &body.key_epoch != trigger.event_id()
            || !matches!(
                trigger.event().body.operations.as_slice(),
                [VaultOperation::DeviceRevoked { .. }]
            )
            || !matches!(
                body.operations.as_slice(),
                [VaultOperation::EpochCheckpoint { .. }]
            )
        {
            return Err(NookError::Database(
                "Security epoch checkpoint does not directly commit its trigger.".to_owned(),
            ));
        }
        Ok(Self {
            trigger,
            checkpoint,
        })
    }
}

impl CheckedEpochPair<'_> {
    pub(super) fn trigger(&self) -> &CheckedEventAppend<'_> {
        &self.trigger
    }
    pub(super) fn checkpoint(&self) -> &CheckedEventAppend<'_> {
        &self.checkpoint
    }
}

impl From<CheckedEpochPair<'_>> for AdmittedEventRows {
    fn from(request: CheckedEpochPair<'_>) -> Self {
        Self::EpochPair([request.trigger.into(), request.checkpoint.into()])
    }
}
impl RemoteEventUnion<'_> {
    pub(super) fn validate_imported(
        graph: &EventGraph,
        imported: &[EventId],
    ) -> Result<(), NookError> {
        for event_id in imported {
            let EventLookup::Recorded(event) = graph.get(event_id) else {
                return Err(NookError::invariant("Missing admitted event"));
            };
            event.validate_encrypted_payloads()?;
        }
        Ok(())
    }
}
