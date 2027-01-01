#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Dashlane CSV / CSV-ZIP conversion into Nook's typed plaintext secret model.
mod archive;
mod rows;
use crate::SecretValue;
use archive::DashlaneArchive;

use super::import_support::archive::{ArchiveError, CsvExport, CsvExportError};
use super::import_support::csv_reader::{MissingPasswordColumn, RequiredPasswordHeader};
use super::import_support::{CsvExportColumn, CsvHeaders};
use thiserror::Error;

/// Required headers across the supported Dashlane CSV categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum DashlaneColumn {
    Username,
    Password,
    Title,
    Note,
    Type,
}

impl DashlaneColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Username => headers.find(&["username"]),
            Self::Password => RequiredPasswordHeader::Standard(headers).find(),
            Self::Title => headers.find(&["title"]),
            Self::Note => headers.find(&["note"]),
            Self::Type => headers.find(&["type"]),
        }
    }

    fn require(self, headers: &CsvHeaders) -> Result<usize, DashlaneImportError> {
        self.find(headers)
            .required(DashlaneImportError::MissingColumn(self))
    }
}

// Credential title and note aliases do not apply to the required secure-note headers.
enum DashlaneOptionalColumn {
    Username2,
    Username3,
    CredentialTitle,
    CredentialNote,
    Url,
    Category,
    OtpSecret,
    OtpUrl,
    AccountName,
    AccountHolder,
    CardNumber,
    Code,
    ExpirationMonth,
    ExpirationYear,
    DocumentNumber,
    DocumentName,
    IssueDate,
    ExpirationDate,
    PlaceOfIssue,
    FirstName,
    MiddleName,
    LastName,
    DateOfBirth,
    ItemName,
    Address,
    AddressApartment,
    City,
    State,
    Zip,
    Country,
    AccountNumber,
    RoutingNumber,
    IssuingBank,
}

