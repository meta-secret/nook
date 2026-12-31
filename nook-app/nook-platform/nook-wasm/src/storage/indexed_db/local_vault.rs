use super::VaultUnlockHistory;
use super::{
    ACTIVE_VAULT_KEY, Date, IsoTimestamp, NookError, PENDING_NEW_LOCAL_VAULT_KEY, TransactionMode,
    VAULT_REGISTRY_KEY, VaultName, VaultRegistry, VaultRegistryEntry, VaultStoreIdentity,
};
use crate::storage::indexed_db::StoredStringRecord;
use crate::{IdbPutStringRequest, NookDatabase, SecretSearchBucketKeyRequest};
use nook_core::ActiveVaultScope;

pub(crate) enum RegistryLabelUpdate<'a> {
    PreserveOrDefault,
    Set(&'a str),
}

impl RegistryLabelUpdate<'_> {
    pub(crate) fn validated_label(label: &str) -> Result<&str, NookError> {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return Err(NookError::Database(
                "Vault label cannot be empty.".to_owned(),
            ));
        }
        Ok(trimmed)
    }
}

/// Named values required by `NookDatabase::upsert_registry_entry`.
pub(crate) struct UpsertRegistryEntryRequest<'a> {
    pub(crate) registry: &'a mut VaultRegistry,
    pub(crate) store_id: &'a str,
    pub(crate) label: RegistryLabelUpdate<'a>,
    pub(crate) touch_unlock: bool,
}

/// Named values required by `NookDatabase::save_vault_blob`.
pub(crate) struct SaveVaultBlobRequest<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) content: &'a str,
}

pub(crate) enum SecretSearchBucketMutation {
    Write {
        bucket: u8,
        ciphertext: nook_core::AgeArmoredCiphertext,
    },
    Delete {
        bucket: u8,
    },
}

impl SecretSearchBucketMutation {
    fn bucket(&self) -> u8 {
        match self {
            Self::Write { bucket, .. } | Self::Delete { bucket } => *bucket,
        }
    }
}

/// Named values required by `NookDatabase::save_secret_search_catalog_buckets`.
pub(crate) struct SaveSecretSearchCatalogBucketsRequest<'a> {
    pub(crate) store_id: &'a nook_core::StoreId,
    pub(crate) writes: &'a [SecretSearchBucketMutation],
}

pub(crate) struct SeedSecretSearchCatalogRequest<'a> {
    pub(crate) store_id: &'a nook_core::StoreId,
    pub(crate) buckets: &'a [nook_core::EncryptedSearchCatalogBucket],
}

/// Named values required by `NookDatabase::set_local_vault_label`.
pub(crate) struct SetLocalVaultLabelRequest<'a> {
    pub(crate) store_id: &'a str,
    pub(crate) label: &'a str,
}

/// Named values required by `NookDatabase::import_vault_blob`.
pub(crate) struct ImportVaultBlobRequest<'a> {
    pub(crate) content: &'a str,
}

/// Presence of an encrypted local vault snapshot or provider cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VaultSnapshotLookup {
    NotStored,
    Stored(String),
}

impl NookDatabase {
    pub(crate) fn store_id_from_yaml(content: &str) -> Result<String, NookError> {
        match nook_core::VaultFormatDocument::new(content)
            .store_id()
            .map_err(|e| NookError::Database(e.to_string()))?
        {
            VaultStoreIdentity::Assigned(store_id) => Ok(store_id),
            VaultStoreIdentity::Unassigned => Err(NookError::Database(
                "Vault YAML is missing store_id.".to_owned(),
            )),
        }
    }
}

impl NookDatabase {
    pub(crate) fn label_from_yaml(content: &str) -> Result<VaultName, NookError> {
        nook_core::VaultFormatDocument::new(content)
            .name()
            .map_err(|error| NookError::Database(error.to_string()))
    }
}

impl NookDatabase {
    pub(crate) fn default_registry_label(store_id: &str) -> String {
        nook_core::VaultStoreIdentity::default_name_for_store_id(store_id)
    }
}

impl NookDatabase {
    pub(crate) async fn load_vault_registry() -> Result<VaultRegistry, NookError> {
        let raw = NookDatabase::idb_get_string(VAULT_REGISTRY_KEY).await?;
        let StoredStringRecord::Stored(json) = raw else {
            return Ok(VaultRegistry::default());
        };
        VaultRegistry::decode(&json)
    }
}

