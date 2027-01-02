//! `CloudKit` request schemas. Optional fields preserve `CloudKit` wire omission.
use super::diagnostics::{CloudKitRequest, ServerError};
use crate::NookError;
use nook_core::{
    AnswerDefect, EventError, EventId, EventStorageText, ICloudRequest, ICloudSharedTarget,
    ICloudViolation, ProtocolViolation, ProviderFailureCause,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::storage::omittable_list::OmittableList;

#[derive(Clone, Copy, Default, Deserialize, Serialize, strum::EnumString)]
#[serde(try_from = "String")]
pub(super) enum RecordKind {
    #[default]
    #[serde(skip)]
    #[strum(disabled)]
    Unspecified,
    NookLogEvent,
}

impl TryFrom<String> for RecordKind {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

/// The event record's published keys, also used for changes and queries.
#[derive(Clone, Copy, Debug, Deserialize, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EventField {
    Location,
    EventId,
    Content,
}

/// `CloudKit` can return additional fields. Keep their distinct names and
/// validate their values just like those of the requested fields.
#[derive(Deserialize, Hash, PartialEq, Eq)]
#[serde(untagged)]
pub(super) enum ReturnedField {
    Event(EventField),
    Extension(String),
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Comparator {
    Equals,
    BeginsWith,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudZone<'a> {
    pub(super) zone_name: &'a str,
    pub(super) owner_record_name: &'a str,
}

impl<'a> From<&'a ICloudSharedTarget> for ICloudZone<'a> {
    fn from(target: &'a ICloudSharedTarget) -> Self {
        Self {
            zone_name: &target.zone_name,
            owner_record_name: &target.owner_record_name,
        }
    }
}

#[derive(Serialize)]
pub(super) struct ZoneRequest<'a, T: Serialize> {
    #[serde(flatten)]
    pub(super) payload: T,
    #[serde(rename = "zoneID")]
    pub(super) zone: ICloudZone<'a>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudRecordReference {
    pub(super) record_name: String,
}
#[derive(Serialize)]
pub(super) struct ICloudLookup {
    pub(super) records: [ICloudRecordReference; 1],
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudQuery {
    pub(super) record_type: RecordKind,
    pub(super) filter_by: Vec<ICloudFilter>,
}
/// One query condition on a queryable string field.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudFilter {
    comparator: Comparator,
    field_name: EventField,
    field_value: ICloudTextField,
}

impl Comparator {
    /// Only the namespace tag is queryable on an event record.
    pub(super) fn on_location(self, location: String) -> ICloudFilter {
        ICloudFilter {
            comparator: self,
            field_name: EventField::Location,
            field_value: ICloudTextField { value: location },
        }
    }
}
/// Force-delete records by name, one request per page of records.
#[derive(Serialize)]
pub(super) struct ICloudDelete {
    pub(super) operations: Vec<ICloudDeleteOperation>,
}
#[derive(Serialize)]
#[serde(tag = "operationType", rename_all = "camelCase")]
pub(super) enum ICloudDeleteOperation {
    ForceDelete { record: ICloudRecordReference },
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudQueryPage {
    pub(super) query: ICloudQuery,
    pub(super) results_limit: u16,
    #[serde(skip_serializing_if = "QueryContinuation::is_first")]
    pub(super) continuation_marker: QueryContinuation,
}
#[derive(Serialize)]
pub(super) struct ICloudCreate<'a> {
    pub(super) operations: [ICloudCreateOperation<'a>; 1],
}
#[derive(Serialize)]
#[serde(tag = "operationType", rename_all = "camelCase")]
pub(super) enum ICloudCreateOperation<'a> {
    Create { record: ICloudCreateRecord<'a> },
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudCreateRecord<'a> {
    pub(super) record_type: RecordKind,
    pub(super) record_name: &'a str,
    pub(super) fields: ICloudEventFields<'a>,
    /// Every event record is a child of the share root, so it joins the share.
    pub(super) parent: ICloudRecordReference,
}
#[derive(Serialize)]
pub(super) struct ICloudEventFields<'a> {
    pub(super) location: ICloudTextField,
    pub(super) event_id: ICloudEventIdentity<'a>,
    pub(super) content: ICloudEventContent<'a>,
}
#[derive(Serialize)]
pub(super) struct ICloudEventIdentity<'a> {
    pub(super) value: &'a EventId,
}
#[derive(Serialize)]
pub(super) struct ICloudEventContent<'a> {
    pub(super) value: EventStorageText<'a>,
}
#[derive(Serialize)]
pub(super) struct ICloudTextField {
    pub(super) value: String,
}

/// A continuation is scoped to one query, including both placement and
/// event listings in a zone without a change feed.
#[derive(Default)]
pub(super) struct QueryPages {
    pub(super) current: QueryContinuation,
    seen: HashSet<String>,
}

impl QueryPages {
    pub(super) fn advance(mut self, marker: String) -> Result<Self, NookError> {
        if marker.trim().is_empty() || !self.seen.insert(marker.clone()) {
            return Err(ICloudRequest::RecordQuery.violation(ICloudViolation::CursorDidNotAdvance));
        }
        self.current = QueryContinuation::Continue(marker);
        Ok(self)
    }
}

