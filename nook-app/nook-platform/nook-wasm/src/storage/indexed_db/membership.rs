//! Publish membership and retire the local data it owned in one transaction.
//! Otherwise a failed cleanup loses the old grants that authorize a retry.

use super::local_vault::{LocalVaultRemoval, RemoveRegistryEntryRequest};
use super::{
    ACTIVE_VAULT_KEY, ReadStringRecordRequest, StoredStringRecord, VAULT_REGISTRY_KEY,
    VaultRegistry,
};
use crate::storage::event_db::STORE_PROJECTIONS;
use crate::storage::identity_log::STORE_EVENTS;
use crate::{NookDatabase, NookError};
use nook_core::{ActiveVaultScope, StoreId};
use rexie::{Rexie, Store, Transaction, TransactionMode};

pub(crate) struct MembershipTransaction {
    transaction: Transaction,
    pub(crate) vault: Store,
    pub(crate) events: Store,
}

impl MembershipTransaction {
    pub(crate) fn new(db: &Rexie) -> Result<Self, NookError> {
        let transaction = db
            .transaction(
                &["vault", STORE_EVENTS, STORE_PROJECTIONS],
                TransactionMode::ReadWrite,
            )
            .map_err(|error| Self::error(&error))?;
        let vault = transaction
            .store("vault")
            .map_err(|error| Self::error(&error))?;
        let events = transaction
            .store(STORE_EVENTS)
            .map_err(|error| Self::error(&error))?;
        Ok(Self {
            transaction,
            vault,
            events,
        })
    }

    fn error(error: &rexie::Error) -> NookError {
        NookError::IndexedDb(format!("Membership transaction error: {error:?}"))
    }

    pub(crate) async fn finish(
        self,
        publication: Result<Vec<StoreId>, NookError>,
    ) -> Result<(), NookError> {
        let result = match publication {
            Ok(removed) => self.retire(&removed).await,
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            // A Rust error alone does not cancel earlier IndexedDB requests.
            drop(self.transaction.abort().await);
            return Err(error);
        }
        if !self
            .transaction
            .done()
            .await
            .map_err(|error| Self::error(&error))?
            .is_committed()
        {
            return Err(NookError::IndexedDb(
                "Membership update was aborted.".to_owned(),
            ));
        }
        Ok(())
    }

    async fn read(&self, key: &str) -> Result<StoredStringRecord, NookError> {
        NookDatabase::read_string_record(ReadStringRecordRequest {
            store: &self.vault,
            key,
            context: "Vault cleanup",
        })
        .await
    }

    async fn retire(&self, removed: &[StoreId]) -> Result<(), NookError> {
        if removed.is_empty() {
            return Ok(());
        }
        let projections = self
            .transaction
            .store(STORE_PROJECTIONS)
            .map_err(|error| Self::error(&error))?;
        let active = self.read(ACTIVE_VAULT_KEY).await?;
        let mut registry: VaultRegistry = match self.read(VAULT_REGISTRY_KEY).await? {
            StoredStringRecord::MissingKey => VaultRegistry::default(),
            StoredStringRecord::Stored(raw) => serde_json::from_str(&raw)
                .map_err(|error| NookError::Serialization(error.to_string()))?,
        };
        let mut changed = false;
        for removed_id in removed {
            let store_id = removed_id.as_str();
            if matches!(&active, StoredStringRecord::Stored(id) if id == store_id) {
                self.vault
                    .delete(ACTIVE_VAULT_KEY.into())
                    .await
                    .map_err(|error| Self::error(&error))?;
            }
            let removal = NookDatabase::remove_registry_entry(RemoveRegistryEntryRequest {
                registry: &mut registry,
                store_id,
                active: &ActiveVaultScope::Unselected,
            });
            if !matches!(removal, LocalVaultRemoval::Removed) {
                continue;
            }
            changed = true;
            for key in NookDatabase::local_vault_cache_keys(store_id) {
                self.vault
                    .delete(key.into())
                    .await
                    .map_err(|error| Self::error(&error))?;
            }
            NookDatabase::clear_event_rows(&self.events, store_id).await?;
            for key in [
                NookDatabase::heads_key(store_id),
                NookDatabase::epoch_key(store_id),
            ] {
                projections
                    .delete(key.into())
                    .await
                    .map_err(|error| Self::error(&error))?;
            }
        }
        if changed {
            let encoded = serde_json::to_string(&registry)
                .map_err(|error| NookError::Serialization(error.to_string()))?;
            self.vault
                .put(&encoded.into(), Some(&VAULT_REGISTRY_KEY.into()))
                .await
                .map_err(|error| Self::error(&error))?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::IdbPutStringRequest;
    use crate::manager::NookVaultManager;
    use crate::storage::event_db::EventDbSaveHeads;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn membership_cleanup_rolls_back_prior_writes_and_retries_together() -> anyhow::Result<()>
    {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let owned = StoreId::generate()?;
        let other = StoreId::generate()?;
        let key = NookDatabase::vault_blob_key(owned.as_str());
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &key,
            value: "encrypted test blob",
        })
        .await?;
        NookDatabase::set_active_vault_id(owned.as_str()).await?;
        NookDatabase::save_heads(EventDbSaveHeads {
            store_id: owned.as_str(),
            heads: &["head".to_owned()],
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: VAULT_REGISTRY_KEY,
            value: "invalid registry",
        })
        .await?;
        let db = NookDatabase::open_nook_database().await?;
        let update = MembershipTransaction::new(&db)?;
        // Simulate a successful directory write followed by a Rust error
        // while retiring the old grants, after IndexedDB accepted the write.
        update
            .vault
            .put(&"new".into(), Some(&"test-publication".into()))
            .await
            .map_err(|error| MembershipTransaction::error(&error))?;
        assert!(update.finish(Ok(vec![owned.clone()])).await.is_err());
        assert!(matches!(
            NookDatabase::idb_get_string("test-publication").await?,
            StoredStringRecord::MissingKey
        ));
        assert!(matches!(
            NookDatabase::idb_get_string(&key).await?,
            StoredStringRecord::Stored(_)
        ));
        let registry = serde_json::json!({"vaults": [{"store_id": owned.as_str()}, {"store_id": other.as_str()}]}).to_string();
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: VAULT_REGISTRY_KEY,
            value: &registry,
        })
        .await?;
        MembershipTransaction::new(&db)?
            .finish(Ok(vec![owned.clone()]))
            .await?;
        assert!(matches!(
            NookDatabase::idb_get_string(&key).await?,
            StoredStringRecord::MissingKey
        ));
        assert!(NookDatabase::load_heads(owned.as_str()).await?.is_empty());
        assert!(matches!(
            NookDatabase::get_active_vault_id().await?,
            ActiveVaultScope::Unselected
        ));
        let remaining = NookDatabase::load_vault_registry().await?;
        assert_eq!(remaining.vaults.len(), 1);
        assert!(
            remaining
                .vaults
                .first()
                .is_some_and(|entry| entry.store_id == other.as_str())
        );
        drop(db);
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        Ok(())
    }
}