impl VaultRegistry {
    pub(in crate::storage) fn decode(json: &str) -> Result<Self, NookError> {
        let registry: Self = serde_json::from_str(json)
            .map_err(|_| NookError::IndexedDb("Vault registry parse error".to_owned()))?;
        for entry in &registry.vaults {
            if nook_core::StoreId::parse(&entry.store_id)?.as_str() != entry.store_id {
                return Err(NookError::IndexedDb("Invalid registry store ID".to_owned()));
            }
            RegistryLabelUpdate::validated_label(&entry.label)?;
        }
        Ok(registry)
    }
}

impl NookDatabase {
    async fn save_vault_registry(registry: &VaultRegistry) -> Result<(), NookError> {
        let json = serde_json::to_string(registry)
            .map_err(|e| NookError::IndexedDb(format!("Vault registry serialize error: {e}")))?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: VAULT_REGISTRY_KEY,
            value: &json,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn get_active_vault_id() -> Result<ActiveVaultScope, NookError> {
        Ok(
            match NookDatabase::idb_get_string(ACTIVE_VAULT_KEY).await? {
                StoredStringRecord::Stored(store_id) => ActiveVaultScope::StoreId(store_id),
                StoredStringRecord::MissingKey => ActiveVaultScope::Unselected,
            },
        )
    }
}

impl NookDatabase {
    pub(crate) async fn set_active_vault_id(store_id: &str) -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: ACTIVE_VAULT_KEY,
            value: store_id,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn clear_active_vault_id() -> Result<(), NookError> {
        NookDatabase::idb_delete_key(ACTIVE_VAULT_KEY).await
    }
}

impl NookDatabase {
    async fn is_pending_new_local_vault() -> Result<bool, NookError> {
        Ok(matches!(
            NookDatabase::idb_get_string(PENDING_NEW_LOCAL_VAULT_KEY).await?,
            StoredStringRecord::Stored(_)
        ))
    }
}

impl NookDatabase {
    pub(crate) async fn prepare_new_local_vault_slot() -> Result<(), NookError> {
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: PENDING_NEW_LOCAL_VAULT_KEY,
            value: "1",
        })
        .await
    }
}

impl NookDatabase {
    async fn clear_pending_new_local_vault() -> Result<(), NookError> {
        NookDatabase::idb_delete_key(PENDING_NEW_LOCAL_VAULT_KEY).await
    }
}

impl NookDatabase {
    pub(crate) fn upsert_registry_entry(request: UpsertRegistryEntryRequest<'_>) {
        let UpsertRegistryEntryRequest {
            registry,
            store_id,
            label,
            touch_unlock,
        } = request;
        let now = if touch_unlock {
            VaultUnlockHistory::Unlocked(NookDatabase::chrono_lite_now())
        } else {
            VaultUnlockHistory::NeverUnlocked
        };
        if let Some(entry) = registry
            .vaults
            .iter_mut()
            .find(|entry| entry.store_id == store_id)
        {
            if let RegistryLabelUpdate::Set(text) = label {
                entry.label = text.to_owned();
            }
            if touch_unlock {
                entry.last_unlocked_at = now;
            }
            return;
        }
        registry.vaults.push(VaultRegistryEntry {
            store_id: store_id.to_owned(),
            label: match label {
                RegistryLabelUpdate::PreserveOrDefault => {
                    NookDatabase::default_registry_label(store_id)
                }
                RegistryLabelUpdate::Set(text) => text.to_owned(),
            },
            last_unlocked_at: now,
        });
    }
}

impl NookDatabase {
    fn chrono_lite_now() -> nook_core::IsoTimestamp {
        IsoTimestamp::from_trusted(Date::new_0().to_iso_string().into())
    }
}

impl NookDatabase {
    pub(crate) async fn list_vault_registry_entries() -> Result<Vec<VaultRegistryEntry>, NookError>
    {
        Ok(NookDatabase::load_vault_registry().await?.vaults)
    }
}

impl NookDatabase {
    pub(crate) async fn load_vault_blob(store_id: &str) -> Result<VaultSnapshotLookup, NookError> {
        Ok(
            match NookDatabase::idb_get_string(&NookDatabase::vault_blob_key(store_id)).await? {
                StoredStringRecord::Stored(content) => VaultSnapshotLookup::Stored(content),
                StoredStringRecord::MissingKey => VaultSnapshotLookup::NotStored,
            },
        )
    }
}

impl NookDatabase {
    pub(crate) async fn save_vault_blob(
        request: SaveVaultBlobRequest<'_>,
    ) -> Result<(), NookError> {
        request
            .save_with_label(RegistryLabelUpdate::PreserveOrDefault)
            .await
    }
}

