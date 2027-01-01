use super::{
    ACTIVE_VAULT_KEY, Date, IsoTimestamp, NookError, PENDING_NEW_LOCAL_VAULT_KEY, TransactionMode,
    VAULT_REGISTRY_KEY, VaultName, VaultRegistry, VaultRegistryEntry, VaultStoreIdentity,
};
use super::{VaultCacheKey, VaultUnlockHistory};
use crate::storage::indexed_db::StoredStringRecord;
use crate::{IdbPutStringRequest, NookDatabase, SecretSearchBucketKeyRequest};
use nook_core::{ActiveVaultScope, VaultFormatDocument};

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

pub(super) enum RegistryUpdate<'a> {
    Description {
        store_id: &'a str,
        label: RegistryLabelUpdate<'a>,
    },
    Unlocked {
        store_id: &'a str,
        label: RegistryLabelUpdate<'a>,
        timestamp: IsoTimestamp,
    },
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
        match VaultFormatDocument::from(content)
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
        VaultFormatDocument::from(content)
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
        VaultRegistry::try_from(json.as_str())
    }
}

impl TryFrom<&str> for VaultRegistry {
    type Error = NookError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        let registry: Self = serde_json::from_str(json)
            .map_err(|_| NookError::IndexedDb("Vault registry parse error".to_owned()))?;
        for entry in &registry.vaults {
            nook_core::StoreId::parse(&entry.store_id)?;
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

impl VaultRegistry {
    pub(super) fn upsert(mut self, update: RegistryUpdate<'_>) -> Self {
        let (store_id, label, history) = match update {
            RegistryUpdate::Description { store_id, label } => {
                (store_id, label, VaultUnlockHistory::NeverUnlocked)
            }
            RegistryUpdate::Unlocked {
                store_id,
                label,
                timestamp,
            } => (store_id, label, VaultUnlockHistory::Unlocked(timestamp)),
        };
        if let Some(entry) = self
            .vaults
            .iter_mut()
            .find(|entry| entry.store_id == store_id)
        {
            if let RegistryLabelUpdate::Set(text) = label {
                entry.label = text.to_owned();
            }
            if let VaultUnlockHistory::Unlocked(_) = history {
                entry.last_unlocked_at = history;
            }
            return self;
        }
        self.vaults.push(VaultRegistryEntry {
            store_id: store_id.to_owned(),
            label: match label {
                RegistryLabelUpdate::PreserveOrDefault => {
                    NookDatabase::default_registry_label(store_id)
                }
                RegistryLabelUpdate::Set(text) => text.to_owned(),
            },
            last_unlocked_at: history,
        });
        self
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
        VaultFormatDocument::from(content).validate_for_storage()?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &NookDatabase::vault_blob_key(store_id),
            value: content,
        })
        .await?;
        let registry =
            NookDatabase::load_vault_registry()
                .await?
                .upsert(RegistryUpdate::Unlocked {
                    store_id,
                    label,
                    timestamp: NookDatabase::chrono_lite_now(),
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
        VaultCacheKey::seed(request).await
    }
}

struct BucketChange<'a> {
    store: &'a rexie::Store,
    store_id: &'a nook_core::StoreId,
    mutation: &'a SecretSearchBucketMutation,
}

impl VaultCacheKey {
    #[cfg(test)]
    pub(super) fn assert_address(&self, expected: &str) {
        let Self(address) = self;
        assert_eq!(address, expected);
    }

    async fn seed(request: SeedSecretSearchCatalogRequest<'_>) -> Result<(), NookError> {
        const BUCKET_COUNT: u8 = nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT;
        let store_id = request.store_id;
        let key_for = |bucket| {
            let Self(key) = Self::from(SecretSearchBucketKeyRequest::Write { store_id, bucket });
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
        let rexie = NookDatabase::open_nook_database().await?;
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

    async fn load(self, store: &rexie::Store) -> Result<StoredStringRecord, NookError> {
        let Self(key) = self;
        let id_key = serde_wasm_bindgen::to_value(&key)
            .map_err(|e| NookError::IndexedDb(format!("Serialization error: {e:?}")))?;
        let value = store
            .get(id_key)
            .await
            .map_err(|e| NookError::IndexedDb(format!("Get error: {e:?}")))?;
        if let Some(value) = value.filter(|value| !value.is_undefined() && !value.is_null()) {
            let ciphertext = serde_wasm_bindgen::from_value(value)
                .map_err(|e| NookError::IndexedDb(format!("Deserialization error: {e:?}")))?;
            return Ok(StoredStringRecord::Stored(ciphertext));
        }
        Ok(StoredStringRecord::MissingKey)
    }

    async fn apply(change: BucketChange<'_>) -> Result<(), NookError> {
        let BucketChange {
            store,
            store_id,
            mutation,
        } = change;
        let (SecretSearchBucketMutation::Write { bucket, .. }
        | SecretSearchBucketMutation::Delete { bucket }) = *mutation;
        if bucket >= nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            return Err(NookError::IndexedDb(format!(
                "Secret search bucket {bucket} is out of range."
            )));
        }
        let Self(key) = Self::from(SecretSearchBucketKeyRequest::Write { store_id, bucket });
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
        Ok(())
    }
}

impl NookDatabase {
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
                VaultCacheKey::from(SecretSearchBucketKeyRequest::Existing { store_id, bucket });
            if let StoredStringRecord::Stored(ciphertext) = key.load(&store).await? {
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
            VaultCacheKey::apply(BucketChange {
                store: &store,
                store_id,
                mutation,
            })
            .await?;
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
        let registry = registry.upsert(RegistryUpdate::Description {
            store_id,
            label: RegistryLabelUpdate::Set(trimmed),
        });
        if let VaultSnapshotLookup::Stored(content) =
            NookDatabase::load_vault_blob(store_id).await?
        {
            let document = VaultFormatDocument::from(content.as_str());
            let named = document.rename_in_place(&nook_core::VaultLabelUpdate {
                store_id,
                name: trimmed,
            })?;
            VaultFormatDocument::from(&named).validate_for_storage()?;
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
            let registry =
                NookDatabase::load_vault_registry()
                    .await?
                    .upsert(RegistryUpdate::Description {
                        store_id: &store_id,
                        label: RegistryLabelUpdate::Set(&label),
                    });
            NookDatabase::save_vault_registry(&registry).await?;
        }
        Ok(store_id)
    }
}

#[derive(Clone, Copy)]
pub(super) struct LocalRemovalRequest<'a> {
    pub(super) store_id: &'a str,
    pub(super) active: &'a ActiveVaultScope,
}

#[derive(Debug)]
pub(super) enum LocalRemovalRefusal {
    NotRegistered(VaultRegistry),
    Active(VaultRegistry),
}

#[derive(Debug)]
pub(super) struct RemovedVault<'a> {
    store_id: &'a str,
    pub(super) remaining: VaultRegistry,
}

