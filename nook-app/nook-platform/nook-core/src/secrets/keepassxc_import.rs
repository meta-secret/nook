//! `KeePassXC` CSV conversion into Nook's typed plaintext secret model.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::secrets::import_support::CsvExportColumn;
use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvRow, CsvRowPolicy, CsvSchema, LoginFields,
    LoginIdentity, MissingPasswordColumn, OptionalLogin, OptionalPassword, OptionalPasswordColumn,
    RequiredPasswordHeader,
};
use crate::secrets::import_support::{ImportItemDisposition, ImportSkipReason};
use csv::StringRecord;
use thiserror::Error;

use super::import_support::{CsvHeaders, ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use crate::{
    AuthenticatorIssuerHostsError, AuthenticatorSecret, SecretValue, SecureNoteSecret,
    ValidationError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
pub enum KeePassXcColumn {
    Group,
    Title,
    Username,
    Password,
    #[strum(serialize = "URL")]
    Url,
    Notes,
}

impl KeePassXcColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Group => headers.find(&["Group"]),
            Self::Title => headers.find(&["Title"]),
            Self::Username => headers.find(&["Username"]),
            Self::Password => RequiredPasswordHeader::Standard(headers).find(),
            Self::Url => headers.find(&["url"]),
            Self::Notes => headers.find(&["Notes"]),
        }
    }
}

enum OptionalKeePassXcColumn {
    Totp,
}

impl OptionalKeePassXcColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        match self {
            Self::Totp => headers.find(&["TOTP"]),
        }
    }
}

#[derive(Debug, Error)]
pub enum KeePassXcImportError {
    #[error("The KeePassXC CSV export is too large to import safely.")]
    CsvTooLarge,
    #[error("The KeePassXC CSV contains too many rows to import safely.")]
    TooManyRecords,
    #[error("This is not a KeePassXC CSV export. The {0} column is missing.")]
    MissingColumn(KeePassXcColumn),
    #[error("The KeePassXC CSV is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
    #[error("The bundled authenticator issuer catalog is invalid: {0}")]
    InvalidIssuerCatalog(#[from] AuthenticatorIssuerHostsError),
}

impl From<MissingPasswordColumn> for KeePassXcImportError {
    fn from(_: MissingPasswordColumn) -> Self {
        Self::MissingColumn(KeePassXcColumn::Password)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeePassXcImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

#[derive(Clone, Copy)]
struct KeePassXcColumns {
    group: usize,
    title: usize,
    username: usize,
    password: OptionalPasswordColumn,
    url: usize,
    notes: usize,
    totp: CsvExportColumn,
}

impl TryFrom<&StringRecord> for KeePassXcColumns {
    type Error = KeePassXcImportError;
    fn try_from(record: &StringRecord) -> Result<Self, Self::Error> {
        let headers = CsvHeaders::from(record);
        let required = |column: KeePassXcColumn| {
            column
                .find(&headers)
                .required(KeePassXcImportError::MissingColumn(column))
        };
        Ok(Self {
            group: required(KeePassXcColumn::Group)?,
            title: required(KeePassXcColumn::Title)?,
            username: required(KeePassXcColumn::Username)?,
            password: OptionalPasswordColumn::try_from(&headers)?,
            url: required(KeePassXcColumn::Url)?,
            notes: required(KeePassXcColumn::Notes)?,
            totp: OptionalKeePassXcColumn::Totp.find(&headers),
        })
    }
}

struct KeePassXcMetadata<'a> {
    title: &'a str,
    website_url: &'a str,
    group: &'a str,
    totp: &'a str,
}
impl KeePassXcMetadata<'_> {
    fn append_to(&self, notes: &mut String) {
        let mut metadata = Vec::new();
        if let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "title",
            label: self.title,
            website_url: self.website_url,
        }) {
            metadata.push(entry);
        }
        if !self.group.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "group".to_owned().into(),
                value: self.group.trim().to_owned().into(),
            });
        }
        if !self.totp.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "totp".to_owned().into(),
                value: self.totp.trim().to_owned().into(),
            });
        }
        ImportMetadata {
            heading: "KeePassXC",
            entries: metadata,
        }
        .append_to(notes);
    }
}

