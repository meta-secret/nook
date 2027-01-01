//! `IndexedDB` persistence for replicated keyring control events.
//!
//! Keyring events share the `events` object store with vault events under
//! their own key prefix, so no browser schema upgrade is required. Each write
//! commits the event rows and the keyring's index in one transaction.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::BTreeSet;

use nook_core::{
    AppKey, EventId, EventStorageBytes, FreshKeyringNaming, KeyringControlLog, KeyringEvent,
    KeyringId, LocalKeyringLog, PublicKeyringLabel,
};
use rexie::TransactionMode;

use super::event_db::EventDbStoreGet;
use crate::{NookDatabase, NookError, StoredStringRecord};

pub(super) const STORE_EVENTS: &str = "events";

pub(crate) enum KeyringLogOrigin<'a> {
    Unnamed,
    ExplicitName {
        app_key: &'a AppKey,
        label: &'a PublicKeyringLabel,
    },
}

enum KeyringLogAdmission<'a> {
    Append,
    Create(KeyringLogOrigin<'a>),
}

struct KeyringLogPersistence<'a> {
    write: KeyringLogWrite<'a>,
    admission: KeyringLogAdmission<'a>,
}

pub(crate) struct KeyringLogCreationWrite<'a> {
    pub(crate) write: KeyringLogWrite<'a>,
    pub(crate) origin: KeyringLogOrigin<'a>,
}

pub(super) struct KeyringLogRead<'a> {
    pub(super) store: &'a rexie::Store,
    pub(super) keyring_id: &'a KeyringId,
}

/// Named values required by `NookDatabase::save_keyring_events`.
pub(crate) struct KeyringLogWrite<'a> {
    pub(crate) keyring_id: &'a KeyringId,
    pub(crate) events: &'a [(EventId, EventStorageBytes)],
}

/// An event row in one local keyring.
#[derive(Clone, Copy)]
pub(super) struct KeyringEventKey<'a> {
    pub(super) keyring_id: &'a KeyringId,
    pub(super) event_id: &'a str,
}

pub(super) struct KeyringEventRow<'a> {
    key: String,
    event_id: &'a str,
}

impl<'a> From<KeyringEventKey<'a>> for KeyringEventRow<'a> {
    fn from(request: KeyringEventKey<'a>) -> Self {
        let KeyringEventKey {
            keyring_id,
            event_id,
        } = request;
        Self {
            key: format!("identity_event:{keyring_id}:{event_id}"),
            event_id,
        }
    }
}

struct KeyringRowWrite<'a> {
    store: &'a rexie::Store,
    text: &'a str,
}

impl KeyringEventRow<'_> {
    pub(super) async fn read(&self) -> Result<StoredStringRecord, NookError> {
        NookDatabase::store_get(EventDbStoreGet {
            store_name: STORE_EVENTS,
            key: &self.key,
        })
        .await
    }

    async fn load_indexed(self, store: &rexie::Store) -> Result<EventStorageBytes, NookError> {
        let raw_id = self.event_id;
        let value = store
            .get(
                serde_wasm_bindgen::to_value(&self.key)
                    .map_err(|error| NookDatabase::key_error(&error))?,
            )
            .await
            .map_err(|error| NookError::IndexedDb(format!("Keyring event read error: {error:?}")))?
            .filter(|value| !value.is_undefined() && !value.is_null())
            .ok_or_else(|| {
                NookError::IndexedDb(format!("Keyring index references missing event {raw_id}."))
            })?;
        let text: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
            NookError::IndexedDb(format!("Keyring event decode error: {error:?}"))
        })?;

        Ok(EventStorageBytes::from(text.into_bytes()))
    }

    async fn persist(self, write: KeyringRowWrite<'_>) -> Result<(), NookError> {
        let KeyringRowWrite { store, text } = write;
        let value = serde_wasm_bindgen::to_value(text).map_err(|error| {
            NookError::IndexedDb(format!("Keyring event value error: {error:?}"))
        })?;
        store
            .put(
                &value,
                Some(
                    &serde_wasm_bindgen::to_value(&self.key)
                        .map_err(|error| NookDatabase::key_error(&error))?,
                ),
            )
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring event write error: {error:?}"))
            })?;

        Ok(())
    }
}

impl NookDatabase {
    fn keyring_event_index_key(keyring_id: &KeyringId) -> String {
        format!("identity_event_index:{keyring_id}")
    }

