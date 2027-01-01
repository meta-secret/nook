//! Extension-origin Rexie persistence for non-secret pairing metadata.
//!
//! The extension keeps its pairing grants and selected-vault setup record in
//! `IndexedDB` alongside its other local-first state. Browser-vendor storage is
//! intentionally not part of the vault persistence boundary.

use crate::NookDatabase;
use nook_companion_core::{ExtensionPairingRecord, ExtensionPairingState};
use rexie::{ObjectStore, Rexie, TransactionMode};

use std::collections::HashMap;
use std::ops::Deref;

use crate::NookError;

pub(crate) struct ExtensionPairingDatabase {
    connection: Rexie,
}
impl Deref for ExtensionPairingDatabase {
    type Target = Rexie;
    fn deref(&self) -> &Rexie {
        &self.connection
    }
}
const DB_NAME: &str = "nook_extension";
const STORE: &str = "pairing";
/// Named values required by `ExtensionPairingDatabase::reconcile`.
pub(crate) struct ExtensionPairingReconciliation<'a> {
    pub(crate) state: &'a ExtensionPairingState,
    pub(crate) removed_keys: &'a [String],
}

impl ExtensionPairingDatabase {
    async fn open_db() -> Result<ExtensionPairingDatabase, NookError> {
        Rexie::builder(DB_NAME)
            .version(1)
            .add_object_store(ObjectStore::new(STORE))
            .build()
            .await
            .map(|connection| ExtensionPairingDatabase { connection })
            .map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension build error", error))
            })
    }
}

impl ExtensionPairingDatabase {
    pub(crate) async fn read_all() -> Result<ExtensionPairingState, NookError> {
        let rexie = ExtensionPairingDatabase::open_db().await?;
        let transaction = rexie
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "{}: {:?}",
                    "nook_extension transaction error", error
                ))
            })?;
        let store = transaction.store(STORE).map_err(|error| {
            NookError::IndexedDb(format!("{}: {:?}", "nook_extension store error", error))
        })?;
        let keys = store.get_all_keys(None, None).await.map_err(|error| {
            NookError::IndexedDb(format!("{}: {:?}", "nook_extension get keys error", error))
        })?;
        let values = store.get_all(None, None).await.map_err(|error| {
            NookError::IndexedDb(format!(
                "{}: {:?}",
                "nook_extension get values error", error
            ))
        })?;
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!(
                "{}: {:?}",
                "nook_extension transaction done error", error
            ))
        })?;

        let mut entries = HashMap::with_capacity(keys.len());
        for (key, value) in keys.into_iter().zip(values) {
            let key: String = serde_wasm_bindgen::from_value(key).map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension key parse error", error))
            })?;
            let value: ExtensionPairingRecord =
                serde_wasm_bindgen::from_value(value).map_err(|error| {
                    NookError::IndexedDb(format!(
                        "{}: {:?}",
                        "nook_extension value parse error", error
                    ))
                })?;
            entries.insert(key, value);
        }
        let state = ExtensionPairingState::from(entries);
        state
            .validate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        Ok(state)
    }
}

impl ExtensionPairingDatabase {
    pub(crate) async fn write_all(state: &ExtensionPairingState) -> Result<(), NookError> {
        ExtensionPairingDatabase::reconcile(ExtensionPairingReconciliation {
            state,
            removed_keys: &[],
        })
        .await
    }
}

impl ExtensionPairingDatabase {
    pub(crate) async fn reconcile(
        request: ExtensionPairingReconciliation<'_>,
    ) -> Result<(), NookError> {
        let ExtensionPairingReconciliation {
            state,
            removed_keys,
        } = request;
        state
            .validate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        let rexie = ExtensionPairingDatabase::open_db().await?;
        let transaction = rexie
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "{}: {:?}",
                    "nook_extension transaction error", error
                ))
            })?;
        let store = transaction.store(STORE).map_err(|error| {
            NookError::IndexedDb(format!("{}: {:?}", "nook_extension store error", error))
        })?;
        for key in removed_keys {
            let key = serde_wasm_bindgen::to_value(key).map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension key error", error))
            })?;
            store.delete(key).await.map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension delete error", error))
            })?;
        }
        for entry in &state.entries {
            let key = serde_wasm_bindgen::to_value(&entry.key).map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension key error", error))
            })?;
            let value = serde_wasm_bindgen::to_value(&entry.record).map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension serialize error", error))
            })?;
            store.put(&value, Some(&key)).await.map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension put error", error))
            })?;
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "{}: {:?}",
                    "nook_extension transaction done error", error
                ))
            })
    }
}