#[derive(Clone, Serialize, Default)]
#[serde(untagged)]
pub(super) enum QueryContinuation {
    Continue(String),
    #[default]
    FirstPage,
}
impl QueryContinuation {
    pub(super) fn is_first(&self) -> bool {
        matches!(self, Self::FirstPage)
    }
}
/// Boundary conversion: `CloudKit`'s optional `continuationMarker`, read here as continue or complete.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
pub(super) enum QueryCompletion {
    Continue(String),
    Complete,
}
impl From<Option<String>> for QueryCompletion {
    fn from(marker: Option<String>) -> Self {
        match marker {
            Some(marker) => Self::Continue(marker),
            None => Self::Complete,
        }
    }
}
/// One record field's text, or that the record does not carry the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FieldText {
    Text(String),
    Unset,
}
/// A field object always carries its value.
#[derive(Deserialize)]
pub(super) struct ICloudFieldValue {
    pub(super) value: String,
}
/// Boundary conversion: `CloudKit`'s optional record `fields`, read here as declared or undisclosed.
#[derive(Deserialize)]
#[serde(from = "Option<HashMap<ReturnedField, ICloudFieldValue>>")]
pub(super) enum RecordFields {
    Declared(HashMap<ReturnedField, ICloudFieldValue>),
    Undisclosed,
}
impl From<Option<HashMap<ReturnedField, ICloudFieldValue>>> for RecordFields {
    fn from(fields: Option<HashMap<ReturnedField, ICloudFieldValue>>) -> Self {
        match fields {
            Some(fields) => Self::Declared(fields),
            None => Self::Undisclosed,
        }
    }
}
#[derive(Deserialize)]
pub(super) struct ICloudRecord {
    #[serde(rename = "recordName")]
    pub(super) record_name: String,
    pub(super) fields: RecordFields,
}
/// Some `CloudKit` replies carry a provider error in their JSON envelope.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ICloudQueryResult {
    Refused {
        #[serde(rename = "serverErrorCode")]
        code: ServerError,
    },
    Page(ICloudQueryResponse),
}

/// One page of a `records/query` answer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ICloudQueryResponse {
    pub(super) records: OmittableList<ICloudRecord>,
    pub(super) continuation_marker: QueryCompletion,
}
/// A `records/lookup` or `records/modify` answer: one result per requested
/// record or operation, so `records` is always there.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ICloudRecordsResponse {
    Refused {
        #[serde(rename = "serverErrorCode")]
        code: ServerError,
    },
    Results {
        records: Vec<RecordResult>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum RecordResult {
    Refused {
        #[serde(rename = "serverErrorCode")]
        code: ServerError,
        #[serde(rename = "recordName")]
        name: String,
    },
    Event {
        #[serde(rename = "recordType")]
        kind: RecordKind,
        parent: ICloudRecordReference,
        #[serde(flatten)]
        record: ICloudRecord,
    },
}

impl ICloudRecordsResponse {
    pub(super) fn create_conflict(&self, name: &str) -> bool {
        matches!(self, Self::Results { records }
            if matches!(records.as_slice(), [RecordResult::Refused { code, name: returned }]
                if returned == name && matches!(code,ServerError::Exists | ServerError::AlreadyExists | ServerError::Conflict | ServerError::ServerRecordChanged)))
    }

    pub(super) fn lookup(
        self,
        target: &nook_core::ICloudSharedTarget,
        name: &str,
    ) -> Result<RecordLookup, ProviderFailureCause> {
        match self {
            Self::Refused { code } => {
                return Err(ProviderFailureCause::Protocol(ProtocolViolation::ICloud(
                    code.into(),
                )));
            }
            Self::Results { records } => {
                let mut rows = records.into_iter();
                match (rows.next(), rows.next()) {
                    (None, None) => return Ok(RecordLookup::Missing),
                    (
                        Some(RecordResult::Refused {
                            code: ServerError::NotFound,
                            name: returned,
                        }),
                        None,
                    ) if returned == name => return Ok(RecordLookup::Missing),
                    (Some(RecordResult::Refused { code, .. }), None) => {
                        return Err(ProviderFailureCause::Protocol(ProtocolViolation::ICloud(
                            code.into(),
                        )));
                    }
                    (
                        Some(RecordResult::Event {
                            kind,
                            parent,
                            record,
                        }),
                        None,
                    ) if matches!(kind, RecordKind::NookLogEvent)
                        && parent.record_name == target.root_record_name
                        && record.record_name == name =>
                    {
                        return Ok(RecordLookup::Loaded(record));
                    }
                    _ => {}
                }
            }
        }
        Err(ProviderFailureCause::MalformedAnswer(
            AnswerDefect::UnexpectedShape,
        ))
    }
}
pub(super) enum RecordLookup {
    Missing,
    Loaded(ICloudRecord),
}
#[derive(Debug)]
pub(super) enum EventIdentity {
    Missing,
    Invalid(EventError),
    Declared(EventId),
    /// Listings and change feeds accept the parsed ID. An addressed read
    /// or write acknowledgement requires the original canonical spelling.
    Padded(EventId),
}

impl From<FieldText> for EventIdentity {
    fn from(field: FieldText) -> Self {
        let FieldText::Text(raw) = field else {
            return Self::Missing;
        };
        match EventId::parse(&raw) {
            Ok(id) if raw.trim() == raw => Self::Declared(id),
            Ok(id) => Self::Padded(id),
            Err(source) => Self::Invalid(source),
        }
    }
}

impl ICloudRecord {
    pub(super) fn content(&self) -> FieldText {
        self.field(EventField::Content)
    }
    fn field(&self, name: EventField) -> FieldText {
        match &self.fields {
            RecordFields::Undisclosed => FieldText::Unset,
            RecordFields::Declared(fields) => match fields.get(&ReturnedField::Event(name)) {
                Some(field) => FieldText::Text(field.value.clone()),
                None => FieldText::Unset,
            },
        }
    }
    pub(super) fn event_id(&self) -> EventIdentity {
        self.field(EventField::EventId).into()
    }
    pub(super) fn location(&self) -> FieldText {
        self.field(EventField::Location)
    }
}
