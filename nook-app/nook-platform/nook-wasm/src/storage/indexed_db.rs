//! IndexedDB-backed storage adapter.
//!
//! Object stores inside `nook_db`:
//! - `vault` — encrypted vault YAML, local metadata, and device identities.
//! - `events` — immutable event bytes keyed by `[store_id, event_id]` strings.
//! - `projections` — encrypted materialized-view cache metadata.
//! - `provider_receipts` — reserved provider event receipt cache.
//! - `outbox` — retryable event appends per provider.
//!
//! Object keys in the `vault` store:
//! - `vault:{store_id}` — encrypted vault YAML for one logical vault.
//! - `vault_registry` — JSON list of locally cached vault metadata.
//! - `active_vault_id` — which `store_id` is currently selected.
//! - `pending_new_local_vault` — when set, local load returns empty so
//!   `connect_fresh` can bootstrap a second vault without overwriting the
//!   previous active blob.
//! - `local_identity_keyring_v1` — current passkey-protected local key store.
//! - `secret_search_v2:{store_id}:{bucket}` — independently encrypted search
//!   catalog buckets. Searchable metadata is decrypted only while unlocked.
//! - `sentinel_genesis_share:{store_id}:{device_id}` — a core-verified encrypted
//!   Sentinel genesis share delivery for this participant. The delivery is
//!   scoped to the vault and device, but does not yet carry a virtual-identity
//!   binding. Unlike a draft genesis session, it may survive refresh and does
//!   not contain plaintext key material.
mod atomic_string;
mod device_identity;
pub(crate) use atomic_string::{IndexedDbUpdate, StringUpdateGuard, StringUpdateResult};
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) use nook_core::ActiveVaultScope;
mod local_vault;
mod membership;
pub(crate) use local_vault::RegistryLabelUpdate;
pub(crate) use local_vault::VaultSnapshotLookup;
pub(crate) use membership::MembershipTransaction;
#[path = "sentinel_storage.rs"]
mod sentinel_storage;

use crate::{NookDatabase, NookError};
use js_sys::Date;
use nook_core::{IsoTimestamp, VaultGenerationImage, VaultName, VaultStoreIdentity};
use rexie::TransactionMode;
use std::fmt;

#[allow(unused_imports)]
pub use device_identity::DeviceProtectionDeviceModeState;

use serde::{Deserialize, Serialize};

const ACTIVE_VAULT_KEY: &str = "active_vault_id";
pub(super) const VAULT_REGISTRY_KEY: &str = "vault_registry";
const PENDING_NEW_LOCAL_VAULT_KEY: &str = "pending_new_local_vault";
pub(crate) use sentinel_storage::{
    SENTINEL_GENESIS_FINALIZATION_PENDING_KEY, SentinelFinalizationJournal,
    StoredSentinelShareDelivery,
};

/// Registry wire history remains an omitted field, null, or a timestamp string.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum VaultUnlockHistory {
    #[default]
    NeverUnlocked,
    Unlocked(IsoTimestamp),
}

impl VaultUnlockHistory {
    fn omitted_from_registry(&self) -> bool {
        matches!(self, Self::NeverUnlocked)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VaultRegistryEntry {
    pub store_id: String,
    pub label: String,
    #[serde(
        default,
        skip_serializing_if = "VaultUnlockHistory::omitted_from_registry"
    )]
    pub last_unlocked_at: VaultUnlockHistory,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VaultRegistry {
    pub vaults: Vec<VaultRegistryEntry>,
}

/// Named values required by `NookDatabase::secret_search_bucket_key`.
#[derive(Clone, Copy)]
pub(crate) enum SecretSearchBucketKeyRequest<'a> {
    Existing {
        store_id: &'a str,
        bucket: u8,
    },
    Write {
        store_id: &'a nook_core::StoreId,
        bucket: u8,
    },
}

/// Named values required by `NookDatabase::clear_vault_store`.
pub(crate) struct ClearVaultStoreRequest<'a> {
    pub(crate) rexie: &'a rexie::Rexie,
    pub(crate) store_name: &'a str,
}

/// `IndexedDB` string rows retain key absence independently from empty text.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum StoredStringRecord {
    MissingKey,
    Stored(String),
}

impl fmt::Debug for StoredStringRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::MissingKey => "MissingKey",
            Self::Stored(_) => "Stored(<redacted>)",
        })
    }
}

/// Named values required by `NookDatabase::read_string_record`.
pub(crate) struct ReadStringRecordRequest<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) key: &'a str,
    pub(crate) context: &'a str,
}