impl ExtensionPairingDatabase {
    pub(crate) async fn remove(keys: &[String]) -> Result<(), NookError> {
        let rexie = ExtensionPairingDatabase::open_db().await?;
        let transaction = rexie
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "{}: {:?}",
                    "nook_extension transaction error", error
                ))
            })?;
        let store = transaction.store(STORE).map_err(|error| {
            NookError::IndexedDb(format!("{}: {:?}", "nook_extension store error", error))
        })?;
        for key in keys {
            let key = serde_wasm_bindgen::to_value(key).map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension key error", error))
            })?;
            store.delete(key).await.map_err(|error| {
                NookError::IndexedDb(format!("{}: {:?}", "nook_extension delete error", error))
            })?;
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "{}: {:?}",
                    "nook_extension transaction done error", error
                ))
            })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod wasm_idb_tests {
    use std::slice;

    use super::*;
    use nook_auth2::StoreId;
    use nook_companion_core::{
        EXTENSION_GRANT_KEY_PREFIX as GRANT_KEY_PREFIX, ExtensionConnectScope,
        ExtensionPairingVaultType, StoredExtensionPairingGrant,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn writes_reads_and_removes_extension_pairing_state() -> anyhow::Result<()> {
        let vault_store_id = StoreId::generate()?;
        let key = format!("{GRANT_KEY_PREFIX}{vault_store_id}");
        let mut entries = HashMap::new();
        entries.insert(
            key.clone(),
            ExtensionPairingRecord::Grant(StoredExtensionPairingGrant {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id,
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal".to_owned(),
                approved_at: serde_json::from_str("1784937600000")?,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 1.into(),
                event_count: 2.into(),
                event_log_heads: vec!["event-2".to_owned()],
                last_local_sync_at: "2026-07-25T00:00:01.000Z".to_owned(),
            }),
        );
        let mut state = ExtensionPairingState::from(entries);
        ExtensionPairingDatabase::write_all(&state).await?;
        let stored = ExtensionPairingDatabase::read_all().await?;
        let [expected] = state.entries.as_slice() else {
            anyhow::bail!("the pairing fixture must contain one entry");
        };
        assert_eq!(expected.key, key);
        assert!(stored.entries.contains(expected));
        ExtensionPairingDatabase::remove(slice::from_ref(&key)).await?;
        assert!(
            ExtensionPairingDatabase::read_all()
                .await?
                .entries
                .iter()
                .all(|entry| entry.key != key)
        );

        // A map would collapse the duplicate before the domain can reject it.
        state.entries.extend(stored.entries);
        assert!(matches!(
            ExtensionPairingDatabase::write_all(&state).await,
            Err(NookError::Database(_))
        ));
        assert!(
            ExtensionPairingDatabase::read_all()
                .await?
                .entries
                .iter()
                .all(|entry| entry.key != key)
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_auth2::StoreId;
    use nook_companion_core::{
        EXTENSION_GRANT_KEY_PREFIX as GRANT_KEY_PREFIX, ExtensionConnectScope,
        ExtensionPairingApprovalEpochMilliseconds, ExtensionPairingStateError,
        ExtensionPairingVaultType, StoredExtensionPairingGrant,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn rejects_a_grant_stored_under_a_different_vault_key() {
        let mut entries = HashMap::new();
        entries.insert(
            format!("{GRANT_KEY_PREFIX}store-other"),
            ExtensionPairingRecord::Grant(StoredExtensionPairingGrant {
                vault_type: ExtensionPairingVaultType::Simple,
                device_id: "device-test".to_owned(),
                device_public_key: "age1test".to_owned(),
                device_signing_public_key: "signing-test".to_owned(),
                device_label: "Nook Extension".to_owned(),
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                keyring_label: "Personal".to_owned(),
                approved_at: ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
                scopes: vec![ExtensionConnectScope::PasswordFilling],
                sync_provider_count: 0.into(),
                event_count: 1.into(),
                event_log_heads: vec!["event-1".to_owned()],
                last_local_sync_at: "2026-07-25T00:00:01.000Z".to_owned(),
            }),
        );

        let state = ExtensionPairingState::from(entries);
        assert_eq!(
            state.validate(),
            Err(ExtensionPairingStateError::InvalidGrant)
        );
    }

    #[wasm_bindgen_test]
    fn accepts_an_empty_pairing_state() {
        let state = ExtensionPairingState::from(HashMap::new());
        assert_eq!(state.validate(), Ok(()));
    }
}
