//! Versioned persistence for independently protected local keyring keys.

use crate::KeyringDbWriteKeyringDirectory;
use crate::storage::indexed_db::StoredStringRecord;
use crate::storage::keyring::PreviousLocalSelection;
use crate::storage::keyring::StoredKeyringProtection;
use crate::storage::keyring_log::{KeyringLogWrite, STORE_EVENTS};
use nook_auth2::LocalKeyStoreVersions;
use nook_core::LocalKeyProtection;

use crate::NookDatabase;
use crate::NookError;
use nook_core::DeviceSigningPublicKey;
use nook_core::{KeyringSelection, LocalKeyStore, MultiDeviceError, VaultGenerationValue};
use rexie::TransactionMode;

mod approved_join;
pub(crate) use approved_join::ApprovedKeyringJoin;
mod protection;
mod signing;

use protection::KeyringTransitionAdmission;
pub(crate) use protection::ProtectedKeyringPublication;

pub(crate) use signing::{LocalKeyringSigner, MemberSigner};

pub(crate) const LOCAL_KEY_STORE_KEY: &str = "local_identity_keyring_v1";

pub(crate) struct ProtectedLocalKeyringSave {
    pub(crate) keyring: nook_core::Keyring,
    pub(crate) signing_public_key: DeviceSigningPublicKey,
}

/// Named values required by `NookDatabase::key_store_read_string`.
pub(crate) struct LocalKeyStoreDbReadString<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) key: &'a str,
    pub(crate) context: &'a str,
}

/// Named values required by `NookDatabase::validate_key_store_directory_binding`.
#[derive(Clone, Copy)]
pub(crate) struct LocalKeyStoreDbValidateDirectoryBinding<'a> {
    pub(crate) key_store: &'a nook_core::LocalKeyStore,
    pub(crate) directory: &'a nook_core::KeyringDirectory,
}

/// Named values required by `NookDatabase::write_local_key_store`.
pub(crate) struct LocalKeyStoreDbWrite<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) key_store: LocalKeyStore,
}

/// Named values required by `NookDatabase::load_local_key_store_for_store`.
pub(crate) struct LocalKeyStoreDbLoadForStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) directory: &'a nook_core::KeyringDirectory,
}

/// Named values required by `NookDatabase::entry_for_app_id_from_store`.
pub(crate) struct LocalKeyStoreDbEntryForAppIdFromStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) app_id: &'a nook_core::AppId,
}

impl NookDatabase {
    async fn key_store_read_string(
        request: LocalKeyStoreDbReadString<'_>,
    ) -> Result<StoredStringRecord, NookError> {
        let LocalKeyStoreDbReadString {
            store,
            key,
            context,
        } = request;
        let key = serde_wasm_bindgen::to_value(key)
            .map_err(|error| NookError::IndexedDb(format!("{context} key error: {error:?}")))?;
        let value = store
            .get(key)
            .await
            .map_err(|error| NookError::IndexedDb(format!("{context} read error: {error:?}")))?;
        match value {
            None => Ok(StoredStringRecord::MissingKey),
            Some(value) if value.is_undefined() || value.is_null() => {
                Ok(StoredStringRecord::MissingKey)
            }
            Some(value) => serde_wasm_bindgen::from_value::<String>(value)
                .map(StoredStringRecord::Stored)
                .map_err(|_| NookError::IndexedDb(format!("{context} value error"))),
        }
    }
}

impl NookDatabase {
    /// Recovery may need the protected keys even when the directory is corrupt.
    /// Normal opens additionally check directory membership in `load_local_key_store_for_store`.
    pub(super) async fn read_persisted_key_store(
        store: &rexie::Store,
    ) -> Result<nook_core::LocalKeyStore, NookError> {
        match NookDatabase::key_store_read_string(LocalKeyStoreDbReadString {
            store,
            key: LOCAL_KEY_STORE_KEY,
            context: "Local key store",
        })
        .await?
        {
            StoredStringRecord::Stored(raw) => VaultGenerationValue::Text(raw)
                .read_key_store()
                .map_err(|_| NookError::IndexedDb("Local key store decode error".into())),
            StoredStringRecord::MissingKey => Ok(LocalKeyStore::empty()),
        }
    }
}