/// Named values required by `NookDatabase::idb_put_string`.
pub(crate) struct IdbPutStringRequest<'a> {
    pub(crate) key: &'a str,
    pub(crate) value: &'a str,
}

impl NookDatabase {
    fn vault_blob_key(store_id: &str) -> String {
        format!("vault:{store_id}")
    }
}

impl NookDatabase {
    fn secret_search_bucket_key(request: SecretSearchBucketKeyRequest<'_>) -> String {
        match request {
            SecretSearchBucketKeyRequest::Existing { store_id, bucket } => {
                format!("secret_search_v2:{store_id}:{bucket:02}")
            }
            SecretSearchBucketKeyRequest::Write { store_id, bucket } => {
                format!("secret_search_v2:{store_id}:{bucket:02}")
            }
        }
    }
}

impl NookDatabase {
    pub(crate) async fn clear_vault_db() -> Result<(), NookError> {
        const STORES: [&str; 5] = [
            "vault",
            "events",
            "projections",
            "provider_receipts",
            "outbox",
        ];
        let rexie = NookDatabase::open_nook_database().await?;
        let mut errors = Vec::new();
        for store_name in STORES {
            if let Err(error) = NookDatabase::clear_vault_store(ClearVaultStoreRequest {
                rexie: &rexie,
                store_name,
            })
            .await
            {
                errors.push(error.to_string());
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(NookError::IndexedDb(format!(
                "nook_db clear errors: {}",
                errors.join("; ")
            )))
        }
    }
}

impl NookDatabase {
    async fn clear_vault_store(request: ClearVaultStoreRequest<'_>) -> Result<(), NookError> {
        let ClearVaultStoreRequest { rexie, store_name } = request;
        let transaction = rexie
            .transaction(&[store_name], TransactionMode::ReadWrite)
            .map_err(|e| {
                NookError::IndexedDb(format!(
                    "nook_db {store_name} clear transaction error: {e:?}"
                ))
            })?;
        transaction
            .store(store_name)
            .map_err(|e| NookError::IndexedDb(format!("nook_db {store_name} store error: {e:?}")))?
            .clear()
            .await
            .map_err(|e| {
                NookError::IndexedDb(format!("nook_db {store_name} clear error: {e:?}"))
            })?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| {
                NookError::IndexedDb(format!(
                    "nook_db {store_name} clear completion error: {e:?}"
                ))
            })?;
        Ok(())
    }
}

impl NookDatabase {
    pub(super) async fn read_string_record(
        request: ReadStringRecordRequest<'_>,
    ) -> Result<StoredStringRecord, NookError> {
        let ReadStringRecordRequest {
            store,
            key,
            context,
        } = request;
        let id = serde_wasm_bindgen::to_value(key)
            .map_err(|error| NookError::IndexedDb(format!("{context} key error: {error:?}")))?;
        // IndexedDB get collapses a stored undefined value into a missing key.
        // An exact one-row range keeps absence distinct from malformed data.
        let range = rexie::KeyRange::only(&id)
            .map_err(|_| NookError::IndexedDb(format!("{context} invalid key")))?;
        let mut values = store
            .get_all(Some(range), Some(1))
            .await
            .map_err(|_| NookError::IndexedDb(format!("{context} read error")))?;
        match values.pop() {
            None => Ok(StoredStringRecord::MissingKey),
            Some(value) => value
                .as_string()
                .map(StoredStringRecord::Stored)
                .ok_or_else(|| NookError::IndexedDb(format!("{context} decode error"))),
        }
    }
}

impl NookDatabase {
    pub(crate) async fn idb_get_string(key: &str) -> Result<StoredStringRecord, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadOnly)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        let record = Self::read_string_record(ReadStringRecordRequest {
            store: &store,
            key,
            context: "Stored string",
        })
        .await?;
        transaction
            .done()
            .await
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(record)
    }
}

impl NookDatabase {
    pub(super) fn check_vault_key(key: &str) -> Result<(), NookError> {
        VaultGenerationImage::validate_vault_key(key)
            .map_err(|_| NookError::IndexedDb("Unrecognized vault row".into()))
    }

    pub(crate) async fn idb_put_string(request: IdbPutStringRequest<'_>) -> Result<(), NookError> {
        let IdbPutStringRequest { key, value } = request;
        Self::check_vault_key(key)?;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        let id_key = serde_wasm_bindgen::to_value(key)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        let id_value = serde_wasm_bindgen::to_value(value)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        store
            .put(&id_value, Some(&id_key))
            .await
            .map_err(|e| NookError::IndexedDb(format!("Put error: {e:?}")))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(())
    }
}

