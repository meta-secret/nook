//! One exact local copy for comparison with a provider observation.
//! The row is not proof of graph admission or remote membership.
use super::{EventDbEventKey, NookDatabase, NookError, StoredStringRecord, VaultEventRow};
use crate::storage::keyring_log::{KeyringEventKey, KeyringEventRow};
use nook_core::{EventId, EventLogLocation, LocalEventBytes};

impl NookDatabase {
    pub(crate) async fn local_event_bytes(
        location: &EventLogLocation,
        event_id: &EventId,
    ) -> Result<LocalEventBytes, NookError> {
        let record = match location {
            EventLogLocation::Vault(store) => {
                VaultEventRow::from(EventDbEventKey {
                    store_id: store.as_str(),
                    event_id: event_id.as_str(),
                })
                .read()
                .await?
            }
            EventLogLocation::Keyring(keyring_id) => {
                KeyringEventRow::from(KeyringEventKey {
                    keyring_id,
                    event_id: event_id.as_str(),
                })
                .read()
                .await?
            }
        };
        match record {
            StoredStringRecord::MissingKey => Ok(LocalEventBytes::UnknownEvent),
            StoredStringRecord::Stored(text) => {
                Ok(LocalEventBytes::Stored(text.into_bytes().into()))
            }
        }
    }
}
