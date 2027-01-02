//! Password-only KDBX and provider-specific CSV imports.
mod admission;
mod database;
mod failure;

use super::import_support::csv_reader::BoundedCsv;
use crate::{
    KeePassXcCsvInput, KeeperCsvInput, SecretImportSourceRecordCount,
    SecretImportUnsupportedRecordCount, SecretValue,
};
use admission::AdmittedDatabase;
use keepass::{Database, DatabaseKey};
use std::cmp::Ordering;
use thiserror::Error;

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

#[derive(
    Debug, Clone, Copy, Error, PartialEq, Eq, serde::Serialize, serde::Deserialize, tsify::Tsify,
)]
#[serde(rename_all = "camelCase")]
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

use PasswordManagerImportFailure as ErrorKind;
pub use failure::PasswordManagerImportFailure;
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
        if let Ordering::Less = prefix.len().cmp(&size.min(Self::PREFIX_LENGTH)) {
            return Err(ErrorKind::Invalid);
        }
        match prefix.first_chunk() {
            Some(&Self::DATABASE_MAGIC) => match size {
                0..=AdmittedDatabase::MAX_FILE => Ok(()),
                _ => Err(ErrorKind::TooLarge),
            },
            _ => BoundedCsv::check_size(size).map_err(Into::into),
        }
    }

    pub fn plan(self) -> Result<PasswordManagerImportPlan, ErrorKind> {
        AdmittedExport::try_from(self)?.plan()
    }
}

