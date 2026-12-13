//! Verify pending journals before a candidate database receives or activates them.
use super::{
    NookDatabase, NookError, SimpleGeneration, VaultGenerationImage, VaultGenerationStore,
    VaultGenerationValue,
};
use crate::storage::event_db::SIGNING_SEED_KEY;
use crate::storage::identity_record::{
    IdentityReconciliationStore, PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis,
};

impl SimpleGeneration {
    pub(super) fn validate_pending_rows(image: &VaultGenerationImage) -> Result<(), NookError> {
        for (key, row) in image.rows(VaultGenerationStore::Vault) {
            if key == SIGNING_SEED_KEY {
                return Err(Self::failure());
            }
            if key == PENDING_SIMPLE_GENESIS_KEY {
                PendingSimpleGenesis::decode(Self::journal_text(row)?)?.validate_for_storage()?;
            } else if IdentityReconciliationStore::matches_key(key) {
                IdentityReconciliationStore::validate_transfer(key, Self::journal_text(row)?)?;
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
    fn staging_rejects_standalone_signers_and_unreadable_journals() -> anyhow::Result<()> {
        for key in [
            SIGNING_SEED_KEY,
            PENDING_SIMPLE_GENESIS_KEY,
            "pending_identity_reconciliation_v1:retired",
            "pending_identity_reconciliation_v2:current",
            SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
            "sentinel_genesis_share_catalog",
            "sentinel_genesis_share:store:device",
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
            let image = VaultGenerationImage::from_stores(stores)?;
            assert!(SimpleGeneration::validate_pending_rows(&image).is_err());
        }
        Ok(())
    }
}
