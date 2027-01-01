#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Keeper CSV schema admission into typed plaintext secrets.
mod columns;
mod records;
use crate::SecretValue;
use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvRow, CsvRowPolicy, CsvSchema, MissingPasswordColumn,
    RequiredPasswordHeader,
};
use crate::secrets::import_support::{CsvExportColumn, CsvHeaders, ImportItemDisposition};
use columns::KeeperColumns;
use csv::StringRecord;
use records::KeeperRecord;
use thiserror::Error;

/// Required Keeper headers, with aliases in preference order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum KeeperColumn {
    Title,
    Login,
    Password,
    #[strum(to_string = "website address")]
    WebsiteAddress,
    Notes,
}

impl KeeperColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Title => headers.find(&["title", "name"]),
            Self::Login => headers.find(&["login", "username", "user name"]),
            Self::Password => RequiredPasswordHeader::Standard(headers).find(),
            Self::WebsiteAddress => headers.find(&[
                "website address",
                "login url",
                "url",
                "website",
                "website url",
            ]),
            Self::Notes => headers.find(&["notes", "note"]),
        }
    }

    fn require(self, headers: &CsvHeaders) -> Result<usize, KeeperImportError> {
        self.find(headers)
            .required(KeeperImportError::MissingColumn(self))
    }
}

#[derive(Debug, Error)]
pub enum KeeperImportError {
    #[error("The Keeper CSV export is too large to import safely.")]
    CsvTooLarge,
    #[error("The Keeper CSV export contains too many rows to import safely.")]
    TooManyRecords,
    #[error("This is not a Keeper CSV export. The {0} column is missing.")]
    MissingColumn(KeeperColumn),
    #[error("The Keeper CSV export is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
}

