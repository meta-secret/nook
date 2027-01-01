//! Estimate the aggregate hint size before projecting an encrypted import's metadata.

use crate::{EncodedSearchCatalogHint, ImportedSearchCatalogRow, ImportedSearchCatalogRowSource};
use nook_auth2::ArmoredRecordSize;
use std::cmp::Ordering;

pub enum ImportCatalogMode {
    Disabled,
    Collect,
}

pub enum ImportCatalog {
    Disabled,
    Rows(Vec<ImportedSearchCatalogRow>),
}

pub(super) enum ImportCatalogBuilder {
    Disabled,
    Collecting {
        rows: Vec<ImportedSearchCatalogRow>,
        remaining: ArmoredRecordSize,
    },
}

impl From<ImportCatalogMode> for ImportCatalogBuilder {
    fn from(mode: ImportCatalogMode) -> Self {
        match mode {
            ImportCatalogMode::Disabled => Self::Disabled,
            ImportCatalogMode::Collect => Self::Collecting {
                rows: Vec::new(),
                remaining: EncodedSearchCatalogHint::MAX_BYTES.into(),
            },
        }
    }
}

impl ImportCatalogBuilder {
    #[must_use]
    pub(super) fn record(self, source: ImportedSearchCatalogRowSource<'_>) -> Self {
        // Reserve the digest and HMAC fields. The sealed envelope has its own exact limit.
        const ROW_OVERHEAD_BYTES: usize = 128;
        let Self::Collecting {
            mut rows,
            remaining,
        } = self
        else {
            return Self::Disabled;
        };
        let cost =
            ArmoredRecordSize::from(source.ciphertext).saturating_add(ROW_OVERHEAD_BYTES.into());
        if let Ordering::Greater = cost.cmp(&remaining) {
            return Self::Disabled;
        }
        rows.push(ImportedSearchCatalogRow::from(source));
        Self::Collecting {
            rows,
            remaining: remaining.saturating_sub(cost),
        }
    }
}

impl From<ImportCatalogBuilder> for ImportCatalog {
    fn from(builder: ImportCatalogBuilder) -> Self {
        match builder {
            ImportCatalogBuilder::Disabled => Self::Disabled,
            ImportCatalogBuilder::Collecting { rows, .. } => Self::Rows(rows),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoginSecret, SecretId, SecretPayloadYaml, SecretValue, SymmetricKey, VaultCrypto};

    #[test]
    fn encrypted_catalog_budget_accepts_two_thousand_typical_logins_then_bounds_total()
    -> anyhow::Result<()> {
        const LOGIN_COUNT: usize = 2_000;
        let key = SymmetricKey::parse(&"ab".repeat(32))?;
        let crypto = VaultCrypto::new(&key)?;
        let value = SecretValue::Login(LoginSecret {
            website_url: "https://signin.example.test/app/login".to_owned(),
            username: "user-0001@example.test".to_owned(),
            password: "synthetic-placeholder".to_owned(),
            notes: "Imported login with a representative note.".to_owned(),
        });
        let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&value)?)?;
        let mut catalog = ImportCatalogBuilder::from(ImportCatalogMode::Collect);
        for index in 0..LOGIN_COUNT {
            let id = SecretId::parse(&format!("secret_budget{index:05}"))?;
            catalog = catalog.record(ImportedSearchCatalogRowSource {
                id: &id,
                value: &value,
                ciphertext: &ciphertext,
            });
        }
        let ImportCatalogBuilder::Collecting { rows, .. } = catalog else {
            anyhow::bail!("representative bulk login import exceeded the catalog budget");
        };
        assert_eq!(rows.len(), LOGIN_COUNT);
        // Allow exactly one observed row without allocating thousands more.
        let catalog = ImportCatalogBuilder::Collecting {
            rows,
            remaining: ArmoredRecordSize::from(&ciphertext).saturating_add(128.into()),
        };
        let id = SecretId::parse("secret_budgetextra")?;
        let source = ImportedSearchCatalogRowSource {
            id: &id,
            value: &value,
            ciphertext: &ciphertext,
        };
        let catalog = catalog.record(source);
        assert!(matches!(
            &catalog,
            ImportCatalogBuilder::Collecting {
                remaining,
                ..
            } if *remaining == ArmoredRecordSize::from(0)
        ));
        let catalog = catalog.record(source);
        assert!(matches!(&catalog, ImportCatalogBuilder::Disabled));
        assert!(matches!(
            catalog.record(source),
            ImportCatalogBuilder::Disabled
        ));
        Ok(())
    }
}