impl VaultRegistry {
    /// A local removal must never delete an active vault, even if the caller
    /// can also retire an unselected vault through membership reconciliation.
    pub(super) fn remove_local(
        self,
        request: LocalRemovalRequest<'_>,
    ) -> Result<RemovedVault<'_>, LocalRemovalRefusal> {
        if matches!(request.active, ActiveVaultScope::StoreId(id) if id == request.store_id)
            && self
                .vaults
                .iter()
                .any(|entry| entry.store_id == request.store_id)
        {
            return Err(LocalRemovalRefusal::Active(self));
        }
        self.unregister(request.store_id)
            .map_err(LocalRemovalRefusal::NotRegistered)
    }

    /// A signed keyring deletion retires an active vault too. The caller
    /// clears its active pointer before deleting the rows.
    pub(super) fn unregister(mut self, store_id: &str) -> Result<RemovedVault<'_>, Self> {
        let count = self.vaults.len();
        self.vaults.retain(|entry| entry.store_id != store_id);
        if count == self.vaults.len() {
            return Err(self);
        }
        Ok(RemovedVault {
            store_id,
            remaining: self,
        })
    }
}

impl RemovedVault<'_> {
    async fn persist(self) -> Result<(), NookError> {
        NookDatabase::delete_local_vault_data(self.store_id).await?;
        NookDatabase::save_vault_registry(&self.remaining).await
    }
}

impl NookDatabase {
    pub(crate) async fn remove_local_vault(store_id: &str) -> Result<(), NookError> {
        let registry = NookDatabase::load_vault_registry().await?;
        let active = NookDatabase::get_active_vault_id().await?;
        match registry.remove_local(LocalRemovalRequest {
            store_id,
            active: &active,
        }) {
            Err(LocalRemovalRefusal::NotRegistered(registry)) => {
                drop(registry);
                Err(NookError::Database(format!(
                    "Vault {store_id} is not registered on this device."
                )))
            }
            Err(LocalRemovalRefusal::Active(registry)) => {
                drop(registry);
                Err(NookError::Database(format!(
                    "Vault {store_id} is the active vault; switch to another vault before removing it."
                )))
            }
            Ok(removal) => removal.persist().await,
        }
    }

    pub(crate) async fn forget_vault_removed_from_keyring(store_id: &str) -> Result<(), NookError> {
        let registry = NookDatabase::load_vault_registry().await?;
        let active = NookDatabase::get_active_vault_id().await?;
        if matches!(&active, ActiveVaultScope::StoreId(active_id) if active_id == store_id) {
            NookDatabase::clear_active_vault_id().await?;
        }
        match registry.unregister(store_id) {
            Err(_) => Ok(()),
            Ok(removal) => removal.persist().await,
        }
    }
}

impl VaultCacheKey {
    pub(super) fn for_vault(store_id: &str) -> Vec<Self> {
        let mut keys = vec![Self(NookDatabase::vault_blob_key(store_id))];
        for bucket in 0..nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            keys.push(Self::from(SecretSearchBucketKeyRequest::Existing {
                store_id,
                bucket,
            }));
        }
        keys
    }

    pub(super) async fn delete_from(self, store: &rexie::Store) -> Result<(), rexie::Error> {
        let Self(key) = self;
        store.delete(key.into()).await
    }

    async fn delete_snapshot(store_id: &str) -> Result<(), NookError> {
        let keys = Self::for_vault(store_id);
        let key_refs = keys
            .iter()
            .map(|Self(key)| key.as_str())
            .collect::<Vec<_>>();
        NookDatabase::idb_delete_keys(&key_refs).await
    }
}

impl NookDatabase {
    async fn delete_local_vault_data(store_id: &str) -> Result<(), NookError> {
        VaultCacheKey::delete_snapshot(store_id).await?;
        NookDatabase::clear_local_event_store(store_id).await
    }
}