impl NookDatabase {
    fn validate_key_store_directory_binding(
        request: LocalKeyStoreDbValidateDirectoryBinding<'_>,
    ) -> Result<(), NookError> {
        let LocalKeyStoreDbValidateDirectoryBinding {
            key_store,
            directory,
        } = request;
        for entry in key_store.entries() {
            let keyring = directory
                .keyrings()
                .iter()
                .find(|keyring| keyring.keyring_id == *entry.keyring_id())
                .ok_or_else(|| {
                    NookError::Database(format!(
                        "Local key store entry is absent from the directory: {}",
                        entry.keyring_id()
                    ))
                })?;
            if !keyring.has_app_id(entry.app_id()) {
                return Err(NookError::Database(format!(
                    "Local keyring app id is not a member of keyring {}",
                    entry.keyring_id()
                )));
            }
        }
        Ok(())
    }
}

impl NookDatabase {
    pub(super) async fn write_local_key_store(
        request: LocalKeyStoreDbWrite<'_>,
    ) -> Result<(), NookError> {
        let LocalKeyStoreDbWrite { store, key_store } = request;
        key_store
            .validate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        let encoded =
            serde_json::to_string(&LocalKeyStoreVersions::from(key_store)).map_err(|error| {
                NookError::IndexedDb(format!("Local key store encode error: {error}"))
            })?;
        let value = serde_wasm_bindgen::to_value(&encoded).map_err(|error| {
            NookError::IndexedDb(format!("Local key store value error: {error:?}"))
        })?;
        let key = serde_wasm_bindgen::to_value(LOCAL_KEY_STORE_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Local key store key error: {error:?}"))
        })?;
        store.put(&value, Some(&key)).await.map_err(|error| {
            NookError::IndexedDb(format!("Local key store write error: {error:?}"))
        })?;
        let verified = store
            .get(key)
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Local key store verify error: {error:?}"))
            })?
            .ok_or_else(|| {
                NookError::IndexedDb("Local key store verification failed".to_owned())
            })?;
        let verified: String = serde_wasm_bindgen::from_value(verified).map_err(|error| {
            NookError::IndexedDb(format!("Local key store verify value error: {error:?}"))
        })?;
        if verified != encoded {
            return Err(NookError::IndexedDb(
                "Local key store verification mismatch".to_owned(),
            ));
        }
        Ok(())
    }
}

impl NookDatabase {
    pub(super) async fn load_local_key_store_for_store(
        request: LocalKeyStoreDbLoadForStore<'_>,
    ) -> Result<nook_core::LocalKeyStore, NookError> {
        let LocalKeyStoreDbLoadForStore { store, directory } = request;
        let key_store = NookDatabase::read_persisted_key_store(store).await?;
        NookDatabase::validate_key_store_directory_binding(
            LocalKeyStoreDbValidateDirectoryBinding {
                key_store: &key_store,
                directory,
            },
        )?;
        Ok(key_store)
    }
}

impl NookDatabase {
    pub(super) async fn selected_entry_from_store(
        store: &rexie::Store,
    ) -> Result<StoredKeyringProtection, NookError> {
        let directory = NookDatabase::load_directory_for_write(store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store,
            directory: &directory,
        })
        .await?;
        let KeyringSelection::Selected(keyring_id) = directory.selection() else {
            return Ok(StoredKeyringProtection::Unprotected);
        };
        Ok(match key_store.entry(keyring_id) {
            LocalKeyProtection::Protected(entry) => {
                StoredKeyringProtection::protected(entry.clone())
            }
            LocalKeyProtection::Unprotected => StoredKeyringProtection::Unprotected,
        })
    }
}

