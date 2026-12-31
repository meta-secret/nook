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

/// Only matched, storage-ready bytes can enter causal graph admission.
pub(super) struct CheckedEventAppend<'a> {
    event: &'a VaultEvent,
    document: EventStorageDocument,
}

impl<'a> TryFrom<EventAppend<'a>> for CheckedEventAppend<'a> {
    type Error = NookError;

    fn try_from(request: EventAppend<'a>) -> Result<Self, Self::Error> {
        if NookDatabase::checked_vault_event(&request.bytes)? != *request.event {
            return Err(NookError::Serialization(
                "Stored bytes do not match the admitted event".to_owned(),
            ));
        }
        let document = EventStorageDocument::try_from(request.bytes)
            .map_err(|error| NookError::Serialization(error.to_string()))?;
        Ok(Self {
            event: request.event,
            document,
        })
    }
}

impl CheckedEventAppend<'_> {
    pub(super) fn event(&self) -> &VaultEvent {
        self.event
    }

    pub(super) fn bind(self, event_id: EventId) -> super::AdmittedEventRow {
        super::AdmittedEventRow {
            event_id,
            document: self.document,
        }
    }
}

pub(super) struct EpochPairDocuments<'a> {
    trigger: CheckedEventAppend<'a>,
    checkpoint: CheckedEventAppend<'a>,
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
    documents: EpochPairDocuments<'a>,
    trigger_id: EventId,
    checkpoint_id: EventId,
}

impl<'a> TryFrom<EpochPairDocuments<'a>> for CheckedEpochPair<'a> {
    type Error = NookError;

    fn try_from(documents: EpochPairDocuments<'a>) -> Result<Self, Self::Error> {
        let trigger = documents.trigger.event();
        let checkpoint = documents.checkpoint.event();
        let trigger_id = trigger.id()?;
        let checkpoint_id = checkpoint.id()?;
        if checkpoint.body.parents.as_slice() != slice::from_ref(&trigger_id)
            || checkpoint.body.key_epoch != trigger_id
            || !matches!(
                trigger.body.operations.as_slice(),
                [VaultOperation::DeviceRevoked { .. }]
            )
            || !matches!(
                checkpoint.body.operations.as_slice(),
                [VaultOperation::EpochCheckpoint { .. }]
            )
        {
            return Err(NookError::Database(
                "Security epoch checkpoint does not directly commit its trigger.".to_owned(),
            ));
        }
        Ok(Self {
            documents,
            trigger_id,
            checkpoint_id,
        })
    }
}

impl CheckedEpochPair<'_> {
    pub(super) fn trigger(&self) -> (&EventId, &VaultEvent) {
        (&self.trigger_id, self.documents.trigger.event())
    }
    pub(super) fn checkpoint(&self) -> (&EventId, &VaultEvent) {
        (&self.checkpoint_id, self.documents.checkpoint.event())
    }

    pub(super) fn bind(self) -> super::AdmittedEventRows {
        super::AdmittedEventRows::EpochPair([
            self.documents.trigger.bind(self.trigger_id),
            self.documents.checkpoint.bind(self.checkpoint_id),
        ])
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
