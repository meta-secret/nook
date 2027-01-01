//! Chromium-family password CSV conversion into Nook's typed plaintext model.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::secrets::import_support::CsvExportColumn;

use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvRow, CsvRowPolicy, CsvSchema, LoginFields,
    MissingPasswordColumn, RequiredPasswordColumn, RequiredPasswordHeader,
};
use csv::StringRecord;
use thiserror::Error;

use super::import_support::{
    CsvHeaders, CsvRecordFields, ImportMetadata, ImportMetadataEntry, SourceLabelMetadata,
};
use crate::SecretValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "lowercase")]
pub enum ChromePasswordsColumn {
    Url,
    Username,
    Password,
}

impl ChromePasswordsColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Url => headers.find(&["url", "website url", "website"]),
            Self::Username => headers.find(&["username", "user name", "login"]),
            Self::Password => RequiredPasswordHeader::Browser(headers).find(),
        }
    }
}

enum OptionalChromePasswordsColumn {
    Name,
    Note,
}

impl OptionalChromePasswordsColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Name => headers.find(&["name", "title"]),
            Self::Note => headers.find(&["note", "notes"]),
        }
    }
}

#[derive(Debug, Error)]
pub enum ChromePasswordsImportError {
    #[error("The browser password CSV export is too large to import safely.")]
    CsvTooLarge,
    #[error("The browser password CSV contains too many rows to import safely.")]
    TooManyRecords,
    #[error("This is not a supported browser password CSV export. The {0} column is missing.")]
    MissingColumn(ChromePasswordsColumn),
    #[error("The browser password CSV is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
}

impl From<MissingPasswordColumn> for ChromePasswordsImportError {
    fn from(_: MissingPasswordColumn) -> Self {
        Self::MissingColumn(ChromePasswordsColumn::Password)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromePasswordsImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

#[derive(Clone, Copy)]
struct ChromePasswordColumns {
    name: CsvExportColumn,
    url: usize,
    username: usize,
    password: RequiredPasswordColumn,
    note: CsvExportColumn,
}

impl TryFrom<&StringRecord> for ChromePasswordColumns {
    type Error = ChromePasswordsImportError;
    fn try_from(record: &StringRecord) -> Result<Self, Self::Error> {
        let headers = CsvHeaders::from(record);
        let required = |column: ChromePasswordsColumn| {
            column
                .find(&headers)
                .required(ChromePasswordsImportError::MissingColumn(column))
        };
        Ok(Self {
            name: OptionalChromePasswordsColumn::Name.find(&headers),
            url: required(ChromePasswordsColumn::Url)?,
            username: required(ChromePasswordsColumn::Username)?,
            password: RequiredPasswordColumn::try_from(RequiredPasswordHeader::Browser(&headers))?,
            note: OptionalChromePasswordsColumn::Note.find(&headers),
        })
    }
}

struct BrowserPasswordLabel<'a> {
    name: &'a str,
    website_url: &'a str,
}
impl BrowserPasswordLabel<'_> {
    fn append_to(&self, notes: &mut String) {
        if let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "name",
            label: self.name,
            website_url: self.website_url,
        }) {
            ImportMetadata {
                heading: "Browser password manager",
                entries: [entry],
            }
            .append_to(notes);
        }
    }
}

impl CsvSchema for ChromePasswordColumns {
    type Error = ChromePasswordsImportError;
    type Selection = ();
    const ROWS: CsvRowPolicy<Self::Error> =
        CsvRowPolicy::CountAll(ChromePasswordsImportError::TooManyRecords);
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        Self::try_from(source.headers)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, Self::Error> {
        let csv_fields = CsvRecordFields::from(record);
        let name = csv_fields.optional(self.name);
        let url = csv_fields.trimmed(self.url);
        let username = csv_fields.trimmed(self.username);
        let password = self.password.read(record);
        let mut notes = csv_fields.optional(self.note);

        let website_url = if url.is_empty() { name.clone() } else { url };
        BrowserPasswordLabel {
            name: &name,
            website_url: &website_url,
        }
        .append_to(&mut notes);

        Ok(password
            .login(LoginFields {
                website_url,
                username,
                notes,
            })
            .into())
    }
}

/// Parse a Chrome, Chromium, Brave, or Edge password CSV entirely in memory.
/// Borrowed CSV input whose schema is admitted before records are converted.
///
/// ```
/// use nook_core::ChromePasswordsCsvInput;
/// let input = ChromePasswordsCsvInput::from("url,username,password\n");
/// assert!(input.plan().is_ok());
/// ```
///
/// The input cannot be reused after planning.
/// ```compile_fail,E0382
/// use nook_core::ChromePasswordsCsvInput;
/// let input = ChromePasswordsCsvInput::from("");
/// let _first = input.plan();
/// let _second = input.plan();
/// ```
///
/// The input retains its original borrowed bytes.
/// ```compile_fail,E0502
/// use nook_core::ChromePasswordsCsvInput;
/// let mut csv = String::new();
/// let input = ChromePasswordsCsvInput::from(csv.as_str());
/// csv.clear();
/// let _result = input.plan();
/// ```
///
/// ```compile_fail,E0599
/// use nook_core::ChromePasswordsCsvInput;
/// let input = ChromePasswordsCsvInput::from("");
/// let _copy = input.clone();
/// ```
///
/// The checked state cannot be obtained through a public unchecked route.
/// ```compile_fail,E0624
/// use nook_core::ChromePasswordsCsvInput;
/// let _checked = ChromePasswordsCsvInput::from("").check();
/// ```
/// The admitted reader and schema are not externally constructible.
/// ```compile_fail,E0603
/// use nook_core::chrome_passwords_import::CheckedChromePasswordsCsv;
/// ```
#[derive(derive_more::From)]
pub struct ChromePasswordsCsvInput<'a> {
    text: &'a str,
}
impl<'a> ChromePasswordsCsvInput<'a> {
    pub fn plan(self) -> Result<ChromePasswordsImportPlan, ChromePasswordsImportError> {
        self.check()?.collect()
    }
    fn check(self) -> Result<CheckedChromePasswordsCsv<'a>, ChromePasswordsImportError> {
        let csv =
            BoundedCsv::try_from(self.text).map_err(|_| ChromePasswordsImportError::CsvTooLarge)?;
        let rows = csv.bind::<ChromePasswordColumns>(())?;
        Ok(CheckedChromePasswordsCsv { rows })
    }
}

