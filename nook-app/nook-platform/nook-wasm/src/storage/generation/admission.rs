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
