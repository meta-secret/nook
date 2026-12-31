#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::session::SessionCatalogAvailability;
use super::{NookError, NookVaultManager, SearchCatalogRestore, SearchCatalogState};
use crate::storage::indexed_db::SecretSearchBucketMutation;
use crate::{NookDatabase, SaveSecretSearchCatalogBucketsRequest};
use nook_core::{AgeArmoredCiphertext, SearchCatalogBucketPayload, SecretSearchCatalog};
use secrecy::ExposeSecret;
use std::num::NonZeroU64;
use wasm_bindgen::prelude::wasm_bindgen;

pub(super) mod extension_hint;

impl SearchCatalogRestore {
    fn restore(buckets: Vec<(u8, String)>, crypto: &nook_core::VaultCrypto) -> Self {
        let mut catalog = SecretSearchCatalog::default();
        for (bucket, ciphertext) in buckets {
            let result = AgeArmoredCiphertext::parse(&ciphertext)
                .map_err(NookError::from)
                .and_then(|ciphertext| {
                    let mut plaintext = crypto.decrypt_value(&ciphertext)?;
                    let result = catalog.restore_bucket_json(bucket.into(), plaintext.as_str());
                    plaintext.zeroize_plaintext();
                    result.map_err(NookError::from)
                });
            if result.is_err() {
                tracing::warn!(
                    scope = "wasm-search",
                    action = "discard-catalog",
                    "discarding an invalid encrypted secret search catalog"
                );
                return Self::Rebuild;
            }
        }
        Self::Restored(catalog)
    }

    async fn load(store_id: &str, crypto: &nook_core::VaultCrypto) -> Self {
        match NookDatabase::load_secret_search_catalog_buckets(store_id).await {
            Ok(buckets) => Self::restore(buckets, crypto),
            Err(error) => {
                tracing::warn!(
                    scope = "wasm-search",
                    action = "load-catalog",
                    reason = ?nook_core::NookFailure::from(&error),
                    "encrypted secret search catalog is unavailable; rebuilding in memory"
                );
                Self::Rebuild
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::manager) enum CatalogChanges {
    #[default]
    Clean,
    Pending(PendingCatalogBuckets),
}

#[derive(Clone, Copy)]
pub(in crate::manager) struct PendingCatalogBuckets(NonZeroU64);

impl CatalogChanges {
    pub(in crate::manager) fn record(&mut self, bucket: nook_core::SecretSearchCatalogBucket) {
        let changed = 1_u64 << u8::from(bucket);
        let pending = match self {
            Self::Clean => changed,
            Self::Pending(buckets) => buckets.0.get() | changed,
        };
        if let Some(mask) = NonZeroU64::new(pending) {
            *self = Self::Pending(PendingCatalogBuckets(mask));
        }
    }

    fn acknowledge(&mut self, saved: PendingCatalogBuckets) {
        if let Self::Pending(pending) = self {
            *self = match NonZeroU64::new(pending.0.get() & !saved.0.get()) {
                Some(mask) => Self::Pending(PendingCatalogBuckets(mask)),
                None => Self::Clean,
            };
        }
    }
}

struct CatalogWriteSource<'a> {
    store_id: &'a nook_core::StoreId,
    catalog: &'a SecretSearchCatalog,
    crypto: &'a nook_core::VaultCrypto,
}

struct PreparedSearchCatalogWrite<'a> {
    store_id: &'a nook_core::StoreId,
    captured: PendingCatalogBuckets,
    writes: Vec<SecretSearchBucketMutation>,
}

impl PendingCatalogBuckets {
    fn prepare(
        self,
        source: CatalogWriteSource<'_>,
    ) -> Result<PreparedSearchCatalogWrite<'_>, NookError> {
        let CatalogWriteSource {
            store_id,
            catalog,
            crypto,
        } = source;
        let mut writes = Vec::new();
        for bucket in 0..nook_core::SECRET_SEARCH_CATALOG_BUCKET_COUNT {
            if self.0.get() & (1_u64 << bucket) == 0 {
                continue;
            }
            let mutation = match catalog.bucket_json(bucket.into())? {
                SearchCatalogBucketPayload::Json(json) => {
                    let ciphertext = crypto.encrypt_value(json.expose_secret())?;
                    SecretSearchBucketMutation::Write {
                        bucket,
                        ciphertext: ciphertext.as_str().to_owned(),
                    }
                }
                SearchCatalogBucketPayload::Empty => SecretSearchBucketMutation::Delete { bucket },
            };
            writes.push(mutation);
        }
        Ok(PreparedSearchCatalogWrite {
            store_id,
            captured: self,
            writes,
        })
    }
}

