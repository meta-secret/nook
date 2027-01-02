#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Apple Passwords and Safari export admission into typed plaintext secrets.
mod archive;
mod records;
use super::import_support::archive::{ArchiveError, CsvExport, CsvExportError, EntryError};
use super::import_support::csv_reader::CsvIssuerError;
use crate::SecretValue;
use archive::SafariArchive;
pub use records::ApplePasswordsCsvInput;
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display, strum::EnumString)]
#[strum(ascii_case_insensitive)]
pub enum ApplePasswordsColumn {
    Title,
    #[strum(serialize = "URL")]
    Url,
    Username,
    Password,
}

#[derive(Debug, Error)]
pub enum ApplePasswordsArchiveError {
    #[error("expected UTF-8 CSV or a Safari browsing-data ZIP archive")]
    InvalidText(#[source] CsvExportError),
    #[error("invalid export contents")]
    InvalidContents(#[source] CsvExportError),
}

#[derive(Debug, Error)]
pub enum ApplePasswordsImportError {
    #[error("The Apple Passwords or Safari export is too large to import safely.")]
    ExportTooLarge(#[source] CsvExportError),
    #[error("The Apple Passwords CSV export is too large to import safely.")]
    CsvTooLarge(#[source] CsvExportError),
    #[error("The Apple Passwords CSV contains too many rows to import safely.")]
    TooManyRecords,
    #[error("This Safari browsing-data archive does not contain a passwords CSV export.")]
    MissingPasswordsFile,
    #[error("This is not a valid Safari browsing-data ZIP archive: {0}")]
    InvalidArchive(#[from] ApplePasswordsArchiveError),
    #[error("This is not an Apple Passwords CSV export. The {0} column is missing.")]
    MissingColumn(ApplePasswordsColumn),
    #[error("The Apple Passwords CSV is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
    #[error("The bundled authenticator issuer catalog is invalid: {0}")]
    InvalidIssuerCatalog(#[from] CsvIssuerError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplePasswordsImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// Borrow original ZIP or CSV bytes until import planning completes.
/// ```
/// use nook_core::ApplePasswordsExportInput;
/// let plan = ApplePasswordsExportInput::from(b"Title,URL,Username,Password\n".as_slice()).plan()?;
/// assert!(plan.items.is_empty());
/// # Ok::<(), nook_core::ApplePasswordsImportError>(())
/// ```
/// ```compile_fail,E0502
/// use nook_core::ApplePasswordsExportInput;
/// let mut bytes = Vec::new();
/// let input = ApplePasswordsExportInput::from(bytes.as_slice());
/// bytes.clear();
/// let _ = input.plan();
/// ```
/// ```compile_fail,E0599
/// use nook_core::ApplePasswordsExportInput;
/// let input = ApplePasswordsExportInput::from(b"".as_slice());
/// let duplicate = input.clone();
/// ```
/// ```compile_fail,E0382
/// use nook_core::ApplePasswordsExportInput;
/// let input = ApplePasswordsExportInput::from(b"".as_slice());
/// let _ = input.plan();
/// let _ = input.plan();
/// ```
#[derive(derive_more::From)]
pub struct ApplePasswordsExportInput<'a> {
    bytes: &'a [u8],
}
impl ApplePasswordsExportInput<'_> {
    pub fn plan(self) -> Result<ApplePasswordsImportPlan, ApplePasswordsImportError> {
        match CsvExport::try_from(self.bytes)? {
            CsvExport::Archive(archive) => SafariArchive::from(archive).plan(),
            CsvExport::Standalone(csv) => {
                records::CheckedApplePasswordsCsv::try_from(csv)?.collect()
            }
        }
    }
}
impl From<CsvExportError> for ApplePasswordsImportError {
    fn from(error: CsvExportError) -> Self {
        match error {
            CsvExportError::Archive(ArchiveError::TooLarge) => Self::ExportTooLarge(error),
            CsvExportError::CsvTooLarge(_)
            | CsvExportError::Entry(EntryError::TooLarge | EntryError::Size(_)) => {
                Self::CsvTooLarge(error)
            }
            CsvExportError::InvalidText(_) => ApplePasswordsArchiveError::InvalidText(error).into(),
            CsvExportError::Archive(ArchiveError::Invalid(_))
            | CsvExportError::Entry(
                EntryError::Invalid(_) | EntryError::Read(_) | EntryError::Missing { .. },
            ) => ApplePasswordsArchiveError::InvalidContents(error).into(),
        }
    }
}
#[cfg(test)]
pub(super) mod tests {
    use super::{
        ApplePasswordsArchiveError, ApplePasswordsCsvInput, ApplePasswordsExportInput,
        ApplePasswordsImportError,
    };
    use crate::LoginSecret;
    use crate::{SecretValue, TotpAlgorithm, TotpDigits, TotpPeriod};
    use std::io::Cursor;

    #[test]
    fn invalid_standalone_text_keeps_the_csv_and_utf8_causes() -> anyhow::Result<()> {
        use std::{error::Error as _, str::Utf8Error};

        let Err(error) = ApplePasswordsExportInput::from(b"private-marker\xff".as_slice()).plan()
        else {
            anyhow::bail!("invalid CSV was accepted");
        };
        let archive = error
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing Safari error"))?;
        let csv = archive
            .source()
            .ok_or_else(|| anyhow::anyhow!("missing CSV error"))?;
        assert!(csv.source().is_some_and(|source| source.is::<Utf8Error>()));
        assert!(!format!("{error:?}").contains("private-marker"));
        Ok(())
    }

    #[test]
    fn imports_login_notes_title_and_authenticator() -> anyhow::Result<()> {
        let csv = concat!(
            "Title,URL,Username,Password,Notes,OTPAuth\n",
            "\"Example, Inc\",https://example.com/login,alice@example.com,secret,",
            "\"Recovery, information\",",
            "\"otpauth://totp/Example%3Aalice%40example.com?",
            "secret=JBSWY3DPEHPK3PXP&issuer=Example&algorithm=SHA256&digits=8&period=45\"\n"
        );

        let plan = ApplePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(plan.items.len(), 2);
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "https://example.com/login".to_owned(),
                username: "alice@example.com".to_owned(),
                password: "secret".to_owned(),
                notes: "Recovery, information\n\n## Apple Passwords\n- title: Example, Inc"
                    .to_owned(),
            })
        );
        let Some(SecretValue::Authenticator(authenticator)) = plan.items.get(1) else {
            panic!("expected authenticator");
        };
        assert_eq!(authenticator.issuer, "Example");
        assert_eq!(authenticator.account, "alice@example.com");
        assert_eq!(authenticator.algorithm, TotpAlgorithm::Sha256);
        assert_eq!(authenticator.digits, TotpDigits::Eight);
        assert_eq!(authenticator.period, TotpPeriod::try_from(45)?);
        Ok(())
    }

    #[test]
    fn supports_bom_reordered_headers_and_optional_columns() -> anyhow::Result<()> {
        let csv = "\u{feff}Password,Username,URL,Title\n\"  sécret 🔑  \",alice,,Example\n";

        let plan = ApplePasswordsExportInput::from(csv.as_bytes()).plan()?;

        assert_eq!(plan.source_count, 1.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "Example".to_owned(),
                username: "alice".to_owned(),
                password: "  sécret 🔑  ".to_owned(),
                notes: String::new(),
            })]
        );
        Ok(())
    }

    #[test]
    fn skips_empty_rows_and_invalid_otp_without_losing_the_login() -> anyhow::Result<()> {
        let csv = concat!(
            "Title,URL,Username,Password,Notes,OTPAuth\n",
            "Example,https://example.com,alice,secret,,not-an-otp-uri\n",
            ",,,,,\n"
        );

        let plan = ApplePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.skipped_unsupported, 2.into());
        Ok(())
    }

    #[test]
    fn imports_an_otp_only_row_without_creating_an_empty_login() -> anyhow::Result<()> {
        let csv = concat!(
            "Title,URL,Username,Password,Notes,OTPAuth\n",
            "Example,https://example.com,alice,,,",
            "\"otpauth://totp/Example%3Aalice?",
            "secret=JBSWY3DPEHPK3PXP&issuer=Example\"\n"
        );

        let plan = ApplePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.items.len(), 1);
        assert!(matches!(
            plan.items.first(),
            Some(SecretValue::Authenticator(_))
        ));
        assert_eq!(plan.skipped_unsupported, 1.into());
        Ok(())
    }

    pub(super) struct SafariZipFixture<'a> {
        pub(super) entries: &'a [(&'a str, &'a [u8])],
    }
    impl SafariZipFixture<'_> {
        pub(super) fn build(self) -> anyhow::Result<Vec<u8>> {
            use std::io::Write;

            use zip::CompressionMethod;
            use zip::ZipWriter;
            use zip::write::SimpleFileOptions;

            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, data) in self.entries {
                writer.start_file(*name, options)?;
                writer.write_all(data)?;
            }
            Ok(writer.finish()?.into_inner())
        }
    }
    #[test]
    fn imports_safari_browsing_data_zip_passwords_csv() -> anyhow::Result<()> {
        let csv = concat!(
            "Title,URL,Username,Password,Notes,OTPAuth\n",
            "Safari Example,https://safari.example,alice,secret,from safari,\n"
        );
        let zip = SafariZipFixture {
            entries: &[
                (
                    "Accounts.csv",
                    b"Title,URL,Username,Password\nOther,,bob,ignored\n",
                ),
                ("Bookmarks.html", b"<html></html>"),
                ("Passwords.csv", csv.as_bytes()),
                ("PaymentCards.json", br#"{"payment_cards":[]}"#),
            ],
        }
        .build()?;

        let plan = ApplePasswordsExportInput::from(zip.as_slice()).plan()?;

        assert_eq!(plan.source_count, 1.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "https://safari.example".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: "from safari\n\n## Apple Passwords\n- title: Safari Example".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn accepts_localized_csv_name_when_headers_match_apple_passwords() -> anyhow::Result<()> {
        let csv = "Title,URL,Username,Password\nExample,https://example.com,alice,secret\n";
        let zip = SafariZipFixture {
            entries: &[("Пароли.csv", csv.as_bytes())],
        }
        .build()?;

        let plan = ApplePasswordsExportInput::from(zip.as_slice()).plan()?;
        assert_eq!(plan.items.len(), 1);
        Ok(())
    }

    #[test]
    fn distinguishes_non_utf8_text_from_a_malformed_zip() {
        assert!(matches!(
            ApplePasswordsExportInput::from(b"\xff".as_slice()).plan(),
            Err(ApplePasswordsImportError::InvalidArchive(
                ApplePasswordsArchiveError::InvalidText(_)
            ))
        ));
        assert!(matches!(
            ApplePasswordsExportInput::from(b"PK\x03\x04".as_slice()).plan(),
            Err(ApplePasswordsImportError::InvalidArchive(
                ApplePasswordsArchiveError::InvalidContents(_)
            ))
        ));
    }

    #[test]
    fn rejects_zip_without_passwords_csv() -> anyhow::Result<()> {
        let missing = SafariZipFixture {
            entries: &[("Bookmarks.html", b"<html></html>")],
        }
        .build()?;
        assert!(matches!(
            ApplePasswordsExportInput::from(missing.as_slice()).plan(),
            Err(ApplePasswordsImportError::MissingPasswordsFile)
        ));

        Ok(())
    }
}