impl NookDatabase {
    pub(crate) async fn idb_delete_key(key: &str) -> Result<(), NookError> {
        NookDatabase::idb_delete_keys(&[key]).await
    }
}

impl NookDatabase {
    pub(super) async fn idb_delete_keys(keys: &[&str]) -> Result<(), NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        for key in keys {
            let id_key = serde_wasm_bindgen::to_value(key)
                .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
            store
                .delete(id_key)
                .await
                .map_err(|e| NookError::IndexedDb(format!("Delete error: {e:?}")))?;
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(())
    }
}

pub(crate) use local_vault::SaveVaultBlobRequest;
#[cfg(test)]
pub(crate) use local_vault::UpsertRegistryEntryRequest;
pub(crate) use local_vault::{
    ImportVaultBlobRequest, SaveSecretSearchCatalogBucketsRequest, SecretSearchBucketMutation,
    SeedSecretSearchCatalogRequest, SetLocalVaultLabelRequest,
};
#[cfg(test)]
pub(crate) use local_vault::{LocalVaultRemoval, RemoveRegistryEntryRequest};

#[cfg(test)]
pub(crate) use device_identity::SaveWrappedDeviceIdentityRequest;

pub(crate) use sentinel_storage::{
    SentinelDbLoadSentinelGenesisShareDelivery, SentinelDbSaveSentinelGenesisShareDelivery,
};

#[cfg(test)]
mod unit_tests {
    use super::*;
    use nook_core::ActiveVaultScope;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn stored_string_diagnostics_do_not_disclose_the_value() {
        let row = StoredStringRecord::Stored("private-row".to_owned());
        assert_eq!(format!("{row:?}"), "Stored(<redacted>)");
    }

    #[wasm_bindgen_test]
    fn storage_keys_keep_each_namespace_and_bucket_shape() {
        assert_eq!(NookDatabase::vault_blob_key("store-a"), "vault:store-a");
        assert_eq!(
            NookDatabase::secret_search_bucket_key(SecretSearchBucketKeyRequest::Existing {
                store_id: "store-a",
                bucket: 3
            }),
            "secret_search_v2:store-a:03"
        );
    }