impl SaveVaultBlobRequest<'_> {
    pub(crate) async fn save_with_label(
        self,
        label: RegistryLabelUpdate<'_>,
    ) -> Result<(), NookError> {
        let SaveVaultBlobRequest { store_id, content } = self;
        nook_core::VaultFormatDocument::new(content).validate_for_storage()?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &NookDatabase::vault_blob_key(store_id),
            value: content,
        })
        .await?;
        let mut registry = NookDatabase::load_vault_registry().await?;
        NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
            registry: &mut registry,
            store_id,
            label,
            touch_unlock: true,
        });
        NookDatabase::save_vault_registry(&registry).await?;
        NookDatabase::set_active_vault_id(store_id).await?;
        NookDatabase::clear_pending_new_local_vault().await
    }
}

impl NookDatabase {
    /// Seed encrypted advisory data without touching any established catalog.
    pub(crate) async fn seed_secret_search_catalog_if_empty(
        request: SeedSecretSearchCatalogRequest<'_>,
    ) -> Result<(), NookError> {
        const BUCKET_COUNT: u8 = nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT;
        let store_id = request.store_id;
        let key_for = |bucket| {
            let key = Self::secret_search_bucket_key(SecretSearchBucketKeyRequest::Write {
                store_id,
                bucket,
            });
            serde_wasm_bindgen::to_value(&key).map_err(|_| {
                NookError::IndexedDb("Failed to encode catalog bucket key.".to_owned())
            })
        };
        let range = rexie::KeyRange::bound(&key_for(0)?, &key_for(BUCKET_COUNT - 1)?, None, None)
            .map_err(|_| NookError::IndexedDb("Invalid catalog key range.".to_owned()))?;
        let writes = request
            .buckets
            .iter()
            .map(|entry| {
                let bucket = u8::from(entry.bucket);
                if bucket >= BUCKET_COUNT {
                    return Err(NookError::IndexedDb(
                        "Invalid catalog bucket id.".to_owned(),
                    ));
                }
                let key = key_for(bucket)?;
                let value =
                    serde_wasm_bindgen::to_value(entry.ciphertext.as_str()).map_err(|_| {
                        NookError::IndexedDb(
                            "Failed to encode encrypted catalog bucket.".to_owned(),
                        )
                    })?;
                Ok((value, Some(key)))
            })
            .collect::<Result<Vec<_>, NookError>>()?;
        let rexie = Self::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|_| NookError::IndexedDb("Failed to open catalog transaction.".to_owned()))?;
        let store = transaction
            .store("vault")
            .map_err(|_| NookError::IndexedDb("Failed to open catalog store.".to_owned()))?;
        let established =
            store.count(Some(range)).await.map_err(|_| {
                NookError::IndexedDb("Failed to check catalog presence.".to_owned())
            })? > 0;
        if !established && store.add_all(writes.into_iter()).await.is_err() {
            drop(transaction.abort().await);
            return Err(NookError::IndexedDb(
                "Failed to seed encrypted catalog buckets.".to_owned(),
            ));
        }
        let result = transaction
            .done()
            .await
            .map_err(|_| NookError::IndexedDb("Failed to commit catalog seed.".to_owned()))?;
        if !result.is_committed() {
            return Err(NookError::IndexedDb("Catalog seed was aborted.".to_owned()));
        }
        Ok(())
    }

    pub(crate) async fn load_secret_search_catalog_buckets(
        store_id: &str,
    ) -> Result<Vec<(u8, String)>, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadOnly)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        let mut buckets = Vec::new();
        for bucket in 0..nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            let key =
                NookDatabase::secret_search_bucket_key(SecretSearchBucketKeyRequest::Existing {
                    store_id,
                    bucket,
                });
            let id_key = serde_wasm_bindgen::to_value(&key)
                .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
            let value = store
                .get(id_key)
                .await
                .map_err(|e| NookError::IndexedDb(format!("Get error: {e:?}")))?;
            if let Some(value) = value.filter(|value| !value.is_undefined() && !value.is_null()) {
                let ciphertext = serde_wasm_bindgen::from_value(value)
                    .map_err(|e| NookError::IndexedDb(format!("Deserialization error: {e:?}")))?;
                buckets.push((bucket, ciphertext));
            }
        }
        transaction
            .done()
            .await
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(buckets)
    }
}

