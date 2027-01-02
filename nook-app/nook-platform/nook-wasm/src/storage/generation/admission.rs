//! Admit only current core records and browser-owned metadata during generation changes.
use super::{
    NookDatabase, NookError, SimpleGeneration, VaultGenerationImage, VaultGenerationStore,
    VaultGenerationValue,
};
use crate::storage::StorageError;
use crate::storage::indexed_db::{VAULT_REGISTRY_KEY, VaultRegistry};
use crate::storage::keyring::{
    KeyringReconciliationStore, LocalKeyringRecovery, PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
    PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis,
};
use js_sys::{Array, JsString};
use wasm_bindgen::JsCast;

impl SimpleGeneration {
    // Reject unknown rows before requesting their values or clearing a prior
    // candidate. Both operations run in the same transaction as the key scan.
    pub(super) fn migration_keys(
        store: VaultGenerationStore,
        keys: &Array,
    ) -> Result<Vec<String>, NookError> {
        keys.iter()
            .map(|key| {
                let key = key
                    .dyn_into::<JsString>()
                    .map_err(|_value| StorageError::GenerationKey)?;
                let name = Self::text(&key)?;
                if store == VaultGenerationStore::Vault {
                    NookDatabase::check_vault_key(&name)?;
                }
                Ok(name)
            })
            .collect()
    }

    pub(super) fn validate_image(image: &VaultGenerationImage) -> Result<(), NookError> {
        image
            .validate_migration()
            .map_err(StorageError::Migration)?;
        Self::validate_pending_rows(image)
    }

    pub(super) fn validate_pending_rows(image: &VaultGenerationImage) -> Result<(), NookError> {
        for (key, row) in image.rows(VaultGenerationStore::Vault) {
            NookDatabase::check_vault_key(key)?;
            if key == VAULT_REGISTRY_KEY {
                VaultRegistry::try_from(Self::journal_text(row)?)?;
            } else if key == PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY {
                LocalKeyringRecovery::try_from(Self::journal_text(row)?)?;
            } else if key == PENDING_SIMPLE_GENESIS_KEY {
                PendingSimpleGenesis::try_from(Self::journal_text(row)?)?.validate_for_storage()?;
            } else if KeyringReconciliationStore::matches_key(key) {
                KeyringReconciliationStore::validate_transfer(key, Self::journal_text(row)?)?;
            } else if NookDatabase::is_sentinel_row(key) {
                NookDatabase::validate_sentinel_row(key, Self::journal_text(row)?)?;
            }
        }
        Ok(())
    }

    fn journal_text(row: &VaultGenerationValue) -> Result<&str, NookError> {
        match row {
            VaultGenerationValue::Text(text) => Ok(text),
            VaultGenerationValue::Bytes(_) | VaultGenerationValue::TextList(_) => {
                Err(Self::failure())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY;
    use std::collections::BTreeMap;

    #[test]
    fn staging_rejects_unknown_keys_and_unreadable_journals() -> anyhow::Result<()> {
        for key in [
            "unknown_vault_row",
            VAULT_REGISTRY_KEY,
            PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            PENDING_SIMPLE_GENESIS_KEY,
            "pending_identity_reconciliation_v2:store_requestvlt1",
            SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
            "sentinel_genesis_share_catalog",
            "sentinel_genesis_share:store_requestvlt1:0123456789abcdef",
        ] {
            let mut stores = VaultGenerationStore::ALL
                .into_iter()
                .map(|store| (store, Vec::new()))
                .collect::<BTreeMap<_, _>>();
            stores.insert(
                VaultGenerationStore::Vault,
                vec![(
                    key.to_owned(),
                    VaultGenerationValue::Text("unprotected".to_owned()),
                )],
            );
            let image = VaultGenerationImage::try_from(stores)?;
            assert!(SimpleGeneration::validate_pending_rows(&image).is_err());
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::super::{
        COMMITTED_LOCATOR, GenerationCopy, GenerationRoute, GenerationState, MigrationChoice,
        MigrationDecision, MigrationTarget, VaultGenerationFormat, browser_tests::BrowserFixture,
    };
    use super::*;
    use rexie::TransactionMode;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn matching_locator_cannot_activate_or_replace_an_unsupported_stage() -> anyhow::Result<()>
    {
        for (key, value) in [
            ("device_access_profile", r#"{"version":0}"#),
            (
                PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
                r#"{"has_remaining_local_identities":false}"#,
            ),
            (
                VAULT_REGISTRY_KEY,
                r#"{"vaults":[{"store_id":"store_abcdefghijk"}]}"#,
            ),
        ] {
            let candidate = BrowserFixture::database().await?;
            let source = BrowserFixture::database().await?;
            let empty = SimpleGeneration::snapshot(&source).await?;
            BrowserFixture::route()?
                .seal(GenerationCopy {
                    source: &source,
                    target: &candidate,
                    original: &empty,
                })
                .await?;
            BrowserFixture::put(&candidate, key, value).await?;
            let stale = SimpleGeneration::snapshot(&candidate).await?;
            let tx = source.transaction(&["projections"], TransactionMode::ReadWrite)?;
            tx.store("projections")?
                .add(
                    &serde_wasm_bindgen::to_value(&stale.fingerprint()).map_err(|source| {
                        crate::storage::error::StoreOperation::GenerationVerify.failed(source)
                    })?,
                    Some(&JsString::from(COMMITTED_LOCATOR)),
                )
                .await?;
            SimpleGeneration::finish(tx).await?;
            let route = GenerationRoute::between(
                VaultGenerationFormat::Baseline,
                VaultGenerationFormat::Isolated,
            )?;
            assert!(
                route
                    .decide(MigrationDecision {
                        source: &source,
                        destination: MigrationTarget::Staged(&candidate),
                        choice: MigrationChoice::Upgrade,
                    })
                    .await
                    .is_err()
            );
            assert!(
                BrowserFixture::route()?
                    .seal(GenerationCopy {
                        source: &source,
                        target: &candidate,
                        original: &empty
                    })
                    .await
                    .is_err()
            );
            stale.verify(&SimpleGeneration::snapshot(&candidate).await?)?;
            assert!(SimpleGeneration::durable_state(&candidate).await? == GenerationState::Staged);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn unknown_vault_row_blocks_copy_and_restaging_without_erasure() -> anyhow::Result<()> {
        let candidate = BrowserFixture::database().await?;
        let source = BrowserFixture::database().await?;
        let empty = SimpleGeneration::snapshot(&source).await?;
        BrowserFixture::route()?
            .seal(GenerationCopy {
                source: &source,
                target: &candidate,
                original: &empty,
            })
            .await?;
        BrowserFixture::put(&candidate, "unknown_row", "preserved").await?;
        assert!(SimpleGeneration::snapshot(&candidate).await.is_err());
        assert!(
            BrowserFixture::route()?
                .seal(GenerationCopy {
                    source: &source,
                    target: &candidate,
                    original: &empty
                })
                .await
                .is_err()
        );
        let tx = candidate.transaction(&["vault"], TransactionMode::ReadOnly)?;
        let value = tx.store("vault")?.get("unknown_row".into()).await?;
        assert_eq!(
            value.and_then(|row| row.as_string()).as_deref(),
            Some("preserved")
        );
        assert!(tx.done().await?.is_committed());
        Ok(())
    }
}