enum KeePassXcTotpDisposition {
    NotAnOtpUri,
    Imported(AuthenticatorSecret),
    UnsupportedOtpUri,
}
impl KeePassXcTotpDisposition {
    fn skipped_count(&self) -> usize {
        match self {
            Self::UnsupportedOtpUri => 1,
            Self::NotAnOtpUri | Self::Imported(_) => 0,
        }
    }
    fn notes_text<'a>(&self, original: &'a str) -> &'a str {
        match self {
            Self::Imported(_) => "",
            Self::NotAnOtpUri | Self::UnsupportedOtpUri => original,
        }
    }
    fn append(self, items: &mut Vec<SecretValue>) {
        match self {
            Self::Imported(authenticator) => items.push(SecretValue::Authenticator(authenticator)),
            Self::NotAnOtpUri | Self::UnsupportedOtpUri => {}
        }
    }
}
struct KeePassXcTotp<'a> {
    text: &'a str,
    website_url: &'a str,
}
impl TryFrom<KeePassXcTotp<'_>> for KeePassXcTotpDisposition {
    type Error = KeePassXcImportError;
    fn try_from(input: KeePassXcTotp<'_>) -> Result<Self, Self::Error> {
        let totp = input.text.trim();
        match totp.get(.."otpauth://".len()) {
            Some(prefix) if prefix.eq_ignore_ascii_case("otpauth://") => (),
            _ => return Ok(KeePassXcTotpDisposition::NotAnOtpUri),
        }
        match AuthenticatorSecret::try_from(totp) {
            Ok(mut authenticator) => {
                if let ("", [_, ..]) = (
                    authenticator.website_url.trim(),
                    input.website_url.trim().as_bytes(),
                ) {
                    input.website_url.clone_into(&mut authenticator.website_url);
                }
                let authenticator = authenticator.apply_inferred_website_url_if_empty()?;
                Ok(KeePassXcTotpDisposition::Imported(authenticator))
            }
            Err(ValidationError::AuthenticatorIssuerCatalogInvalid) => {
                Err(KeePassXcImportError::InvalidIssuerCatalog(
                    AuthenticatorIssuerHostsError::InvalidBundledCatalog,
                ))
            }
            Err(_) => Ok(KeePassXcTotpDisposition::UnsupportedOtpUri),
        }
    }
}

impl CsvSchema for KeePassXcColumns {
    type Error = KeePassXcImportError;
    type Selection = ();
    const ROWS: CsvRowPolicy<Self::Error> =
        CsvRowPolicy::CountAll(KeePassXcImportError::TooManyRecords);
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        Self::try_from(source.headers)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, KeePassXcImportError> {
        let trimmed = |index| record.get(index).unwrap_or_default().trim();
        KeePassFields {
            group: trimmed(self.group),
            title: trimmed(self.title),
            username: trimmed(self.username),
            password: self.password.read(record),
            url: trimmed(self.url),
            notes: trimmed(self.notes),
            totp: match self.totp {
                CsvExportColumn::NotExported => "",
                CsvExportColumn::Exported(index) => trimmed(index),
            },
        }
        .convert()
    }
}

/// Both the CSV row and authenticated database keep ownership through OTP validation.
pub(super) struct KeePassFields<'a> {
    pub(super) group: &'a str,
    pub(super) title: &'a str,
    pub(super) username: &'a str,
    pub(super) password: OptionalPassword<'a>,
    pub(super) url: &'a str,
    pub(super) notes: &'a str,
    pub(super) totp: &'a str,
}

impl KeePassFields<'_> {
    pub(super) fn convert(self) -> Result<CsvRow, KeePassXcImportError> {
        let Self {
            group,
            title,
            username,
            password,
            url,
            notes,
            totp,
        } = self;
        let login = password.keepass(&LoginIdentity {
            username,
            website_url: url,
        });
        let website_url = match &login {
            OptionalLogin::Login(_) => match url {
                "" => title,
                _ => url,
            },
            OptionalLogin::Note => {
                if let ("", "") = (title, notes) {
                    return Ok(
                        ImportItemDisposition::Skipped(ImportSkipReason::EmptyRecord).into(),
                    );
                }
                ""
            }
        };
        let authenticator = KeePassXcTotpDisposition::try_from(KeePassXcTotp {
            text: totp,
            website_url,
        })?;
        let metadata = KeePassXcMetadata {
            title: match &login {
                OptionalLogin::Login(_) => title,
                OptionalLogin::Note => "",
            },
            website_url,
            group,
            totp: authenticator.notes_text(totp),
        };
        let primary = match login {
            OptionalLogin::Login(password) => {
                let mut fields = LoginFields {
                    website_url: website_url.to_owned(),
                    username: username.to_owned(),
                    notes: notes.to_owned(),
                };
                metadata.append_to(&mut fields.notes);
                password.login(fields)
            }
            OptionalLogin::Note => {
                let mut note = SecureNoteSecret {
                    title: title.to_owned(),
                    note: notes.to_owned(),
                };
                metadata.append_to(&mut note.note);
                SecretValue::SecureNote(note)
            }
        };
        let mut items = vec![primary];
        let skipped = authenticator.skipped_count().into();
        authenticator.append(&mut items);
        Ok(CsvRow { items, skipped })
    }
}

