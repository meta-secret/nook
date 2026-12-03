//! Password-only KDBX and provider-specific CSV imports.
mod admission;
mod database;

use super::import_support::MAX_CSV_BYTES;
use crate::{
    KeePassXcCsvInput, KeePassXcImportError, KeeperCsvInput, KeeperImportError,
    SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount, SecretValue,
};
use admission::AdmittedDatabase;
use keepass::{Database, DatabaseKey};
use thiserror::Error;

#[cfg(test)]
mod database_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordManagerSource {
    Keeper,
    KeePassXc,
}

pub struct PasswordManagerExport<'a> {
    pub source: PasswordManagerSource,
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the original KDBX database or provider CSV bytes"
        )
    )]
    pub bytes: &'a [u8],
    pub password: &'a str,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PasswordManagerImportError {
    #[error("This database requires a password.")]
    PasswordRequired,
    #[error("The password is incorrect or the database is damaged.")]
    UnlockFailed,
    #[error("The database exceeds the safe import size.")]
    TooLarge,
    #[error("The CSV exceeds the safe import size.")]
    CsvTooLarge,
    #[error("The database key derivation cost exceeds the safe import limit.")]
    CostTooHigh,
    #[error("Use a password-only KDBX 4.0 or 4.1 database.")]
    Unsupported,
    #[error("Invalid password manager export.")]
    Invalid,
}

pub struct PasswordManagerImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: SecretImportSourceRecordCount,
    pub skipped_unsupported: SecretImportUnsupportedRecordCount,
}

use PasswordManagerImportError as ErrorKind;
impl PasswordManagerExport<'_> {
    const DATABASE_MAGIC: [u8; 4] = [0x03, 0xd9, 0xa2, 0x9a];
    pub const PREFIX_LENGTH: usize = Self::DATABASE_MAGIC.len();

    /// Initial file admission before a browser reads the entire file.
    /// The compression mode is checked separately once the header is available.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: checks the original export file prefix and byte length before reading"
        )
    )]
    pub fn check_file_size(prefix: &[u8], size: usize) -> Result<(), ErrorKind> {
        if prefix.len() < size.min(Self::PREFIX_LENGTH) {
            return Err(ErrorKind::Invalid);
        }
        if prefix.starts_with(&Self::DATABASE_MAGIC) {
            if size > admission::MAX_FILE {
                return Err(ErrorKind::TooLarge);
            }
        } else if size > MAX_CSV_BYTES {
            return Err(ErrorKind::CsvTooLarge);
        }
        Ok(())
    }

    pub fn plan(self) -> Result<PasswordManagerImportPlan, ErrorKind> {
        Self::check_file_size(self.bytes, self.bytes.len())?;
        if self.bytes.starts_with(&Self::DATABASE_MAGIC) {
            return AdmittedDatabase::check(self.bytes)?.open(self.password);
        }
        let csv = str::from_utf8(self.bytes).map_err(|_| ErrorKind::Invalid)?;
        match self.source {
            PasswordManagerSource::Keeper => {
                let plan = KeeperCsvInput::new(csv)
                    .plan()
                    .map_err(|error| match error {
                        KeeperImportError::CsvTooLarge | KeeperImportError::TooManyRecords => {
                            ErrorKind::CsvTooLarge
                        }
                        _ => ErrorKind::Invalid,
                    })?;
                Ok(PasswordManagerImportPlan {
                    items: plan.items,
                    source_count: plan.source_count,
                    skipped_unsupported: plan.skipped_unsupported,
                })
            }
            PasswordManagerSource::KeePassXc => {
                let plan = KeePassXcCsvInput::new(csv)
                    .plan()
                    .map_err(|error| match error {
                        KeePassXcImportError::CsvTooLarge
                        | KeePassXcImportError::TooManyRecords => ErrorKind::CsvTooLarge,
                        _ => ErrorKind::Invalid,
                    })?;
                Ok(PasswordManagerImportPlan {
                    items: plan.items,
                    source_count: plan.source_count,
                    skipped_unsupported: plan.skipped_unsupported,
                })
            }
        }
    }
}