impl DashlaneOptionalColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Username2 => headers.find(&["username2"]),
            Self::Username3 => headers.find(&["username3"]),
            Self::CredentialTitle => headers.find(&["title", "name"]),
            Self::CredentialNote => headers.find(&["note", "notes"]),
            Self::Url => headers.find(&["url", "website"]),
            Self::Category => headers.find(&["category", "folder"]),
            Self::OtpSecret => headers.find(&["otpSecret", "otp_secret"]),
            Self::OtpUrl => headers.find(&["otpUrl", "otp_url"]),
            Self::AccountName => headers.find(&["account_name", "account name"]),
            Self::AccountHolder => headers.find(&["account_holder", "account holder"]),
            Self::CardNumber => headers.find(&["cc_number", "cc number"]),
            Self::Code => headers.find(&["code", "cvv"]),
            Self::ExpirationMonth => headers.find(&["expiration_month", "expiration month"]),
            Self::ExpirationYear => headers.find(&["expiration_year", "expiration year"]),
            Self::DocumentNumber => headers.find(&["number"]),
            Self::DocumentName => headers.find(&["name"]),
            Self::IssueDate => headers.find(&["issue_date"]),
            Self::ExpirationDate => headers.find(&["expiration_date"]),
            Self::PlaceOfIssue => headers.find(&["place_of_issue"]),
            Self::FirstName => headers.find(&["first_name"]),
            Self::MiddleName => headers.find(&["middle_name"]),
            Self::LastName => headers.find(&["last_name"]),
            Self::DateOfBirth => headers.find(&["date_of_birth"]),
            Self::ItemName => headers.find(&["item_name"]),
            Self::Address => headers.find(&["address"]),
            Self::AddressApartment => headers.find(&["address_apartment"]),
            Self::City => headers.find(&["city"]),
            Self::State => headers.find(&["state"]),
            Self::Zip => headers.find(&["zip"]),
            Self::Country => headers.find(&["country"]),
            Self::AccountNumber => headers.find(&["account_number", "account number"]),
            Self::RoutingNumber => headers.find(&["routing_number", "routing number"]),
            Self::IssuingBank => headers.find(&["issuing_bank", "bank_name"]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum DashlaneArchiveError {
    #[error("expected UTF-8 CSV or a Dashlane CSV ZIP archive")]
    InvalidText,
    #[error("invalid export contents")]
    InvalidContents,
}

#[derive(Debug, Error)]
pub enum DashlaneImportError {
    #[error("The Dashlane export is too large to import safely.")]
    ExportTooLarge,
    #[error("The Dashlane CSV export is too large to import safely.")]
    CsvTooLarge,
    #[error("The Dashlane CSV contains too many rows to import safely.")]
    TooManyRecords,
    #[error("This Dashlane archive does not contain a supported CSV export.")]
    MissingSupportedCsv,
    #[error("This is not a valid Dashlane ZIP archive: {0}")]
    InvalidArchive(DashlaneArchiveError),
    #[error("This is not a Dashlane CSV export. The {0} column is missing.")]
    MissingColumn(DashlaneColumn),
    #[error("The Dashlane CSV is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
    #[error("The bundled authenticator issuer catalog is invalid: {0}")]
    InvalidIssuerCatalog(#[from] crate::AuthenticatorIssuerHostsError),
}

impl From<MissingPasswordColumn> for DashlaneImportError {
    fn from(_: MissingPasswordColumn) -> Self {
        Self::MissingColumn(DashlaneColumn::Password)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashlaneImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// Borrow the original plaintext export until planning has completed.
///
/// ```
/// use nook_core::DashlaneExport;
/// let bytes = b"username,password\nalice,secret\n";
/// let plan = DashlaneExport::from(bytes.as_slice()).plan()?;
/// assert_eq!(plan.source_count, 1.into());
/// # Ok::<(), nook_core::DashlaneImportError>(())
/// ```
/// The export must remain available until its consuming operation finishes.
/// ```compile_fail,E0502
/// use nook_core::DashlaneExport;
/// let mut bytes = b"username,password\nalice,secret\n".to_vec();
/// let export = DashlaneExport::from(bytes.as_slice());
/// bytes.clear();
/// let _ = export.plan();
/// ```
/// ```compile_fail,E0382
/// use nook_core::DashlaneExport;
/// let export = DashlaneExport::from(b"username,password\nalice,secret\n".as_slice());
/// let _ = export.plan();
/// let _ = export.plan();
/// ```
#[derive(derive_more::From)]
pub struct DashlaneExport<'a> {
    bytes: &'a [u8],
}
impl DashlaneExport<'_> {
    pub fn plan(self) -> Result<DashlaneImportPlan, DashlaneImportError> {
        match CsvExport::try_from(self.bytes)? {
            CsvExport::Archive(archive) => DashlaneArchive::from(archive).plan(),
            CsvExport::Standalone(csv) => rows::CheckedDashlaneCsv::detect(csv)?.collect(),
        }
    }
}
impl From<CsvExportError> for DashlaneImportError {
    fn from(error: CsvExportError) -> Self {
        match error {
            CsvExportError::Archive(error) => Self::from(error),
            CsvExportError::InvalidText => Self::InvalidArchive(DashlaneArchiveError::InvalidText),
            CsvExportError::CsvTooLarge => Self::CsvTooLarge,
        }
    }
}
impl From<ArchiveError> for DashlaneImportError {
    fn from(error: ArchiveError) -> Self {
        match error {
            ArchiveError::TooLarge => Self::ExportTooLarge,
            ArchiveError::Invalid => Self::InvalidArchive(DashlaneArchiveError::InvalidContents),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::archive::tests::{DashlaneZipFixture, ZipFixtureEntry};
    use super::{DashlaneArchiveError, DashlaneColumn, DashlaneExport, DashlaneImportError};
    use crate::SecretValue;

    #[test]
    fn imports_credentials_notes_category_and_otp_secret() -> anyhow::Result<()> {
        let csv = concat!(
            "username,username2,username3,title,password,note,url,category,otpSecret\n",
            "alice,,,Example,secret,\"Recovery info\",https://example.com,Work,JBSWY3DPEHPK3PXP\n"
        );

        let plan = DashlaneExport::from(csv.as_bytes()).plan()?;
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(plan.items.len(), 2);
        let Some(SecretValue::Login(login)) = plan.items.first() else {
            panic!("expected login");
        };
        assert_eq!(login.username, "alice");
        assert_eq!(login.password, "secret");
        assert!(login.notes.contains("## Dashlane"));
        assert!(login.notes.contains("category: Work"));
        assert!(matches!(
            plan.items.get(1),
            Some(SecretValue::Authenticator(_))
        ));
        Ok(())
    }

    #[test]
    fn imports_secure_notes_and_credit_cards_from_zip() -> anyhow::Result<()> {
        let credentials = concat!(
            "username,title,password,note,url,category,otpUrl\n",
            "bob,GitHub,pass,,https://github.com,,\n"
        );
        let notes = "title,note\nPrivate,\"Keep offline\"\n";
        let payments = concat!(
            "type,account_name,account_holder,cc_number,code,expiration_month,expiration_year\n",
            "credit_card,Travel,Ada Lovelace,4111111111111111,123,12,2030\n",
            "bank,Checking,Ada,999,,,\n"
        );
        let zip = DashlaneZipFixture {
            entries: &[
                ZipFixtureEntry {
                    name: "credentials.csv",
                    bytes: credentials.as_bytes(),
                },
                ZipFixtureEntry {
                    name: "securenotes.csv",
                    bytes: notes.as_bytes(),
                },
                ZipFixtureEntry {
                    name: "payments.csv",
                    bytes: payments.as_bytes(),
                },
            ],
        }
        .build()?;

        let plan = DashlaneExport::from(zip.as_slice()).plan()?;
        assert_eq!(plan.source_count, 4.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert!(
            plan.items
                .iter()
                .any(|item| matches!(item, SecretValue::Login(_)))
        );
        assert!(
            plan.items
                .iter()
                .any(|item| matches!(item, SecretValue::SecureNote(_)))
        );
        assert!(
            plan.items
                .iter()
                .any(|item| matches!(item, SecretValue::CreditCard(_)))
        );
        Ok(())
    }

    #[test]
    fn rejects_unsupported_csv_and_imports_known_archive_entries() -> anyhow::Result<()> {
        for csv in [
            "name,login,secret\nExample,alice,password\n",
            "username,secret\n",
        ] {
            let Err(error @ DashlaneImportError::MissingColumn(DashlaneColumn::Username)) =
                DashlaneExport::from(csv.as_bytes()).plan()
            else {
                anyhow::bail!("unsupported headers must use the username diagnostic")
            };
            assert_eq!(
                error.to_string(),
                "This is not a Dashlane CSV export. The username column is missing."
            );
        }
        let missing = DashlaneZipFixture {
            entries: &[ZipFixtureEntry {
                name: "loyaltyCards.csv",
                bytes: b"type,number,name\nloyalty,1,Ada\n",
            }],
        }
        .build()?;
        assert!(matches!(
            DashlaneExport::from(missing.as_slice()).plan(),
            Err(DashlaneImportError::MissingSupportedCsv)
        ));
        let ids = DashlaneZipFixture {
            entries: &[ZipFixtureEntry {
                name: "ids.csv",
                bytes: b"type,number,name,issue_date,expiration_date,place_of_issue,state\npassport,X1234567,Ada Lovelace,,,GB,\n",
            }],
        }
        .build()?;
        let plan = DashlaneExport::from(ids.as_slice()).plan()?;
        assert!(matches!(
            plan.items.as_slice(),
            [SecretValue::IdentityDocument(_)]
        ));

        Ok(())
    }

    #[test]
    fn invalid_utf8_and_zip_signatures_keep_distinct_error_paths() {
        let Err(error @ DashlaneImportError::InvalidArchive(DashlaneArchiveError::InvalidText)) =
            DashlaneExport::from([0xff].as_slice()).plan()
        else {
            panic!("invalid UTF-8 must use the export decoding error")
        };
        assert_eq!(
            error.to_string(),
            "This is not a valid Dashlane ZIP archive: expected UTF-8 CSV or a Dashlane CSV ZIP archive"
        );
        for magic in [b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"] {
            let Err(
                error @ DashlaneImportError::InvalidArchive(DashlaneArchiveError::InvalidContents),
            ) = DashlaneExport::from(magic.as_slice()).plan()
            else {
                panic!("invalid ZIP must use the archive contents error")
            };
            assert_eq!(
                error.to_string(),
                "This is not a valid Dashlane ZIP archive: invalid export contents"
            );
        }
    }
}