struct CheckedChromePasswordsCsv<'a> {
    rows: BoundCsv<'a, ChromePasswordColumns>,
}
impl CheckedChromePasswordsCsv<'_> {
    fn collect(self) -> Result<ChromePasswordsImportPlan, ChromePasswordsImportError> {
        let collection = self.rows.collect()?;
        Ok(ChromePasswordsImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ChromePasswordsColumn, ChromePasswordsCsvInput, ChromePasswordsImportError};
    use crate::{LoginSecret, SecretValue};

    #[test]
    fn checked_headers_prefer_canonical_names_then_first_duplicates() -> anyhow::Result<()> {
        let csv = concat!(
            "website,url,url,login,username,secret,password,title,name,name,notes,note,note\n",
            "alias,https://canonical,duplicate,alias-user,user,alias-secret, 密碼 ,alias-title,https://canonical,duplicate,alias-note,note,duplicate\n",
        );
        let checked = ChromePasswordsCsvInput::from(csv).check()?;
        let plan = checked.collect()?;
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "https://canonical".to_owned(),
                username: "user".to_owned(),
                password: " 密碼 ".to_owned(),
                notes: "note".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn alias_preference_is_independent_of_header_position() -> anyhow::Result<()> {
        let csv = "website,website url,login,user name,secret\nsecond,first,second-user,first-user,password\n";
        let plan = ChromePasswordsCsvInput::from(csv).plan()?;
        assert!(matches!(plan.items.first(), Some(SecretValue::Login(login))
            if login.website_url == "first" && login.username == "first-user"));
        Ok(())
    }

    #[test]
    fn required_columns_and_byte_limit_keep_admission_order() {
        for (csv, column) in [
            ("username,password\n", ChromePasswordsColumn::Url),
            ("url,password\n", ChromePasswordsColumn::Username),
            ("url,username\n", ChromePasswordsColumn::Password),
            ("name\n", ChromePasswordsColumn::Url),
            ("website\n", ChromePasswordsColumn::Username),
            ("website,login\n", ChromePasswordsColumn::Password),
        ] {
            assert!(matches!(ChromePasswordsCsvInput::from(csv).plan(),
                Err(ChromePasswordsImportError::MissingColumn(name)) if name == column));
        }
        let oversized = "x".repeat(super::BoundedCsv::MAX_BYTES + 1);
        assert!(matches!(
            ChromePasswordsCsvInput::from(oversized.as_str()).plan(),
            Err(ChromePasswordsImportError::CsvTooLarge)
        ));
    }

    #[test]
    fn blank_rows_count_toward_the_existing_record_limit() -> anyhow::Result<()> {
        let mut csv = format!("url,username,password\n{}", ",,\n".repeat(100_000));
        let plan = ChromePasswordsCsvInput::from(csv.as_str()).plan()?;
        assert_eq!(plan.source_count, 100_000.into());
        assert_eq!(plan.skipped_unsupported, 100_000.into());
        assert!(plan.items.is_empty());
        csv.push_str(",,\n");
        assert!(matches!(
            ChromePasswordsCsvInput::from(csv.as_str()).plan(),
            Err(ChromePasswordsImportError::TooManyRecords)
        ));
        Ok(())
    }

    #[test]
    fn imports_chromium_login_and_preserves_name_and_note() -> anyhow::Result<()> {
        let csv = concat!(
            "name,url,username,password,note\n",
            "\"Example, Inc\",https://example.com/login,alice@example.com,secret,",
            "\"Recovery, information\"\n"
        );

        let plan = ChromePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "https://example.com/login".to_owned(),
                username: "alice@example.com".to_owned(),
                password: "secret".to_owned(),
                notes: "Recovery, information\n\n## Browser password manager\n- name: Example, Inc"
                    .to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn supports_bom_reordered_headers_and_common_aliases() -> anyhow::Result<()> {
        let csv =
            "\u{feff}Password,User_Name,Website URL,Title,Notes\nsecret,alice,,Example,Personal\n";

        let plan = ChromePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "Example".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: "Personal".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn skips_rows_without_a_password_but_preserves_whitespace_only_passwords() -> anyhow::Result<()>
    {
        let csv = concat!(
            "url,username,password\n",
            "https://example.com,alice,\n",
            ",,\n",
            "short,row\n",
            "https://spaces.example,alice,\"   \",ignored\n",
            "https://example.com,alice,\" 密碼\n🔑 \"\n"
        );

        let plan = ChromePasswordsCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 5.into());
        assert_eq!(plan.skipped_unsupported, 3.into());
        let [SecretValue::Login(spaces), SecretValue::Login(multiline)] = plan.items.as_slice()
        else {
            anyhow::bail!("expected two logins")
        };
        assert_eq!(spaces.password, "   ");
        assert_eq!(multiline.password, " 密碼\n🔑 ");
        Ok(())
    }
}