    #[wasm_bindgen_test]
    fn registry_requires_labels_and_allows_never_unlocked_entries() -> anyhow::Result<()> {
        for invalid in [
            r#"{"vaults":[{"store_id":"store_abcdefghijk"}]}"#,
            r#"{"vaults":[{"store_id":"invalid","label":"Work"}]}"#,
            r#"{"vaults":[{"store_id":"store_abcdefghijk","label":" "}]}"#,
        ] {
            assert!(VaultRegistry::decode(invalid).is_err());
        }
        let registry = VaultRegistry::decode(
            r#"{"vaults":[{"store_id":"store_abcdefghijk","label":"Work"}]}"#,
        )?;
        assert_eq!(
            registry.vaults[0].last_unlocked_at,
            VaultUnlockHistory::NeverUnlocked
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn registry_upsert_creates_defaults_updates_labels_and_touches_unlocks() -> anyhow::Result<()> {
        let mut registry = VaultRegistry::default();
        NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_registry01",
            label: RegistryLabelUpdate::PreserveOrDefault,
            touch_unlock: false,
        });
        assert_eq!(registry.vaults.len(), 1);
        let created = registry
            .vaults
            .first()
            .ok_or_else(|| anyhow::anyhow!("created registry entry must be present"))?;
        assert!(!created.label.is_empty());
        assert!(matches!(
            created.last_unlocked_at,
            VaultUnlockHistory::NeverUnlocked
        ));

        NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_registry01",
            label: RegistryLabelUpdate::Set(" Work "),
            touch_unlock: false,
        });
        let updated = registry
            .vaults
            .first()
            .ok_or_else(|| anyhow::anyhow!("updated registry entry must be present"))?;
        assert_eq!(updated.label, " Work ");
        assert!(matches!(
            updated.last_unlocked_at,
            VaultUnlockHistory::NeverUnlocked
        ));
        NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_registry02",
            label: RegistryLabelUpdate::Set("Personal"),
            touch_unlock: false,
        });
        assert_eq!(registry.vaults.len(), 2);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn yaml_projection_fails_closed_and_defaults_unusable_labels() {
        assert!(NookDatabase::store_id_from_yaml("not yaml").is_err());
        assert!(NookDatabase::label_from_yaml("not yaml").is_err());
        assert!(!NookDatabase::default_registry_label("store_registry01").is_empty());
    }

    fn registry_of(store_ids: &[&str]) -> VaultRegistry {
        let mut registry = VaultRegistry::default();
        for store_id in store_ids {
            NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
                registry: &mut registry,
                store_id,
                label: RegistryLabelUpdate::PreserveOrDefault,
                touch_unlock: false,
            });
        }
        registry
    }

    fn store_ids(registry: &VaultRegistry) -> Vec<&str> {
        registry
            .vaults
            .iter()
            .map(|entry| entry.store_id.as_str())
            .collect()
    }

    #[wasm_bindgen_test]
    fn removing_a_vault_drops_only_that_entry() {
        let mut registry = registry_of(&["store_keep01", "store_drop01"]);
        let outcome = NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_drop01",
            active: &ActiveVaultScope::StoreId("store_keep01".to_owned()),
        });
        assert_eq!(outcome, LocalVaultRemoval::Removed);
        assert_eq!(store_ids(&registry), vec!["store_keep01"]);
    }

    #[wasm_bindgen_test]
    fn removing_the_active_vault_is_refused_and_keeps_the_registry() {
        let mut registry = registry_of(&["store_open01", "store_other1"]);
        let outcome = NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_open01",
            active: &ActiveVaultScope::StoreId("store_open01".to_owned()),
        });
        assert_eq!(outcome, LocalVaultRemoval::Active);
        assert_eq!(store_ids(&registry), vec!["store_open01", "store_other1"]);
    }

    #[wasm_bindgen_test]
    fn removing_an_unknown_vault_is_refused() {
        let mut registry = registry_of(&["store_keep01"]);
        let outcome = NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_missing",
            active: &ActiveVaultScope::Unselected,
        });
        assert_eq!(outcome, LocalVaultRemoval::NotRegistered);
        assert_eq!(store_ids(&registry), vec!["store_keep01"]);
    }

    #[wasm_bindgen_test]
    fn a_vault_can_be_removed_while_none_is_active() {
        let mut registry = registry_of(&["store_drop01"]);
        let outcome = NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id: "store_drop01",
            active: &ActiveVaultScope::Unselected,
        });
        assert_eq!(outcome, LocalVaultRemoval::Removed);
        assert!(registry.vaults.is_empty());
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod sentinel_genesis_storage_tests {
    use rexie::Rexie;

    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn vault_blob_registry_and_pending_slot_keep_local_projection_order()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        let id = nook_core::StoreId::generate()?;
        let store_id = id.as_str();
        let first = nook_core::VaultRecordSet::serialize_yaml_with_store(
            &[],
            nook_core::VaultStoreIdentityRef::Assigned(store_id),
            nook_core::VaultVersionWrite::Initial,
        )?
        .into_inner();
        let updated = nook_core::VaultRecordSet::serialize_yaml_with_store(
            &[],
            nook_core::VaultStoreIdentityRef::Assigned(store_id),
            nook_core::VaultVersionWrite::Version(2.into()),
        )?
        .into_inner();
        NookDatabase::save_vault_blob(SaveVaultBlobRequest {
            store_id,
            content: &first,
        })
        .await?;
        assert_eq!(
            NookDatabase::load_vault_blob(store_id).await?,
            VaultSnapshotLookup::Stored(first)
        );
        assert_eq!(
            NookDatabase::get_active_vault_id().await?,
            ActiveVaultScope::StoreId(store_id.to_owned())
        );
        assert_eq!(NookDatabase::list_vault_registry_entries().await?.len(), 1);

        NookDatabase::prepare_new_local_vault_slot().await?;
        assert!(matches!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::NotStored
        ));
        NookDatabase::save_vault_blob(SaveVaultBlobRequest {
            store_id,
            content: &updated,
        })
        .await?;
        assert_eq!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::Stored(updated)
        );
        NookDatabase::clear_active_vault_id().await?;
        assert!(matches!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::NotStored
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn secret_search_buckets_round_trip_and_reject_out_of_range_writes()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        let store_id = "store_abcdefghijk";
        let destination = nook_core::StoreId::parse(store_id)?;
        let key = nook_core::AppKey::generate()?;
        let first = key.public_key().seal_bytes(b"first")?;
        let third = key.public_key().seal_bytes(b"third")?;
        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: &destination,
            writes: &[
                SecretSearchBucketMutation::Write {
                    bucket: 0,
                    ciphertext: first.clone(),
                },
                SecretSearchBucketMutation::Write {
                    bucket: 2,
                    ciphertext: third.clone(),
                },
            ],
        })
        .await?;
        assert_eq!(
            serde_json::to_value(NookDatabase::load_secret_search_catalog_buckets(store_id).await?)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
            serde_json::json!([[0, first], [2, third]])
        );
        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: &destination,
            writes: &[SecretSearchBucketMutation::Delete { bucket: 0 }],
        })
        .await?;
        assert_eq!(
            serde_json::to_value(NookDatabase::load_secret_search_catalog_buckets(store_id).await?)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
            serde_json::json!([[2, third]])
        );
        let error = NookDatabase::save_secret_search_catalog_buckets(
            SaveSecretSearchCatalogBucketsRequest {
                store_id: &destination,
                writes: &[SecretSearchBucketMutation::Write {
                    bucket: nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT,
                    ciphertext: first.clone(),
                }],
            },
        )
        .await
        .expect_err("out-of-range search bucket must fail closed");
        assert!(matches!(error, NookError::IndexedDb(message) if message.contains("out of range")));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn local_vault_validation_rejects_empty_or_unknown_updates()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        assert!(NookDatabase::save_to_indexed_db(" ").await.is_err());
        assert!(NookDatabase::save_to_indexed_db("not yaml").await.is_err());
        assert!(
            NookDatabase::set_local_vault_label(SetLocalVaultLabelRequest {
                store_id: "missing",
                label: " "
            })
            .await
            .is_err()
        );
        assert!(
            NookDatabase::set_local_vault_label(SetLocalVaultLabelRequest {
                store_id: "missing",
                label: "Known"
            })
            .await
            .is_err()
        );
        assert!(NookDatabase::switch_active_vault("missing").await.is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn local_vault_import_and_label_switch() -> anyhow::Result<()> {
        let _ = Rexie::delete("nook_db").await;
        let first_id = nook_core::StoreId::generate()?.to_string();
        let second_id = nook_core::StoreId::generate()?.to_string();
        let first = nook_core::VaultRecordSet::serialize_yaml_with_name(
            &[],
            nook_core::VaultStoreIdentityRef::Assigned(&first_id),
            nook_core::VaultNameRef::Named("Original"),
            nook_core::VaultVersionWrite::Initial,
        )?
        .into_inner();
        let second = nook_core::VaultRecordSet::serialize_yaml_with_name(
            &[],
            nook_core::VaultStoreIdentityRef::Assigned(&second_id),
            nook_core::VaultNameRef::Named("Imported"),
            nook_core::VaultVersionWrite::Initial,
        )?
        .into_inner();

        assert_eq!(
            NookDatabase::import_vault_blob(ImportVaultBlobRequest { content: &first }).await?,
            first_id
        );
        assert_eq!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::Stored(first.as_str().to_owned())
        );
        assert_eq!(
            NookDatabase::list_vault_registry_entries().await?[0].label,
            "Original"
        );

        NookDatabase::set_local_vault_label(SetLocalVaultLabelRequest {
            store_id: &first_id,
            label: "  Renamed  ",
        })
        .await?;
        assert_eq!(
            NookDatabase::list_vault_registry_entries().await?[0].label,
            "Renamed"
        );
        let VaultSnapshotLookup::Stored(renamed) = NookDatabase::load_vault_blob(&first_id).await?
        else {
            anyhow::bail!("renamed vault missing");
        };
        let renamed_name = nook_core::VaultFormatDocument::new(&renamed)
            .name()
            .map_err(NookError::from)?;
        assert!(matches!(
            renamed_name,
            nook_core::VaultName::Named(name) if name == "Renamed"
        ));

        NookDatabase::prepare_new_local_vault_slot().await?;
        assert!(matches!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::NotStored
        ));
        assert_eq!(
            NookDatabase::import_vault_blob(ImportVaultBlobRequest { content: &second }).await?,
            second_id
        );
        assert_eq!(NookDatabase::list_vault_registry_entries().await?.len(), 2);
        NookDatabase::switch_active_vault(&first_id).await?;
        assert_eq!(
            NookDatabase::load_from_indexed_db().await?,
            VaultSnapshotLookup::Stored(renamed.as_str().to_owned())
        );
        assert!(
            NookDatabase::switch_active_vault("missing-vault")
                .await
                .is_err()
        );
        NookDatabase::clear_vault_db().await?;
        Ok(())
    }
}