impl NookDatabase {
    pub(super) async fn entry_for_app_id_from_store(
        request: LocalKeyStoreDbEntryForAppIdFromStore<'_>,
    ) -> Result<StoredKeyringProtection, NookError> {
        let LocalKeyStoreDbEntryForAppIdFromStore { store, app_id } = request;
        let directory = NookDatabase::load_directory_for_write(store).await?;
        Ok(
            NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
                store,
                directory: &directory,
            })
            .await?
            .entries()
            .iter()
            .find(|entry| entry.app_id() == app_id)
            .map_or(StoredKeyringProtection::Unprotected, |entry| {
                StoredKeyringProtection::protected(entry.clone())
            }),
        )
    }
}

impl NookDatabase {
    pub(crate) async fn load_selected_entry() -> Result<StoredKeyringProtection, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Local key store load error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Local key store load store error: {error:?}"))
        })?;
        let entry = NookDatabase::selected_entry_from_store(&store).await?;
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Local key store load completion error: {error:?}"))
        })?;
        Ok(entry)
    }
}

impl NookDatabase {
    pub(crate) async fn load_entry_for_app_id(
        app_id: &nook_core::AppId,
    ) -> Result<StoredKeyringProtection, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Local key store load error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Local key store load store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let entry = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?
        .entries()
        .iter()
        .find(|entry| entry.app_id() == app_id)
        .map_or(StoredKeyringProtection::Unprotected, |entry| {
            StoredKeyringProtection::protected(entry.clone())
        });
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Local key store load completion error: {error:?}"))
        })?;
        Ok(entry)
    }
}

impl NookDatabase {
    pub(crate) async fn load_local_key_store() -> Result<nook_core::LocalKeyStore, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Local key store load error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Local key store load store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Local key store load completion error: {error:?}"))
        })?;
        Ok(key_store)
    }
}

pub(crate) struct LocalKeyringSelection {
    pub(crate) selected_app_id: nook_core::AppId,
    pub(crate) previous: PreviousLocalSelection,
}

impl NookDatabase {
    pub(crate) async fn select_local_keyring(
        keyring_id: nook_core::KeyringId,
    ) -> Result<LocalKeyringSelection, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Keyring switch error: {error:?}")))?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Keyring switch store error: {error:?}"))
        })?;
        KeyringTransitionAdmission { store: &store }.check().await?;
        let mut directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        let previous = match directory.selected() {
            Ok(keyring) => match key_store.entry(&keyring.keyring_id) {
                LocalKeyProtection::Protected(entry) => {
                    PreviousLocalSelection::Selected(entry.app_id().clone())
                }
                LocalKeyProtection::Unprotected => PreviousLocalSelection::Unselected,
            },
            Err(_) => PreviousLocalSelection::Unselected,
        };
        let app_id = key_store
            .entry(&keyring_id)
            .require_protected()
            .map_err(NookDatabase::map_domain_error)?
            .app_id()
            .clone();
        directory = directory
            .select(&keyring_id)
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &store,
            directory: &directory,
        })
        .await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring switch completion error: {error:?}"))
            })?;
        Ok(LocalKeyringSelection {
            selected_app_id: app_id,
            previous,
        })
    }
}

#[cfg(test)]
impl NookDatabase {
    pub(crate) async fn clear_local_key_store_for_test() -> Result<(), NookError> {
        NookDatabase::idb_delete_key(LOCAL_KEY_STORE_KEY).await
    }
}

/// Named values required by `NookDatabase::rebind_local_keyring`.
pub(crate) struct LocalKeyStoreDbRebindLocalKeyring<'a> {
    pub(crate) local_keyring_id: &'a nook_core::KeyringId,
    pub(crate) replicated_keyring_id: &'a nook_core::KeyringId,
    pub(crate) label: nook_core::AdoptedKeyringLabel<'a>,
}