impl NookDatabase {
    pub(crate) async fn save_secret_search_catalog_buckets(
        request: SaveSecretSearchCatalogBucketsRequest<'_>,
    ) -> Result<(), NookError> {
        let SaveSecretSearchCatalogBucketsRequest { store_id, writes } = request;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Transaction error: {e:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|e| NookError::IndexedDb(format!("Store error: {e:?}")))?;
        for mutation in writes {
            let bucket = mutation.bucket();
            if bucket >= nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
                return Err(NookError::IndexedDb(format!(
                    "Secret search bucket {bucket} is out of range."
                )));
            }
            let key = NookDatabase::secret_search_bucket_key(SecretSearchBucketKeyRequest::Write {
                store_id,
                bucket,
            });
            let id_key = serde_wasm_bindgen::to_value(&key)
                .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
            match mutation {
                SecretSearchBucketMutation::Write { ciphertext, .. } => {
                    let value = serde_wasm_bindgen::to_value(ciphertext)
                        .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
                    store
                        .put(&value, Some(&id_key))
                        .await
                        .map_err(|e| NookError::IndexedDb(format!("Put error: {e:?}")))?;
                }
                SecretSearchBucketMutation::Delete { .. } => {
                    store
                        .delete(id_key)
                        .await
                        .map_err(|e| NookError::IndexedDb(format!("Delete error: {e:?}")))?;
                }
            }
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| NookError::IndexedDb(format!("Transaction done error: {e:?}")))?;
        Ok(())
    }
}

impl NookDatabase {
    pub(crate) async fn load_from_indexed_db() -> Result<VaultSnapshotLookup, NookError> {
        if NookDatabase::is_pending_new_local_vault().await? {
            return Ok(VaultSnapshotLookup::NotStored);
        }

        let active = NookDatabase::get_active_vault_id().await?;
        let store_id = match active {
            ActiveVaultScope::StoreId(store_id) if !store_id.trim().is_empty() => store_id,
            ActiveVaultScope::StoreId(_) | ActiveVaultScope::Unselected => {
                return Ok(VaultSnapshotLookup::NotStored);
            }
        };
        NookDatabase::load_vault_blob(&store_id).await
    }
}

impl NookDatabase {
    pub(crate) async fn save_to_indexed_db(content: &str) -> Result<(), NookError> {
        if content.trim().is_empty() {
            return Err(NookError::Database(
                "Refusing to persist empty vault blob.".to_owned(),
            ));
        }
        let store_id = NookDatabase::store_id_from_yaml(content)?;
        NookDatabase::save_vault_blob(SaveVaultBlobRequest {
            store_id: &store_id,
            content,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn set_local_vault_label(
        request: SetLocalVaultLabelRequest<'_>,
    ) -> Result<(), NookError> {
        let SetLocalVaultLabelRequest { store_id, label } = request;
        let trimmed = RegistryLabelUpdate::validated_label(label)?;
        let mut registry = NookDatabase::load_vault_registry().await?;
        if !registry
            .vaults
            .iter()
            .any(|entry| entry.store_id == store_id)
        {
            return Err(NookError::Database(format!(
                "Vault {store_id} is not registered on this device."
            )));
        }
        NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
            registry: &mut registry,
            store_id,
            label: RegistryLabelUpdate::Set(trimmed),
            touch_unlock: false,
        });
        if let VaultSnapshotLookup::Stored(content) =
            NookDatabase::load_vault_blob(store_id).await?
        {
            let document = nook_core::VaultFormatDocument::new(&content);
            let named = document.rename_in_place(&nook_core::VaultLabelUpdate {
                store_id,
                name: trimmed,
            })?;
            nook_core::VaultFormatDocument::new(named.as_str()).validate_for_storage()?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: &NookDatabase::vault_blob_key(store_id),
                value: named.as_str(),
            })
            .await?;
        }
        NookDatabase::save_vault_registry(&registry).await
    }
}

impl NookDatabase {
    pub(crate) async fn switch_active_vault(store_id: &str) -> Result<(), NookError> {
        let registry = NookDatabase::load_vault_registry().await?;
        if !registry
            .vaults
            .iter()
            .any(|entry| entry.store_id == store_id)
        {
            return Err(NookError::Database(format!(
                "Vault {store_id} is not registered on this device."
            )));
        }
        NookDatabase::clear_pending_new_local_vault().await?;
        NookDatabase::set_active_vault_id(store_id).await
    }
}

impl NookDatabase {
    pub(crate) async fn import_vault_blob(
        request: ImportVaultBlobRequest<'_>,
    ) -> Result<String, NookError> {
        let ImportVaultBlobRequest { content } = request;
        let store_id = NookDatabase::store_id_from_yaml(content)?;
        NookDatabase::save_vault_blob(SaveVaultBlobRequest {
            store_id: &store_id,
            content,
        })
        .await?;
        if let VaultName::Named(label) = NookDatabase::label_from_yaml(content)? {
            let mut registry = NookDatabase::load_vault_registry().await?;
            NookDatabase::upsert_registry_entry(UpsertRegistryEntryRequest {
                registry: &mut registry,
                store_id: &store_id,
                label: RegistryLabelUpdate::Set(&label),
                touch_unlock: false,
            });
            NookDatabase::save_vault_registry(&registry).await?;
        }
        Ok(store_id)
    }
}

