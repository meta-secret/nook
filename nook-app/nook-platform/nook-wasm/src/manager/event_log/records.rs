//! Serializable records exchanged by the event-log manager.

use nook_core::{EventId, VaultEvent};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, tsify::Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEventLogRecord {
    pub event_id: String,
    pub event: VaultEvent,
}

#[derive(Debug, Clone, Deserialize, Serialize, tsify::Tsify)]
#[tsify(hashmap_as_object)]
#[serde(rename_all = "camelCase")]
pub struct EventLogStorageRecord {
    pub event_id: String,
    pub event: VaultEvent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::manager) struct ExtensionEventLogImportStatus {
    pub vault_store_id: String,
    pub event_count: usize,
    pub heads: Vec<EventId>,
    pub access_granted: bool,
}