impl From<MissingPasswordColumn> for KeeperImportError {
    fn from(_: MissingPasswordColumn) -> Self {
        Self::MissingColumn(KeeperColumn::Password)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeeperImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// The CSV remains borrowed until its admitted reader is consumed.
/// ```
/// use nook_core::KeeperCsvInput;
/// let plan = KeeperCsvInput::from("Title,Login,Password,Website Address,Notes\n").plan()?;
/// assert!(plan.items.is_empty());
/// # Ok::<(), nook_core::KeeperImportError>(())
/// ```
/// ```compile_fail,E0502
/// use nook_core::KeeperCsvInput;
/// let mut csv = String::new();
/// let input = KeeperCsvInput::from(csv.as_str());
/// csv.clear();
/// let _ = input.plan();
/// ```
/// ```compile_fail,E0599
/// use nook_core::KeeperCsvInput;
/// let input = KeeperCsvInput::from("");
/// let duplicate = input.clone();
/// ```
/// ```compile_fail,E0382
/// use nook_core::KeeperCsvInput;
/// let input = KeeperCsvInput::from("");
/// let _ = input.plan();
/// let _ = input.plan();
/// ```
#[derive(derive_more::From)]
pub struct KeeperCsvInput<'a> {
    text: &'a str,
}
impl<'a> KeeperCsvInput<'a> {
    pub fn plan(self) -> Result<KeeperImportPlan, KeeperImportError> {
        self.check()?.collect()
    }
    fn check(self) -> Result<CheckedKeeperCsv<'a>, KeeperImportError> {
        let csv = BoundedCsv::try_from(self.text).map_err(|_| KeeperImportError::CsvTooLarge)?;
        let rows = csv.bind::<KeeperColumns>(())?;
        Ok(CheckedKeeperCsv { rows })
    }
}
/// Private fields bind schema to its original reader.
/// ```compile_fail,E0603
/// use nook_core::keeper_import::CheckedKeeperCsv;
/// ```
struct CheckedKeeperCsv<'a> {
    rows: BoundCsv<'a, KeeperColumns>,
}
impl CheckedKeeperCsv<'_> {
    fn collect(self) -> Result<KeeperImportPlan, KeeperImportError> {
        let collection = self.rows.collect()?;
        Ok(KeeperImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}
impl CsvSchema for KeeperColumns {
    type Error = KeeperImportError;
    type Selection = ();
    const ROWS: CsvRowPolicy<Self::Error> =
        CsvRowPolicy::CountAll(KeeperImportError::TooManyRecords);
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        Self::try_from(source.headers)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, Self::Error> {
        Ok(ImportItemDisposition::from(KeeperRecord {
            record,
            columns: self,
        })
        .into())
    }
}
#[cfg(test)]
mod tests {
    use super::{KeeperColumn, KeeperCsvInput, KeeperImportError};
    use crate::{LoginSecret, SecretValue, SecureNoteSecret};

    #[test]
    fn checked_reader_keeps_original_schema_and_password_bytes() -> anyhow::Result<()> {
        let csv = "Password,Notes,Login,Title,Website Address\n\"  sécret 🔑  \",, alice ,Example,https://example.com\n";
        let checked = KeeperCsvInput::from(csv).check()?;

        let plan = checked.collect()?;
        let [SecretValue::Login(login)] = plan.items.as_slice() else {
            anyhow::bail!("expected login")
        };
        assert_eq!(login.password, "  sécret 🔑  ");
        assert_eq!(login.username, "alice");
        Ok(())
    }

    #[test]
    fn required_column_errors_keep_admission_order() {
        for (csv, missing) in [
            ("Other\n", KeeperColumn::Title),
            ("Title\n", KeeperColumn::Login),
            ("Title,Login\n", KeeperColumn::Password),
            ("Title,Login,Secret\n", KeeperColumn::Password),
            ("Title,Login,Password\n", KeeperColumn::WebsiteAddress),
            (
                "Title,Login,Password,Website Address\n",
                KeeperColumn::Notes,
            ),
        ] {
            match KeeperCsvInput::from(csv).plan() {
                Err(KeeperImportError::MissingColumn(column)) => {
                    assert_eq!(column, missing);
                }
                _ => panic!("required column admission must reject"),
            }
        }
        assert_eq!(
            KeeperImportError::MissingColumn(KeeperColumn::WebsiteAddress).to_string(),
            "This is not a Keeper CSV export. The website address column is missing."
        );
    }

    #[test]
    fn imports_logins_and_secure_notes_with_folder_and_custom_fields() -> anyhow::Result<()> {
        let csv = concat!(
            "Folder,Title,Login,Password,Website Address,Notes,Shared Folder,",
            "Custom Field1 Name,Custom Field1 Value,Custom Field2 Name,Custom Field2 Value\n",
            "Work\\Apps,GitHub,alice,secret,https://github.com/login,Recovery codes,,",
            "$oneTimeCode,otpauth://totp/GitHub?secret=ABC,$type,login\n",
            "Personal,Recovery,,,,\"# Offline note\",Team,,,,\n",
        );

        let plan = KeeperCsvInput::from(csv).plan()?;
        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "https://github.com/login".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: concat!(
                    "Recovery codes\n\n## Keeper\n- title: GitHub\n- folder: Work\\Apps\n",
                    "- field.$oneTimeCode: otpauth://totp/GitHub?secret=ABC\n",
                    "- field.$type: login",
                )
                .to_owned(),
            })
        );
        assert_eq!(
            *plan
                .items
                .get(1)
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: "# Offline note\n\n## Keeper\n- folder: Personal\n- shared folder: Team"
                    .to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn accepts_bom_aliases_dollar_headers_and_blank_rows() -> anyhow::Result<()> {
        let csv = concat!(
            "\u{feff}Title,Password,Login URL,Login,Notes,$type,$oneTimeCode\n",
            "Router,router-secret,,admin,Home gear,login,otpauth://totp/router?secret=ABC\n",
            ",,,,,,\n",
            "Wi-Fi memo,,,,Guest network details,general,\n",
        );

        let plan = KeeperCsvInput::from(csv).plan()?;
        assert_eq!(plan.source_count, 3.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert_eq!(plan.items.len(), 2);
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "Router".to_owned(),
                username: "admin".to_owned(),
                password: "router-secret".to_owned(),
                notes: concat!(
                    "Home gear\n\n## Keeper\n",
                    "- field.$type: login\n",
                    "- field.$oneTimeCode: otpauth://totp/router?secret=ABC",
                )
                .to_owned(),
            })
        );
        assert_eq!(
            *plan
                .items
                .get(1)
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Wi-Fi memo".to_owned(),
                note: "Guest network details\n\n## Keeper\n- field.$type: general".to_owned(),
            })
        );
        Ok(())
    }
}