/// Whether a vault may be removed from this browser's registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocalVaultRemoval {
    /// The entry was dropped; the vault's local data may be deleted.
    Removed,
    /// This browser has no such vault.
    NotRegistered,
    /// The vault is the active one (open, or chosen to unlock); another vault
    /// must become active before it can be removed.
    Active,
}

/// Named values required by `NookDatabase::remove_registry_entry`.
pub(crate) struct RemoveRegistryEntryRequest<'a> {
    pub(crate) registry: &'a mut VaultRegistry,
    pub(crate) store_id: &'a str,
    pub(crate) active: &'a ActiveVaultScope,
}

impl NookDatabase {
    /// Drop a vault from the registry unless it is unknown or active. The
    /// registry is left unchanged when the removal is refused.
    pub(crate) fn remove_registry_entry(
        request: RemoveRegistryEntryRequest<'_>,
    ) -> LocalVaultRemoval {
        let RemoveRegistryEntryRequest {
            registry,
            store_id,
            active,
        } = request;
        if !registry
            .vaults
            .iter()
            .any(|entry| entry.store_id == store_id)
        {
            return LocalVaultRemoval::NotRegistered;
        }
        if matches!(active, ActiveVaultScope::StoreId(active_id) if active_id == store_id) {
            return LocalVaultRemoval::Active;
        }
        registry.vaults.retain(|entry| entry.store_id != store_id);
        LocalVaultRemoval::Removed
    }
}

impl NookDatabase {
    /// Remove a vault from this browser only: its encrypted snapshot, search
    /// catalog and event log, then its registry entry. Copies on sync
    /// providers and other devices stay, so it can be imported again. The
    /// active vault is refused.
    pub(crate) async fn remove_local_vault(store_id: &str) -> Result<(), NookError> {
        let mut registry = NookDatabase::load_vault_registry().await?;
        let active = NookDatabase::get_active_vault_id().await?;
        match NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id,
            active: &active,
        }) {
            LocalVaultRemoval::NotRegistered => {
                return Err(NookError::Database(format!(
                    "Vault {store_id} is not registered on this device."
                )));
            }
            LocalVaultRemoval::Active => {
                return Err(NookError::Database(format!(
                    "Vault {store_id} is the active vault; switch to another vault before removing it."
                )));
            }
            LocalVaultRemoval::Removed => {}
        }
        NookDatabase::delete_local_vault_data(store_id).await?;
        NookDatabase::save_vault_registry(&registry).await
    }
}

impl NookDatabase {
    /// Drop this browser's copy of a vault the keyring deleted everywhere.
    /// Nothing to do when it is not stored here; an active copy stops being
    /// active, since the vault no longer exists to open.
    pub(crate) async fn forget_vault_removed_from_keyring(store_id: &str) -> Result<(), NookError> {
        let mut registry = NookDatabase::load_vault_registry().await?;
        let active = NookDatabase::get_active_vault_id().await?;
        if matches!(&active, ActiveVaultScope::StoreId(active_id) if active_id == store_id) {
            NookDatabase::clear_active_vault_id().await?;
        }
        match NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
            registry: &mut registry,
            store_id,
            active: &ActiveVaultScope::Unselected,
        }) {
            LocalVaultRemoval::NotRegistered | LocalVaultRemoval::Active => Ok(()),
            LocalVaultRemoval::Removed => {
                NookDatabase::delete_local_vault_data(store_id).await?;
                NookDatabase::save_vault_registry(&registry).await
            }
        }
    }
}

impl NookDatabase {
    /// A vault's encrypted snapshot, search catalog and event log here.
    pub(super) fn local_vault_cache_keys(store_id: &str) -> Vec<String> {
        let mut keys = vec![NookDatabase::vault_blob_key(store_id)];
        for bucket in 0..nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            keys.push(NookDatabase::secret_search_bucket_key(
                SecretSearchBucketKeyRequest::Existing { store_id, bucket },
            ));
        }
        keys
    }

    async fn delete_local_vault_data(store_id: &str) -> Result<(), NookError> {
        let keys = Self::local_vault_cache_keys(store_id);
        let key_refs = keys.iter().map(String::as_str).collect::<Vec<_>>();
        NookDatabase::idb_delete_keys(&key_refs).await?;
        NookDatabase::clear_local_event_store(store_id).await
    }
}