impl PreparedSearchCatalogWrite<'_> {
    async fn persist(self, changes: &mut CatalogChanges) -> Result<(), NookError> {
        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: self.store_id.as_str(),
            writes: &self.writes,
        })
        .await?;
        changes.acknowledge(self.captured);
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    pub(crate) async fn prepare_secret_search_catalog(&mut self) -> Result<(), NookError> {
        if self.vault.store_id.is_empty() {
            return Err(NookError::Database(
                "Vault store id is unavailable for search.".to_owned(),
            ));
        }
        let store_id = self.vault.store_id.clone();
        if matches!(
            self.vault.catalog_availability(),
            SessionCatalogAvailability::Restore
        ) {
            let vault_key = &self.vault.crypto.keys()?.secrets_key;
            let crypto = nook_core::VaultCrypto::for_search_catalog(vault_key)?;
            let restored = SearchCatalogRestore::load(&store_id, &crypto).await;
            self.vault.search_catalog = match restored {
                SearchCatalogRestore::Restored(catalog) => SearchCatalogState::Ready(catalog),
                SearchCatalogRestore::Rebuild => {
                    SearchCatalogState::Ready(SecretSearchCatalog::default())
                }
            };
            self.vault.search_catalog_store_id.clone_from(&store_id);
            self.vault.search_catalog_dirty = true;
        }

        if self.vault.search_catalog_dirty {
            let crypto = self.vault.crypto.get()?;
            let integrity_key = &self.vault.crypto.keys()?.secrets_key;
            let outcome = self.vault.search_catalog.get_mut()?.reconcile(
                &self.vault.meta.secrets,
                crypto,
                integrity_key,
            )?;
            self.vault.search_catalog_dirty = false;
            for bucket in outcome.changed_buckets() {
                self.vault.catalog_changes.record(bucket);
            }
            tracing::info!(
                scope = "wasm-search",
                action = "reconcile-catalog",
                added = usize::from(outcome.added),
                updated = usize::from(outcome.updated),
                removed = usize::from(outcome.removed),
                count = self.vault.meta.secrets.len(),
                "in-memory secret search catalog reconciled"
            );
        }

        if let CatalogChanges::Pending(pending) = self.vault.catalog_changes {
            let store_id = nook_core::StoreId::parse(&store_id)?;
            let prepared = pending.prepare(CatalogWriteSource {
                store_id: &store_id,
                crypto: self.vault.crypto.get()?,
                catalog: self.vault.search_catalog.get()?,
            })?;
            if let Err(error) = prepared.persist(&mut self.vault.catalog_changes).await {
                tracing::warn!(
                    scope = "wasm-search",
                    action = "save-catalog",
                    reason = ?nook_core::NookFailure::from(&error),
                    "encrypted secret search catalog could not be cached; continuing in memory"
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::VaultCryptoState;
    use nook_core::{SymmetricKey, VaultCrypto};
    use wasm_bindgen_test::wasm_bindgen_test;

    struct CatalogFixture {
        catalog: SecretSearchCatalog,
        crypto: VaultCrypto,
    }

    impl CatalogFixture {
        fn new() -> anyhow::Result<Self> {
            let key = SymmetricKey::parse(&"ab".repeat(32))?;
            Ok(Self {
                catalog: SecretSearchCatalog::default(),
                crypto: VaultCrypto::new(&key)?,
            })
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn malformed_ciphertext_and_bucket_json_require_rebuild() -> anyhow::Result<()> {
        let fixture = CatalogFixture::new()?;
        assert!(matches!(
            SearchCatalogRestore::restore(Vec::new(), &fixture.crypto),
            SearchCatalogRestore::Restored(_)
        ));
        let malformed_json = fixture.crypto.encrypt_value("invalid bucket json")?;
        for ciphertext in [
            "invalid ciphertext".to_owned(),
            malformed_json.as_str().to_owned(),
        ] {
            assert!(matches!(
                SearchCatalogRestore::restore(vec![(0, ciphertext)], &fixture.crypto),
                SearchCatalogRestore::Rebuild
            ));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn persistence_deletes_captured_buckets_and_retains_unrelated_pending_bits()
    -> anyhow::Result<()> {
        let fixture = CatalogFixture::new()?;
        let store_id = nook_core::StoreId::generate()?;
        let ciphertext = fixture.crypto.encrypt_value("{}")?.as_str().to_owned();
        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: store_id.as_str(),
            writes: &[
                SecretSearchBucketMutation::Write {
                    bucket: 1,
                    ciphertext: ciphertext.clone(),
                },
                SecretSearchBucketMutation::Write {
                    bucket: 3,
                    ciphertext: ciphertext.clone(),
                },
                SecretSearchBucketMutation::Write {
                    bucket: 5,
                    ciphertext: ciphertext.clone(),
                },
            ],
        })
        .await?;
        let mut changes = CatalogChanges::Clean;
        changes.record(1.into());
        changes.record(3.into());
        let CatalogChanges::Pending(captured) = changes else {
            anyhow::bail!("dirty buckets are missing");
        };
        let prepared = captured.prepare(CatalogWriteSource {
            store_id: &store_id,
            catalog: &fixture.catalog,
            crypto: &fixture.crypto,
        })?;
        changes.record(5.into());
        prepared.persist(&mut changes).await?;
        let CatalogChanges::Pending(remaining) = changes else {
            anyhow::bail!("an unrelated bucket was acknowledged");
        };
        let pending = remaining.prepare(CatalogWriteSource {
            store_id: &store_id,
            catalog: &fixture.catalog,
            crypto: &fixture.crypto,
        })?;
        assert!(matches!(
            pending.writes.as_slice(),
            [SecretSearchBucketMutation::Delete { bucket: 5 }]
        ));
        assert_eq!(
            NookDatabase::load_secret_search_catalog_buckets(store_id.as_str()).await?,
            vec![(5, ciphertext)]
        );
        pending.persist(&mut changes).await?;
        assert!(matches!(changes, CatalogChanges::Clean));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn manager_catalog_guards_rebuild_invalid_cache() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        assert!(manager.prepare_secret_search_catalog().await.is_err());

        let keys = nook_core::VaultKeys::generate()?;
        let store_id = nook_core::StoreId::generate()?;
        manager.vault.store_id = store_id.to_string();
        manager.vault.crypto = VaultCryptoState::unlock(keys)?;
        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: store_id.as_str(),
            writes: &[SecretSearchBucketMutation::Write {
                bucket: 0,
                ciphertext: "not-encrypted".to_owned(),
            }],
        })
        .await?;

        manager.prepare_secret_search_catalog().await?;
        assert!(manager.vault.search_catalog.is_ready());
        assert!(matches!(
            manager.vault.catalog_changes,
            CatalogChanges::Clean
        ));

        NookDatabase::save_secret_search_catalog_buckets(SaveSecretSearchCatalogBucketsRequest {
            store_id: store_id.as_str(),
            writes: &[SecretSearchBucketMutation::Delete { bucket: 0 }],
        })
        .await?;
        Ok(())
    }
}
