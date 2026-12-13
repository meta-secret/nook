//! One exact local copy for comparison with a provider observation.
//! The row is not proof of graph admission or remote membership.
use super::{
    EventDbEventKey, EventDbStoreGet, NookDatabase, NookError, STORE_EVENTS, StoredStringRecord,
};
use crate::storage::keyring_log::KeyringEventKey;
use nook_core::{EventId, EventLogLocation, LocalEventBytes};

impl NookDatabase {
    pub(crate) async fn local_event_bytes(
        location: &EventLogLocation,
        event_id: &EventId,
    ) -> Result<LocalEventBytes, NookError> {
        let key = match location {
            EventLogLocation::Vault(store) => Self::event_key(EventDbEventKey {
                store_id: store.as_str(),
                event_id: event_id.as_str(),
            }),
            EventLogLocation::Keyring(keyring_id) => Self::keyring_event_key(KeyringEventKey {
                keyring_id,
                event_id: event_id.as_str(),
            }),
        };
        match Self::store_get(EventDbStoreGet {
            store_name: STORE_EVENTS,
            key: &key,
        })
        .await?
        {
            StoredStringRecord::MissingKey => Ok(LocalEventBytes::UnknownEvent),
            StoredStringRecord::Stored(text) => {
                Ok(LocalEventBytes::Stored(text.into_bytes().into()))
            }
        }
    }
}
