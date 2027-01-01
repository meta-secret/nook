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

impl From<EventLogStorageRecord> for ExternalEventLogRecord {
    fn from(record: EventLogStorageRecord) -> Self {
        Self {
            event_id: record.event_id,
            event: record.event,
        }
    }
}

pub(in crate::manager) enum ExtensionEventLogImportStatus {
    Granted {
        vault_store_id: nook_core::StoreId,
        event_count: usize,
        heads: Vec<EventId>,
    },
    Denied {
        vault_store_id: nook_core::StoreId,
        event_count: usize,
    },
}

impl TryFrom<&ExtensionEventLogImportStatus> for nook_companion_core::ExtensionEventLogProjection {
    type Error = crate::NookError;

    fn try_from(status: &ExtensionEventLogImportStatus) -> Result<Self, Self::Error> {
        let (vault_store_id, event_count, heads, access_granted) = match status {
            ExtensionEventLogImportStatus::Granted {
                vault_store_id,
                event_count,
                heads,
            } => (vault_store_id, event_count, heads.clone(), true),
            ExtensionEventLogImportStatus::Denied {
                vault_store_id,
                event_count,
            } => (vault_store_id, event_count, Vec::new(), false),
        };
        Ok(Self {
            vault_store_id: vault_store_id.clone(),
            event_count: u32::try_from(*event_count)
                .map_err(|_| {
                    crate::NookError::invariant("imported event count exceeds the browser contract")
                })?
                .into(),
            heads,
            access_granted,
        })
    }
}
