//! Admission of individual custom-zone changes. Only records in the
//! requested log need a matching parent and a verified signed envelope.

use super::super::diagnostics::CloudKitRequest;
use super::super::wire::{
    EventIdentity, FieldText, ICloudRecord, ICloudRecordReference, RecordKind,
};
use super::{ICloudEventStore, RecordName};
use crate::NookError;
use crate::storage::provider_request::{InventoryError, ProviderRequestExt, ResponseError};
use nook_core::{
    AnswerDefect, CloudKitLocation, EventId, EventLogLocation, ICloudRequest, ICloudSharedTarget,
    ICloudViolation, KeyringEvent, PlacedNamespace, VaultEvent,
};
use serde::Deserialize;

const SHARE_ROOT_LOCATION: &str = "share-root";

#[derive(Deserialize)]
pub(super) struct ChangedRecord {
    #[serde(rename = "recordType", default)]
    kind: RecordKind,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    parent: RecordParent,
    #[serde(flatten)]
    record: ICloudRecord,
}

#[derive(Default, Deserialize)]
#[serde(from = "ICloudRecordReference")]
enum RecordParent {
    Named(ICloudRecordReference),
    #[serde(skip)]
    #[default]
    Missing,
}

impl From<ICloudRecordReference> for RecordParent {
    fn from(value: ICloudRecordReference) -> Self {
        Self::Named(value)
    }
}

#[derive(Clone, Copy)]
pub(super) struct RecordTarget<'a> {
    pub(super) share: &'a ICloudSharedTarget,
    pub(super) location: &'a EventLogLocation,
}

pub(super) enum RecordChange {
    Removed(RecordName),
    ShareRoot,
    OtherLog,
    Event {
        placed: PlacedNamespace,
        name: RecordName,
        id: EventId,
    },
}

impl ChangedRecord {
    pub(super) fn admit(self, target: RecordTarget<'_>) -> Result<RecordChange, NookError> {
        let record = self.record;
        let root = &target.share.root_record_name;
        match self.kind {
            _ if self.deleted && &record.record_name == root => {
                return Err(NookError::CloudInventoryConflict);
            }
            _ if self.deleted => return Ok(RecordChange::Removed(RecordName(record.record_name))),
            RecordKind::Unspecified => {
                return Err(ICloudRequest::ChangesFetch.malformed(AnswerDefect::UnexpectedShape));
            }
            RecordKind::NookLogEvent => {}
        }
        let FieldText::Text(location) = record.location() else {
            return Err(ICloudRequest::ChangesFetch.malformed(AnswerDefect::UnexpectedShape));
        };
        // The SDK creates one NookLogEvent as the share root. It is
        // deliberately outside all event logs and has no event id.
        match location.as_str() {
            SHARE_ROOT_LOCATION
                if &record.record_name == root
                    && matches!(record.event_id(), EventIdentity::Missing) =>
            {
                return Ok(RecordChange::ShareRoot);
            }
            _ if &record.record_name == root => return Err(NookError::CloudInventoryConflict),
            _ => {}
        }
        let CloudKitLocation::Namespace(placed) = CloudKitLocation::try_from(location.as_str())
            .map_err(|source| ICloudRequest::ChangesFetch.response_error(source))?
        else {
            return Err(
                ICloudRequest::ChangesFetch.violation(ICloudViolation::EventLocationMismatch)
            );
        };
        let id = match record.event_id() {
            EventIdentity::Declared(id) | EventIdentity::Padded(id) => id,
            EventIdentity::Missing => {
                return Err(ICloudRequest::ChangesFetch.malformed(AnswerDefect::UnexpectedShape));
            }
            EventIdentity::Invalid(source) => {
                return Err(
                    ICloudRequest::ChangesFetch.response_error(ResponseError::Identity(source))
                );
            }
        };
        match self.parent {
            _ if record.record_name
                != ICloudEventStore::icloud_event_record_name(&location, &id) =>
            {
                Err(ICloudRequest::ChangesFetch.violation(ICloudViolation::RecordNameMismatch))
            }
            _ if placed.location() != target.location => Ok(RecordChange::OtherLog),
            RecordParent::Named(parent) if &parent.record_name == root => {
                EventPlacement { placed, id }.verify(record)
            }
            RecordParent::Named(_) | RecordParent::Missing => {
                Err(NookError::CloudInventoryConflict)
            }
        }
    }
}

struct EventPlacement {
    placed: PlacedNamespace,
    id: EventId,
}

impl EventPlacement {
    /// An id excludes the signature. Verify the full signed envelope even
    /// after expiry or restart when the new feed repeats a known id.
    fn verify(self, record: ICloudRecord) -> Result<RecordChange, NookError> {
        let FieldText::Text(content) = record.content() else {
            return Err(NookError::CloudInventoryConflict);
        };
        let bytes = content.into_bytes().into();
        let signed_id = match self.placed.location() {
            EventLogLocation::Keyring(keyring) => {
                KeyringEvent::parse_provider_bytes(&bytes, keyring).and_then(|event| event.id())
            }
            EventLogLocation::Vault(store) => VaultEvent::parse_remote_event_storage_bytes(&bytes)
                .and_then(|event| event.validate_envelope(store)),
        }
        .map_err(InventoryError::Event)?;
        match signed_id {
            id if id == self.id => Ok(RecordChange::Event {
                placed: self.placed,
                name: RecordName(record.record_name),
                id: self.id,
            }),
            _ => Err(NookError::CloudInventoryConflict),
        }
    }
}