    fn key_error(error: &serde_wasm_bindgen::Error) -> NookError {
        NookError::IndexedDb(format!("Keyring log key error: {error:?}"))
    }

    pub(super) async fn read_keyring_index(
        store: &rexie::Store,
        keyring_id: &KeyringId,
    ) -> Result<Vec<String>, NookError> {
        let value = store
            .get(
                serde_wasm_bindgen::to_value(&Self::keyring_event_index_key(keyring_id))
                    .map_err(|error| Self::key_error(&error))?,
            )
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring index read error: {error:?}"))
            })?;
        match value.filter(|value| !value.is_undefined() && !value.is_null()) {
            None => Ok(Vec::new()),
            Some(value) => {
                let json: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
                    NookError::IndexedDb(format!("Keyring index decode error: {error:?}"))
                })?;
                serde_json::from_str(&json)
                    .map_err(|error| NookError::Serialization(error.to_string()))
            }
        }
    }

    /// Load and validate every stored keyring event. A malformed or foreign
    /// row fails the load instead of being skipped.
    pub(crate) async fn load_keyring_log(
        keyring_id: &KeyringId,
    ) -> Result<KeyringControlLog, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&[STORE_EVENTS], TransactionMode::ReadOnly)
            .map_err(|error| NookError::IndexedDb(format!("Transaction error: {error:?}")))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|error| NookError::IndexedDb(format!("Store error: {error:?}")))?;
        let log = Self::load_keyring_log_from_store(KeyringLogRead {
            store: &store,
            keyring_id,
        })
        .await?;
        transaction
            .done()
            .await
            .map_err(|error| NookError::IndexedDb(format!("Transaction done error: {error:?}")))?;
        Ok(log)
    }

    pub(super) async fn load_keyring_log_from_store(
        request: KeyringLogRead<'_>,
    ) -> Result<KeyringControlLog, NookError> {
        let KeyringLogRead { store, keyring_id } = request;
        let mut stored = Vec::new();
        for raw_id in Self::read_keyring_index(store, keyring_id).await? {
            let row = KeyringEventRow::from(KeyringEventKey {
                keyring_id,
                event_id: &raw_id,
            });
            stored.push(row.load_indexed(store).await?);
        }
        KeyringControlLog::from(keyring_id.clone())
            .union_storage_bytes(&stored)
            .map_err(|rejection| NookError::from(rejection.cause))
    }

    /// Persist keyring events and extend the keyring index atomically.
    pub(crate) async fn save_keyring_events(write: KeyringLogWrite<'_>) -> Result<(), NookError> {
        Self::persist_keyring_events(KeyringLogPersistence {
            write,
            admission: KeyringLogAdmission::Append,
        })
        .await
    }

    /// Found a log only while its index is empty, in the same transaction
    /// as the genesis writes.
    pub(crate) async fn create_keyring_events(
        request: KeyringLogCreationWrite<'_>,
    ) -> Result<(), NookError> {
        Self::persist_keyring_events(KeyringLogPersistence {
            write: request.write,
            admission: KeyringLogAdmission::Create(request.origin),
        })
        .await
    }

    async fn persist_keyring_events(request: KeyringLogPersistence<'_>) -> Result<(), NookError> {
        let KeyringLogPersistence { write, admission } = request;
        let KeyringLogWrite { keyring_id, events } = write;
        if events.is_empty() {
            return Ok(());
        }
        let rexie = NookDatabase::open_nook_database().await?;
        let stores: &[&str] = match &admission {
            KeyringLogAdmission::Append => &[STORE_EVENTS],
            KeyringLogAdmission::Create(_) => &[STORE_EVENTS, "vault"],
        };
        let transaction = rexie
            .transaction(stores, TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Transaction error: {error:?}")))?;
        let store = transaction
            .store(STORE_EVENTS)
            .map_err(|error| NookError::IndexedDb(format!("Store error: {error:?}")))?;
        if let KeyringLogAdmission::Create(origin) = admission {
            if !Self::read_keyring_index(&store, keyring_id)
                .await?
                .is_empty()
            {
                return Err(NookError::Database(
                    "This keyring already has a control log.".to_owned(),
                ));
            }
            let vault = transaction.store("vault").map_err(|error| {
                NookError::IndexedDb(format!("Keyring directory store error: {error:?}"))
            })?;
            let directory = Self::load_directory_for_write(&vault).await?;
            if directory
                .keyrings()
                .iter()
                .any(|record| matches!(record.reservations(), nook_auth2::JoinReservations::Pending(reserved) if reserved == keyring_id))
            {
                return Err(NookError::Database(
                    "The applicant key is reserved for a pending join.".to_owned(),
                ));
            }
            if let KeyringLogOrigin::ExplicitName { app_key, label } = origin {
                let fresh_id = directory.fresh_keyring_for_naming(&FreshKeyringNaming {
                    app_key,
                    label: label.as_str(),
                    local_log: LocalKeyringLog::Empty,
                })?;
                if fresh_id != keyring_id {
                    return Err(NookError::Database(
                        "The fresh keyring changed while it was being named.".to_owned(),
                    ));
                }
            }
        }
        Self::put_keyring_events(&store, write).await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| NookError::IndexedDb(format!("Transaction done error: {error:?}")))?;
        Ok(())
    }

    /// Write keyring events and extend the keyring index inside the
    /// caller's transaction on the events store.
    pub(crate) async fn put_keyring_events(
        store: &rexie::Store,
        request: KeyringLogWrite<'_>,
    ) -> Result<(), NookError> {
        let KeyringLogWrite { keyring_id, events } = request;
        for (_, bytes) in events {
            KeyringEvent::parse_storage_bytes(bytes)?.validate_encrypted_payloads()?;
        }
        let mut index = Self::read_keyring_index(store, keyring_id)
            .await?
            .into_iter()
            .collect::<BTreeSet<_>>();
        for (event_id, bytes) in events {
            let text = str::from_utf8(bytes.as_ref()).map_err(|error| {
                NookError::Serialization(format!("Keyring event bytes are not UTF-8: {error}"))
            })?;
            let row = KeyringEventRow::from(KeyringEventKey {
                keyring_id,
                event_id: event_id.as_str(),
            });
            row.persist(KeyringRowWrite { store, text }).await?;
            index.insert(event_id.as_str().to_owned());
        }
        let index_json = serde_json::to_string(&index.into_iter().collect::<Vec<_>>())
            .map_err(|error| NookError::Serialization(error.to_string()))?;
        let index_value = serde_wasm_bindgen::to_value(&index_json).map_err(|error| {
            NookError::IndexedDb(format!("Keyring index value error: {error:?}"))
        })?;
        store
            .put(
                &index_value,
                Some(
                    &serde_wasm_bindgen::to_value(&Self::keyring_event_index_key(keyring_id))
                        .map_err(|error| Self::key_error(&error))?,
                ),
            )
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring index write error: {error:?}"))
            })?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::{
        AppKey, EventLogLocation, IsoTimestamp, KeyringControlState, KeyringEvent,
        KeyringEventSigning, KeyringGenesisRequest, KeyringMemberKeys, LocalEventBytes,
        MemberLabel, SigningIdentity,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn keyring_events_round_trip_through_indexed_db() -> anyhow::Result<()> {
        let keyring_id = KeyringId::generate()?;
        let app = AppKey::generate()?;
        let (signer, _) = SigningIdentity::generate()?;
        let at = IsoTimestamp::from_trusted("2026-10-12T00:00:00Z".to_owned());
        let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &keyring_id,
            founder: KeyringMemberKeys {
                app_id: app.app_id().clone(),
                encryption_public_key: app.public_key(),
                signing_public_key: (&signer).into(),
                label: MemberLabel::from("Laptop".to_owned()),
            },
            signing: KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            },
        })?;
        let event_id = genesis.id()?;
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id: &keyring_id,
            events: &[(event_id.clone(), genesis.serialize_storage_yaml()?)],
        })
        .await?;
        assert_eq!(
            NookDatabase::local_event_bytes(
                &EventLogLocation::Keyring(keyring_id.clone()),
                &event_id
            )
            .await?,
            LocalEventBytes::Stored(genesis.serialize_storage_yaml()?)
        );
        assert_eq!(
            NookDatabase::local_event_bytes(
                &EventLogLocation::Keyring(KeyringId::generate()?),
                &event_id
            )
            .await?,
            LocalEventBytes::UnknownEvent
        );
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        assert!(log.contains(&event_id));
        assert_eq!(KeyringControlState::project(&log)?.members.len(), 1);

        let empty = NookDatabase::load_keyring_log(&KeyringId::generate()?).await?;
        assert!(empty.is_empty());
        Ok(())
    }
}
