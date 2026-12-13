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

impl EventAppend<'_> {
    pub(super) fn validate_storage(&self) -> Result<(), NookError> {
        if NookDatabase::checked_vault_event(self.bytes)? != *self.event {
            return Err(NookError::Serialization(
                "Stored bytes do not match the admitted event".to_owned(),
            ));
        }
        Ok(())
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
