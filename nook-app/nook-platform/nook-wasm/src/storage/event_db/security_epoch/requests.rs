use crate::{NookDatabase, NookError};
use nook_core::{EventGraph, EventId, EventLookup, VaultEvent};

/// One admitted event and its exact serialized storage bytes.
#[derive(Clone, Copy)]
pub(crate) struct EventAppend<'a> {
    pub(crate) event: &'a VaultEvent,
    pub(crate) bytes: &'a [u8],
}

/// Atomic trigger and checkpoint append for one security-epoch transition.
#[derive(Clone, Copy)]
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
    document: &'a str,
}

impl<'a> TryFrom<EventAppend<'a>> for CheckedEventAppend<'a> {
    type Error = NookError;

    fn try_from(request: EventAppend<'a>) -> Result<Self, Self::Error> {
        if NookDatabase::checked_vault_event(request.bytes)? != *request.event {
            return Err(NookError::Serialization(
                "Stored bytes do not match the admitted event".to_owned(),
            ));
        }
        let document = str::from_utf8(request.bytes)
            .map_err(|error| NookError::Serialization(error.to_string()))?;
        Ok(Self {
            event: request.event,
            document,
        })
    }
}

impl<'a> CheckedEventAppend<'a> {
    pub(super) fn event(&self) -> &VaultEvent {
        self.event
    }

    pub(super) fn bind(self, event_id: EventId) -> super::AdmittedEventRow<'a> {
        super::AdmittedEventRow {
            event_id,
            document: self.document,
        }
    }
}

pub(super) struct CheckedEpochPair<'a> {
    trigger: CheckedEventAppend<'a>,
    checkpoint: CheckedEventAppend<'a>,
}

impl<'a> TryFrom<EpochPairAppend<'a>> for CheckedEpochPair<'a> {
    type Error = NookError;

    fn try_from(request: EpochPairAppend<'a>) -> Result<Self, Self::Error> {
        Ok(Self {
            trigger: request.trigger.try_into()?,
            checkpoint: request.checkpoint.try_into()?,
        })
    }
}

impl<'a> CheckedEpochPair<'a> {
    pub(super) fn trigger(&self) -> &VaultEvent {
        self.trigger.event()
    }

    pub(super) fn checkpoint(&self) -> &VaultEvent {
        self.checkpoint.event()
    }

    pub(super) fn bind(self, ids: super::EpochEventIds) -> super::AdmittedEventRows<'a> {
        super::AdmittedEventRows::EpochPair([
            self.trigger.bind(ids.trigger),
            self.checkpoint.bind(ids.checkpoint),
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