impl NookDatabase {
    /// Rebind a fresh local keyring to its replicated keyring. Check the
    /// old namespace's log alongside the directory and keyring update.
    pub(crate) async fn rebind_local_keyring(
        request: LocalKeyStoreDbRebindLocalKeyring<'_>,
    ) -> Result<(), NookError> {
        let LocalKeyStoreDbRebindLocalKeyring {
            local_keyring_id,
            replicated_keyring_id,
            label,
        } = request;
        if local_keyring_id == replicated_keyring_id {
            return Ok(());
        }
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault", STORE_EVENTS], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Keyring rebind error: {error:?}")))?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Keyring rebind store error: {error:?}"))
        })?;
        KeyringTransitionAdmission { store: &store }.check().await?;
        let events = transaction.store(STORE_EVENTS).map_err(|error| {
            NookError::IndexedDb(format!("Keyring rebind events store error: {error:?}"))
        })?;
        if !NookDatabase::read_keyring_index(&events, local_keyring_id)
            .await?
            .is_empty()
        {
            return Err(NookDatabase::map_domain_error(
                MultiDeviceError::AppKeyBelongsToAnotherKeyring {
                    keyring_id: local_keyring_id.to_string(),
                },
            ));
        }
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        let request = nook_core::ReplicatedKeyringAdoption {
            local_keyring_id,
            replicated_keyring_id,
            label,
        };
        let directory = directory
            .adopt_replicated_keyring(&request)
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        let key_store = key_store
            .rebind_keyring(local_keyring_id, replicated_keyring_id)
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.cause))?;
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &store,
            directory: &directory,
        })
        .await?;
        NookDatabase::write_local_key_store(LocalKeyStoreDbWrite {
            store: &store,
            key_store,
        })
        .await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring rebind completion error: {error:?}"))
            })?;
        Ok(())
    }
}

/// Named values required by `NookDatabase::save_added_passkey_keyring`.
pub(crate) struct LocalKeyStoreDbSaveAddedPasskeyKeyring<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    /// The member's signer, derived from the same passkey as the app key.
    pub(crate) signer: &'a nook_core::SigningSeedHex,
    pub(crate) keyring_id: &'a nook_core::KeyringId,
    /// The source's keyring logs.
    pub(crate) keyring_logs: &'a [nook_core::ProviderKeyringLogEvents],
}

impl NookDatabase {
    /// Add a keyring a provider holds under its original id: the addition
    /// is decided against the directory this transaction reads, then the
    /// keyring log, the directory, and the passkey-protected keyring entry
    /// are written together. A refusal writes nothing.
    pub(crate) async fn save_added_passkey_keyring(
        request: LocalKeyStoreDbSaveAddedPasskeyKeyring<'_>,
    ) -> Result<nook_core::AddedKeyringSelection, NookError> {
        let LocalKeyStoreDbSaveAddedPasskeyKeyring {
            app_key,
            record,
            signer,
            keyring_id,
            keyring_logs,
        } = request;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault", "events"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Keyring add error: {error:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(format!("Keyring add store error: {error:?}")))?;
        let events_store = transaction.store("events").map_err(|error| {
            NookError::IndexedDb(format!("Keyring add events store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let added = nook_core::PasskeyKeyringAddition {
            app_key,
            signer,
            keyring_id,
            keyring_logs,
            directory: &directory,
        }
        .add()?;
        let label = added
            .directory
            .keyrings()
            .iter()
            .find(|keyring| &keyring.keyring_id == keyring_id)
            .map(|keyring| keyring.label.clone())
            .ok_or_else(|| NookError::Database("Added keyring disappeared".to_owned()))?;
        NookDatabase::put_keyring_events(
            &events_store,
            KeyringLogWrite {
                keyring_id,
                events: &added.log.storage_bytes()?,
            },
        )
        .await?;
        ProtectedKeyringPublication {
            store: &store,
            directory: added.directory,
            app_key,
            wrapped_app_key: record,
            label: &label,
        }
        .save_added(keyring_id.clone(), signer)
        .await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring add completion error: {error:?}"))
            })?;
        Ok(added.selection)
    }
}