/// Parse a `KeePassXC` CSV export entirely in memory.
/// Borrowed CSV input whose schema is admitted before records are converted.
///
/// ```
/// use nook_core::KeePassXcCsvInput;
/// let input = KeePassXcCsvInput::from("Group,Title,Username,Password,URL,Notes\n");
/// assert!(input.plan().is_ok());
/// ```
///
/// The input cannot be reused after planning.
/// ```compile_fail,E0382
/// use nook_core::KeePassXcCsvInput;
/// let input = KeePassXcCsvInput::from("");
/// let _first = input.plan();
/// let _second = input.plan();
/// ```
///
/// The input retains its original borrowed bytes.
/// ```compile_fail,E0502
/// use nook_core::KeePassXcCsvInput;
/// let mut csv = String::new();
/// let input = KeePassXcCsvInput::from(csv.as_str());
/// csv.clear();
/// let _result = input.plan();
/// ```
///
/// ```compile_fail,E0599
/// use nook_core::KeePassXcCsvInput;
/// let input = KeePassXcCsvInput::from("");
/// let _copy = input.clone();
/// ```
///
/// The checked state cannot be obtained through a public unchecked route.
/// ```compile_fail,E0624
/// use nook_core::KeePassXcCsvInput;
/// let _checked = KeePassXcCsvInput::from("").check();
/// ```
/// The admitted reader and schema are not externally constructible.
/// ```compile_fail,E0603
/// use nook_core::keepassxc_import::CheckedKeePassXcCsv;
/// ```
#[derive(derive_more::From)]
pub struct KeePassXcCsvInput<'a> {
    text: &'a str,
}
impl<'a> KeePassXcCsvInput<'a> {
    pub fn plan(self) -> Result<KeePassXcImportPlan, KeePassXcImportError> {
        self.check()?.collect()
    }
    fn check(self) -> Result<CheckedKeePassXcCsv<'a>, KeePassXcImportError> {
        let csv = BoundedCsv::try_from(self.text).map_err(|_| KeePassXcImportError::CsvTooLarge)?;
        let rows = csv.bind::<KeePassXcColumns>(())?;
        Ok(CheckedKeePassXcCsv { rows })
    }
}