enum AdmittedExport<'a> {
    Database {
        database: AdmittedDatabase<'a>,
        password: &'a str,
    },
    Keeper(KeeperCsvInput<'a>),
    KeePassXc(KeePassXcCsvInput<'a>),
}
impl<'a> TryFrom<PasswordManagerExport<'a>> for AdmittedExport<'a> {
    type Error = ErrorKind;
    fn try_from(input: PasswordManagerExport<'a>) -> Result<Self, ErrorKind> {
        if let Some(&PasswordManagerExport::DATABASE_MAGIC) = input.bytes.first_chunk() {
            return Ok(Self::Database {
                database: AdmittedDatabase::try_from(input.bytes)?,
                password: input.password,
            });
        }
        BoundedCsv::check_size(input.bytes.len())?;
        let csv = str::from_utf8(input.bytes)?;
        Ok(match input.source {
            PasswordManagerSource::Keeper => Self::Keeper(KeeperCsvInput::from(csv)),
            PasswordManagerSource::KeePassXc => Self::KeePassXc(KeePassXcCsvInput::from(csv)),
        })
    }
}
impl AdmittedExport<'_> {
    fn plan(self) -> Result<PasswordManagerImportPlan, ErrorKind> {
        match self {
            Self::Database { database, password } => {
                PasswordManagerImportPlan::try_from(database.open(password)?)
            }
            Self::Keeper(csv) => {
                let plan = csv.plan()?;
                Ok(PasswordManagerImportPlan {
                    items: plan.items,
                    source_count: plan.source_count,
                    skipped_unsupported: plan.skipped_unsupported,
                })
            }
            Self::KeePassXc(csv) => {
                let plan = csv.plan()?;
                Ok(PasswordManagerImportPlan {
                    items: plan.items,
                    source_count: plan.source_count,
                    skipped_unsupported: plan.skipped_unsupported,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeePassXcImportError;
    use keepass::{config::KdfConfig, db::fields};

    const PASSWORD: &str = "synthetic-migration";
    struct Fixture;
    impl Fixture {
        fn make() -> anyhow::Result<Vec<u8>> {
            let mut db = Database::new();
            db.config.kdf_config = KdfConfig::Aes { rounds: 100 };
            let mut root = db.root_mut();
            let mut login = root.add_entry();
            login.set_unprotected(fields::TITLE, "Migration login");
            login.set_unprotected(fields::USERNAME, "demo-user");
            login.set_unprotected(fields::URL, "https://example.com");
            login.set_protected(fields::PASSWORD, "synthetic-login");
            let mut note = root.add_entry();
            note.set_unprotected(fields::TITLE, "Migration note");
            note.set_unprotected(fields::NOTES, "Synthetic note body");
            let mut encrypted = Vec::new();
            db.save(&mut encrypted, DatabaseKey::new().with_password(PASSWORD))?;
            Ok(encrypted)
        }
    }

    const FILE: &[u8] = include_bytes!("../../tests/fixtures/password-migration.kdbx");

    #[test]
    fn malformed_csv_keeps_its_safe_cause_and_public_refusal() -> anyhow::Result<()> {
        use std::{error::Error as _, str::Utf8Error};

        let Err(error) = Fixture::import(b"private-marker,\xff", "") else {
            anyhow::bail!("invalid UTF-8 was accepted");
        };
        assert!(error.source().is_some_and(|cause| cause.is::<Utf8Error>()));
        assert_eq!(error.to_string(), "Invalid password manager export.");
        assert!(!format!("{error:?}").contains("private-marker"));
        let Err(error) = Fixture::import(b"Group,Title,Username\n", "") else {
            anyhow::bail!("missing columns were accepted");
        };
        assert!(
            error
                .source()
                .is_some_and(|cause| cause.is::<KeePassXcImportError>())
        );
        assert_eq!(error.to_string(), "Invalid password manager export.");
        Ok(())
    }

    #[test]
    fn authenticated_logins_and_notes_import_from_either_provider() -> anyhow::Result<()> {
        for source in [
            PasswordManagerSource::Keeper,
            PasswordManagerSource::KeePassXc,
        ] {
            for bytes in [FILE, &Fixture::make()?] {
                let result = PasswordManagerExport {
                    source,
                    bytes,
                    password: PASSWORD,
                }
                .plan()?;
                assert_eq!(result.source_count, 2.into());
                assert_eq!(result.skipped_unsupported, 0.into());
                assert!(result.items.iter().any(|entry|matches!(entry,SecretValue::Login(login) if login.password=="synthetic-login" && login.username=="demo-user")));
                assert!(result.items.iter().any(|entry|matches!(entry,SecretValue::SecureNote(note) if note.title=="Migration note")));
            }
        }
        Ok(())
    }

    impl Fixture {
        fn import(bytes: &[u8], password: &str) -> Result<PasswordManagerImportPlan, ErrorKind> {
            PasswordManagerExport {
                source: PasswordManagerSource::KeePassXc,
                bytes,
                password,
            }
            .plan()
        }
        fn replace(before: &[u8], after: &[u8]) -> anyhow::Result<Vec<u8>> {
            let offset = FILE
                .windows(before.len())
                .position(|window| window == before)
                .ok_or_else(|| anyhow::anyhow!("fixture field missing"))?;
            let mut copy = FILE.to_vec();
            copy.get_mut(offset..offset + before.len())
                .ok_or_else(|| anyhow::anyhow!("fixture too short"))?
                .copy_from_slice(after);
            Ok(copy)
        }
    }

    #[test]
    fn passwords_and_integrity_fail_closed_without_returning_partial_entries() -> anyhow::Result<()>
    {
        assert!(matches!(
            Fixture::import(FILE, ""),
            Err(ErrorKind::PasswordRequired)
        ));
        assert!(matches!(
            Fixture::import(FILE, "synthetic-wrong"),
            Err(ErrorKind::UnlockFailed(_))
        ));
        let mut changed = FILE.to_vec();
        *changed
            .get_mut(FILE.len() - 37)
            .ok_or_else(|| anyhow::anyhow!("empty fixture"))? ^= 1;
        assert!(matches!(
            Fixture::import(&changed, PASSWORD),
            Err(ErrorKind::UnlockFailed(_))
        ));
        let shortened = FILE
            .get(..FILE.len() - 36)
            .ok_or_else(|| anyhow::anyhow!("empty fixture"))?;
        assert!(matches!(
            Fixture::import(shortened, PASSWORD),
            Err(ErrorKind::Invalid)
        ));
        let mut trailing = FILE.to_vec();
        trailing.push(0);
        assert!(matches!(
            Fixture::import(&trailing, PASSWORD),
            Err(ErrorKind::Invalid)
        ));
        Ok(())
    }

    #[test]
    fn cost_version_and_size_are_admitted_before_password_use() -> anyhow::Result<()> {
        let expensive = Fixture::replace(&100_u64.to_le_bytes(), &u64::MAX.to_le_bytes())?;
        assert!(matches!(
            Fixture::import(&expensive, ""),
            Err(ErrorKind::CostTooHigh)
        ));
        let old = Fixture::replace(&[1, 0, 4, 0, 2, 16], &[1, 0, 3, 0, 2, 16])?;
        assert!(matches!(
            Fixture::import(&old, ""),
            Err(ErrorKind::Unsupported)
        ));
        let mut big = FILE.to_vec();
        big.resize(64 * 1024 + 1, 0);
        assert!(matches!(
            Fixture::import(&big, ""),
            Err(ErrorKind::TooLarge)
        ));
        Ok(())
    }

    #[test]
    fn uncompressed_argon_database_skips_recycle_bin_and_reports_unmapped_data()
    -> anyhow::Result<()> {
        use keepass::{config::CompressionConfig, db::Value};
        let mut db = Database::new();
        db.config.compression_config = CompressionConfig::None;
        let KdfConfig::Argon2 { version, .. } = db.config.kdf_config else {
            anyhow::bail!("unexpected upstream default key derivation");
        };
        db.config.kdf_config = KdfConfig::Argon2id {
            iterations: 2,
            memory: 1024 * 1024,
            parallelism: 2,
            version,
        };
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected(fields::TITLE, "Example");
        entry.set_protected(fields::PASSWORD, "  synthetic secret  ");
        entry.set_protected("Unmapped", "private");
        entry.add_attachment("synthetic.txt", Value::unprotected(vec![1, 2, 3]));
        let mut recycled = root.add_group();
        recycled
            .add_group()
            .add_entry()
            .set_unprotected(fields::TITLE, "Discarded");
        db.meta.recyclebin_uuid = Some(recycled.id().uuid());
        let mut bytes = Vec::new();
        db.save(&mut bytes, DatabaseKey::new().with_password(PASSWORD))?;
        let result = Fixture::import(&bytes, PASSWORD)?;
        assert_eq!(result.source_count, 1.into());
        assert_eq!(result.skipped_unsupported, 2.into());
        assert!(
            matches!(result.items.as_slice(), [SecretValue::Login(login)] if login.password=="  synthetic secret  " && !login.notes.contains("private"))
        );
        Ok(())
    }

    #[test]
    fn provider_csv_detection_does_not_require_a_password() -> anyhow::Result<()> {
        for (source, bytes) in [
            (
                PasswordManagerSource::Keeper,
                "Title,Login,Password,Website Address,Notes\nTitle,demo,synthetic,https://example.com,notes\n",
            ),
            (
                PasswordManagerSource::KeePassXc,
                "Group,Title,Username,Password,URL,Notes\nFolder,Title,demo,synthetic,https://example.com,notes\n",
            ),
        ] {
            let plan = PasswordManagerExport {
                source,
                bytes: bytes.as_bytes(),
                password: "",
            }
            .plan()?;
            assert!(
                matches!(plan.items.as_slice(),[SecretValue::Login(login)] if login.username=="demo")
            );
        }
        Ok(())
    }

    #[test]
    fn browser_prefix_check_matches_full_file_limits() {
        assert!(matches!(
            PasswordManagerExport::check_file_size(&[3, 217, 162, 154], 16 * 1024 * 1024 + 1),
            Err(ErrorKind::TooLarge)
        ));
        assert!(matches!(
            PasswordManagerExport::check_file_size(b"Name", BoundedCsv::MAX_BYTES + 1),
            Err(ErrorKind::CsvTooLarge(_))
        ));
        assert!(PasswordManagerExport::check_file_size(b"Name", BoundedCsv::MAX_BYTES).is_ok());
        assert!(matches!(
            PasswordManagerExport::check_file_size(&[], BoundedCsv::MAX_BYTES),
            Err(ErrorKind::Invalid)
        ));
    }
}