struct CheckedKeePassXcCsv<'a> {
    rows: BoundCsv<'a, KeePassXcColumns>,
}
impl CheckedKeePassXcCsv<'_> {
    fn collect(self) -> Result<KeePassXcImportPlan, KeePassXcImportError> {
        let collection = self.rows.collect()?;
        Ok(KeePassXcImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{KeePassXcColumn, KeePassXcCsvInput, KeePassXcImportError};
    use crate::{LoginSecret, SecretValue, SecureNoteSecret};

    #[test]
    fn checked_headers_keep_first_duplicates_and_password_bytes() -> anyhow::Result<()> {
        let csv = concat!(
            "Password,Password,Notes,URL,Username,Title,Group,T-OTP,TOTP\n",
            " 密碼 ,wrong, note ,https://example.com, user ,https://example.com,,,ignored\n",
        );
        let checked = KeePassXcCsvInput::from(csv).check()?;
        let plan = checked.collect()?;
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "user".to_owned(),
                password: " 密碼 ".to_owned(),
                notes: "note".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn malformed_totp_is_counted_and_retained_in_notes() -> anyhow::Result<()> {
        let csv = concat!(
            "Group,Title,Username,Password,URL,Notes,TOTP\n",
            ",https://example.com,user,password,https://example.com,note,otpauth://totp/account?secret=!\n",
        );
        let plan = KeePassXcCsvInput::from(csv).plan()?;
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert_eq!(plan.items.len(), 1);
        assert!(matches!(plan.items.first(), Some(SecretValue::Login(login))
            if login.notes == "note\n\n## KeePassXC\n- totp: otpauth://totp/account?secret=!"));
        Ok(())
    }

    #[test]
    fn secure_note_precedes_its_successful_authenticator() -> anyhow::Result<()> {
        let csv = concat!(
            "Group,Title,Username,Password,URL,Notes,TOTP\n",
            ",Offline,,,,note,otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP&issuer=Example\n",
        );
        let plan = KeePassXcCsvInput::from(csv).plan()?;
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(plan.items.len(), 2);
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Offline".to_owned(),
                note: "note".to_owned(),
            })
        );
        assert!(
            matches!(plan.items.get(1), Some(SecretValue::Authenticator(auth)) if auth.account == "alice")
        );
        Ok(())
    }

    #[test]
    fn imports_login_secure_note_and_otpauth_totp() -> anyhow::Result<()> {
        let csv = concat!(
            "Group,Title,Username,Password,URL,Notes,TOTP,Icon,Last Modified,Created\n",
            "Root/Work,\"GitHub, Inc\",alice,secret,https://github.com/login,",
            "\"Recovery codes,\nelsewhere\",",
            "\"otpauth://totp/GitHub%3Aalice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub\",",
            "0,2024-01-01T00:00:00Z,2023-01-01T00:00:00Z\n",
            "Root/Personal,Recovery,,,,\"# Offline note\n\nKeep offline\",,0,,\n",
        );

        let plan = KeePassXcCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(plan.items.len(), 3);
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
                    "Recovery codes,\nelsewhere\n\n",
                    "## KeePassXC\n- title: GitHub, Inc\n- group: Root/Work"
                )
                .to_owned(),
            })
        );
        assert!(matches!(
            plan.items.get(1),
            Some(SecretValue::Authenticator(auth))
                if auth.issuer == "GitHub" && auth.account == "alice"
        ));
        assert_eq!(
            *plan
                .items
                .get(2)
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Recovery".to_owned(),
                note: "# Offline note\n\nKeep offline\n\n## KeePassXC\n- group: Root/Personal"
                    .to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn preserves_non_otpauth_totp_in_notes_and_supports_bom() -> anyhow::Result<()> {
        let csv = concat!(
            "\u{feff}Group,Title,Username,Password,URL,Notes,TOTP\n",
            "Root,Example,alice,secret,https://example.com,Personal,",
            "key=JBSWY3DPEHPK3PXP&period=30&digits=6\n",
        );

        let plan = KeePassXcCsvInput::from(csv).plan()?;

        assert_eq!(plan.items.len(), 1);
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: concat!(
                    "Personal\n\n## KeePassXC\n- title: Example\n- group: Root\n",
                    "- totp: key=JBSWY3DPEHPK3PXP&period=30&digits=6"
                )
                .to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn uses_title_when_url_empty_and_skips_blank_rows() -> anyhow::Result<()> {
        let csv = concat!(
            "Group,Title,Username,Password,URL,Notes\n",
            "Root,Local service,alice,secret,,\n",
            ",,,,,\n",
        );

        let plan = KeePassXcCsvInput::from(csv).plan()?;

        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.skipped_unsupported, 1.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "Local service".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: "## KeePassXC\n- group: Root".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn rejects_missing_required_columns() {
        for (csv, expected) in [
            (
                "url,username,password\nhttps://example.com,alice,secret\n",
                KeePassXcColumn::Group,
            ),
            ("Group,Password\n", KeePassXcColumn::Title),
            ("Group,Title\n", KeePassXcColumn::Username),
            ("Group,Title,Username\n", KeePassXcColumn::Password),
            (
                "Group,Title,Username,secret,URL,Notes\n",
                KeePassXcColumn::Password,
            ),
            ("Group,Title,Username,Password\n", KeePassXcColumn::Url),
            (
                "Group,Title,Username,Password,URL\n",
                KeePassXcColumn::Notes,
            ),
        ] {
            assert!(matches!(
                KeePassXcCsvInput::from(csv).plan(),
                Err(KeePassXcImportError::MissingColumn(column)) if column == expected
            ));
        }
    }
}
