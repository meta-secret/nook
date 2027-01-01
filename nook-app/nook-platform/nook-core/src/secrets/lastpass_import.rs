//! `LastPass` CSV conversion into Nook's typed plaintext secret model.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod personal;

use super::import_support::{ImportMetadata, ImportMetadataEntry, SourceLabelMetadata};
use crate::secrets::import_support::csv_reader::{LoginFields, OptionalPasswordColumn};
use crate::secrets::import_support::{CsvExportColumn, ImportItemDisposition};
use personal::{LastPassNoteDisposition, LastPassTypedNote};

use std::{
    collections::{HashMap, hash_map::Entry},
    fmt,
};

use crate::secrets::import_support::csv_reader::{
    BoundCsv, BoundedCsv, CsvAdmission, CsvRow, CsvRowPolicy, CsvSchema,
};
use csv::StringRecord;
use strum::IntoEnumIterator;
use thiserror::Error;

use crate::{SecretValue, SecureNoteSecret};

/// Required `LastPass` headers in diagnostic order.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, strum::EnumIter, strum::EnumString, strum::Display,
)]
#[strum(serialize_all = "lowercase", ascii_case_insensitive)]
pub enum LastPassColumn {
    Url,
    Username,
    Password,
    Extra,
    Name,
    Grouping,
    #[strum(serialize = "fav")]
    Favorite,
}

#[derive(strum::EnumString, strum::Display)]
#[strum(serialize_all = "lowercase", ascii_case_insensitive)]
enum LastPassOptionalColumn {
    Totp,
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum LastPassHeaderError {
    Duplicate(LastPassColumn),
    DuplicateTotp,
    Missing {
        first: LastPassColumn,
        remaining: Vec<LastPassColumn>,
    },
}

impl fmt::Display for LastPassHeaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(column) => {
                write!(formatter, "column `{column}` appears more than once")
            }
            Self::DuplicateTotp => write!(
                formatter,
                "column `{}` appears more than once",
                LastPassOptionalColumn::Totp
            ),
            Self::Missing { first, remaining } => {
                write!(formatter, "missing required columns: {first}")?;
                for column in remaining {
                    write!(formatter, ", {column}")?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum LastPassImportError {
    #[error("The LastPass CSV export is too large to import safely.")]
    ExportTooLarge,
    #[error("This is not a LastPass CSV export: {0}")]
    InvalidHeader(#[from] LastPassHeaderError),
    #[error("The LastPass CSV export is invalid: {0}")]
    InvalidCsv(#[from] csv::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastPassImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: crate::SecretImportSourceRecordCount,
    pub skipped_unsupported: crate::SecretImportUnsupportedRecordCount,
}

/// Only the strict `LastPass` header pass can supply this password lookup.
pub(super) struct LastPassPasswordHeader<'a> {
    indexes: &'a HashMap<LastPassColumn, usize>,
}
impl LastPassPasswordHeader<'_> {
    pub(super) fn find(self) -> CsvExportColumn {
        self.indexes
            .get(&LastPassColumn::Password)
            .copied()
            .map_or(CsvExportColumn::NotExported, CsvExportColumn::Exported)
    }
}

struct LastPassColumns {
    url: usize,
    username: usize,
    password: OptionalPasswordColumn,
    extra: usize,
    name: usize,
    grouping: usize,
    favorite: usize,
    totp: CsvExportColumn,
}
impl TryFrom<&StringRecord> for LastPassColumns {
    type Error = LastPassImportError;
    fn try_from(headers: &StringRecord) -> Result<Self, LastPassImportError> {
        let mut indexes = HashMap::new();
        let mut totp = CsvExportColumn::NotExported;
        for (index, header) in headers.iter().enumerate() {
            let name = header.trim_start_matches('\u{feff}').trim();
            if let Ok(column) = name.parse::<LastPassColumn>() {
                let Entry::Vacant(slot) = indexes.entry(column) else {
                    return Err(LastPassHeaderError::Duplicate(column).into());
                };
                slot.insert(index);
            } else if let Ok(LastPassOptionalColumn::Totp) = name.parse() {
                let CsvExportColumn::NotExported = totp else {
                    return Err(LastPassHeaderError::DuplicateTotp.into());
                };
                totp = CsvExportColumn::Exported(index);
            }
        }
        let missing = |first| LastPassHeaderError::Missing {
            first,
            remaining: LastPassColumn::iter()
                .filter(|column| *column != first && !indexes.contains_key(column))
                .collect(),
        };
        let required = |column| indexes.get(&column).copied().ok_or_else(|| missing(column));
        Ok(Self {
            url: required(LastPassColumn::Url)?,
            username: required(LastPassColumn::Username)?,
            password: OptionalPasswordColumn::try_from(LastPassPasswordHeader {
                indexes: &indexes,
            })
            .map_err(|_| missing(LastPassColumn::Password))?,
            extra: required(LastPassColumn::Extra)?,
            name: required(LastPassColumn::Name)?,
            grouping: required(LastPassColumn::Grouping)?,
            favorite: required(LastPassColumn::Favorite)?,
            totp,
        })
    }
}

struct LastPassRecord<'a> {
    record: &'a StringRecord,
    columns: &'a LastPassColumns,
}
impl<'a> LastPassRecord<'a> {
    fn field(&self, index: usize) -> &'a str {
        self.record.get(index).unwrap_or_default()
    }
    fn totp(&self) -> &'a str {
        match self.columns.totp {
            CsvExportColumn::NotExported => "",
            CsvExportColumn::Exported(index) => self.field(index),
        }
    }
}

struct LastPassMetadata<'a> {
    name: &'a str,
    website_url: &'a str,
    grouping: &'a str,
    favorite: &'a str,
    totp: &'a str,
}
impl LastPassMetadata<'_> {
    fn append_to(&self, notes: &mut String) {
        let mut metadata = Vec::new();
        if let Ok(entry) = ImportMetadataEntry::try_from(SourceLabelMetadata {
            key: "name",
            label: self.name,
            website_url: self.website_url,
        }) {
            metadata.push(entry);
        }
        if !self.grouping.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "group".to_owned().into(),
                value: self.grouping.trim().to_owned().into(),
            });
        }
        if matches!(
            self.favorite.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        ) {
            metadata.push(ImportMetadataEntry {
                key: "favorite".to_owned().into(),
                value: "true".to_owned().into(),
            });
        }
        if !self.totp.trim().is_empty() {
            metadata.push(ImportMetadataEntry {
                key: "totp".to_owned().into(),
                value: self.totp.trim().to_owned().into(),
            });
        }
        ImportMetadata {
            heading: "LastPass",
            entries: metadata,
        }
        .append_to(notes);
    }
}

enum LastPassUrl<'a> {
    SecureNote,
    Login(&'a str),
}
impl<'a> From<&'a str> for LastPassUrl<'a> {
    fn from(raw: &'a str) -> Self {
        let url = raw.trim();
        match url.trim_end_matches('/') {
            marker if marker.eq_ignore_ascii_case("http://sn") => Self::SecureNote,
            _ => Self::Login(url),
        }
    }
}

impl LastPassRecord<'_> {
    /// The whole secure note, with its original text and `LastPass` metadata.
    fn secure_note(&self, name: &str) -> SecretValue {
        let mut note = SecureNoteSecret {
            title: name.to_owned(),
            note: self.field(self.columns.extra).to_owned(),
        };
        LastPassMetadata {
            name: "",
            website_url: "",
            grouping: self.field(self.columns.grouping),
            favorite: self.field(self.columns.favorite),
            totp: self.totp(),
        }
        .append_to(&mut note.note);
        SecretValue::SecureNote(note)
    }

    fn note_disposition(&self, name: &str) -> ImportItemDisposition {
        let Some(note) = LastPassTypedNote::parse(self.field(self.columns.extra)) else {
            return ImportItemDisposition::Imported(self.secure_note(name));
        };
        match note.disposition(name) {
            LastPassNoteDisposition::MappedAndOriginal(records) => {
                records.with_record(self.secure_note(name))
            }
            LastPassNoteDisposition::Mapped(records) => records,
            LastPassNoteDisposition::Original => {
                ImportItemDisposition::Imported(self.secure_note(name))
            }
        }
    }
}
impl From<LastPassRecord<'_>> for ImportItemDisposition {
    fn from(row: LastPassRecord<'_>) -> Self {
        let name = row.field(row.columns.name).trim();
        let url = match LastPassUrl::from(row.field(row.columns.url)) {
            LastPassUrl::SecureNote => return row.note_disposition(name),
            LastPassUrl::Login("") => name,
            LastPassUrl::Login(url) => url,
        };
        let mut fields = LoginFields {
            website_url: url.to_owned(),
            username: row.field(row.columns.username).to_owned(),
            notes: row.field(row.columns.extra).to_owned(),
        };
        LastPassMetadata {
            name,
            website_url: url,
            grouping: row.field(row.columns.grouping),
            favorite: row.field(row.columns.favorite),
            totp: row.totp(),
        }
        .append_to(&mut fields.notes);
        ImportItemDisposition::Imported(row.columns.password.read(row.record).login(fields))
    }
}

/// Parse a plaintext `LastPass` generic CSV export in memory. The canonical
/// `LastPass` columns may appear in any order; additional columns are ignored.
/// Borrowed CSV input whose schema is admitted before records are converted.
///
/// ```
/// use nook_core::LastPassCsvInput;
/// let input = LastPassCsvInput::from("url,username,password,extra,name,grouping,fav\n");
/// assert!(input.plan().is_ok());
/// ```
///
/// The input cannot be reused after planning.
/// ```compile_fail,E0382
/// use nook_core::LastPassCsvInput;
/// let input = LastPassCsvInput::from("");
/// let _first = input.plan();
/// let _second = input.plan();
/// ```
///
/// The input retains its original borrowed bytes.
/// ```compile_fail,E0502
/// use nook_core::LastPassCsvInput;
/// let mut csv = String::new();
/// let input = LastPassCsvInput::from(csv.as_str());
/// csv.clear();
/// let _result = input.plan();
/// ```
///
/// ```compile_fail,E0599
/// use nook_core::LastPassCsvInput;
/// let input = LastPassCsvInput::from("");
/// let _copy = input.clone();
/// ```
///
/// The checked state cannot be obtained through a public unchecked route.
/// ```compile_fail,E0624
/// use nook_core::LastPassCsvInput;
/// let _checked = LastPassCsvInput::from("").check();
/// ```
/// The admitted reader and schema are not externally constructible.
/// ```compile_fail,E0603
/// use nook_core::lastpass_import::CheckedLastPassCsv;
/// ```
#[derive(derive_more::From)]
pub struct LastPassCsvInput<'a> {
    text: &'a str,
}
impl<'a> LastPassCsvInput<'a> {
    pub fn plan(self) -> Result<LastPassImportPlan, LastPassImportError> {
        self.check()?.collect()
    }
    fn check(self) -> Result<CheckedLastPassCsv<'a>, LastPassImportError> {
        let csv =
            BoundedCsv::try_from(self.text).map_err(|_| LastPassImportError::ExportTooLarge)?;
        let rows = csv.bind::<LastPassColumns>(())?;
        Ok(CheckedLastPassCsv { rows })
    }
}

struct CheckedLastPassCsv<'a> {
    rows: BoundCsv<'a, LastPassColumns>,
}
impl CheckedLastPassCsv<'_> {
    fn collect(self) -> Result<LastPassImportPlan, LastPassImportError> {
        let collection = self.rows.collect()?;
        Ok(LastPassImportPlan {
            items: collection.items,
            source_count: collection.source_count,
            skipped_unsupported: collection.skipped_unsupported,
        })
    }
}

impl CsvSchema for LastPassColumns {
    type Error = LastPassImportError;
    type Selection = ();
    const ROWS: CsvRowPolicy<Self::Error> = CsvRowPolicy::LastPass;
    fn admit(source: CsvAdmission<'_, Self>) -> Result<Self, Self::Error> {
        Self::try_from(source.headers)
    }
    fn convert(&self, record: &StringRecord) -> Result<CsvRow, Self::Error> {
        Ok(ImportItemDisposition::from(LastPassRecord {
            record,
            columns: self,
        })
        .into())
    }
}
#[cfg(test)]
mod tests {
    use super::{LastPassColumn, LastPassCsvInput, LastPassHeaderError, LastPassImportError};
    use crate::{LoginSecret, SecretValue, SecureNoteSecret};

    #[test]
    fn duplicate_headers_precede_missing_columns_without_shared_normalization() -> anyhow::Result<()>
    {
        struct Rejection {
            csv: &'static str,
            reason: LastPassHeaderError,
            diagnostic: &'static str,
        }
        for expected in [
            Rejection {
                csv: "url,url\n",
                reason: LastPassHeaderError::Duplicate(LastPassColumn::Url),
                diagnostic: "column `url` appears more than once",
            },
            Rejection {
                csv: "totp,TOTP\n",
                reason: LastPassHeaderError::DuplicateTotp,
                diagnostic: "column `totp` appears more than once",
            },
            Rejection {
                csv: "url,user_name,password,extra,name,grouping,fav\n",
                reason: LastPassHeaderError::Missing {
                    first: LastPassColumn::Username,
                    remaining: vec![],
                },
                diagnostic: "missing required columns: username",
            },
            Rejection {
                csv: "url,username,secret,pass_word,extra,name,grouping,fav\n",
                reason: LastPassHeaderError::Missing {
                    first: LastPassColumn::Password,
                    remaining: vec![],
                },
                diagnostic: "missing required columns: password",
            },
            Rejection {
                csv: "url,username,password,extra,name,grouping,favorite\n",
                reason: LastPassHeaderError::Missing {
                    first: LastPassColumn::Favorite,
                    remaining: vec![],
                },
                diagnostic: "missing required columns: fav",
            },
            Rejection {
                csv: "url\n",
                reason: LastPassHeaderError::Missing {
                    first: LastPassColumn::Username,
                    remaining: vec![
                        LastPassColumn::Password,
                        LastPassColumn::Extra,
                        LastPassColumn::Name,
                        LastPassColumn::Grouping,
                        LastPassColumn::Favorite,
                    ],
                },
                diagnostic: "missing required columns: username, password, extra, name, grouping, fav",
            },
        ] {
            let Err(error) = LastPassCsvInput::from(expected.csv).plan() else {
                anyhow::bail!("invalid LastPass headers were accepted");
            };
            assert_eq!(
                error.to_string(),
                format!("This is not a LastPass CSV export: {}", expected.diagnostic)
            );
            let LastPassImportError::InvalidHeader(reason) = error else {
                return Err(error.into());
            };
            assert_eq!(reason, expected.reason);
        }
        Ok(())
    }

    #[test]
    fn checked_collection_preserves_raw_fields_and_imported_item_count() -> anyhow::Result<()> {
        let csv = concat!(
            "password,username,url,extra,name,grouping,fav\n",
            " 密碼 , user , https://example.com , note ,https://example.com,,\n",
            ",,,,,,\n",
        );
        let checked = LastPassCsvInput::from(csv).check()?;
        let plan = checked.collect()?;
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "https://example.com".to_owned(),
                username: " user ".to_owned(),
                password: " 密碼 ".to_owned(),
                notes: " note ".to_owned(),
            })]
        );
        Ok(())
    }

    #[test]
    fn secure_note_marker_and_metadata_keep_original_case_rules() -> anyhow::Result<()> {
        let csv = concat!(
            "url,username,password,extra,name,grouping,fav,totp\n",
            " HTTP://SN/// ,,, raw note , Title , Group , YeS , raw-totp \n",
            "https://sn,,,note,Title,,false,\n",
        );
        let plan = LastPassCsvInput::from(csv).plan()?;
        assert_eq!(
            *plan
                .items
                .first()
                .unwrap_or_else(|| panic!("import fixture must contain a note")),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "Title".to_owned(),
                note:
                    " raw note \n\n## LastPass\n- group: Group\n- favorite: true\n- totp: raw-totp"
                        .to_owned(),
            })
        );
        assert!(
            matches!(plan.items.get(1), Some(SecretValue::Login(login)) if login.website_url == "https://sn")
        );
        Ok(())
    }

    #[test]
    fn blank_records_do_not_gain_the_other_importers_row_limit() -> anyhow::Result<()> {
        let csv = format!(
            "url,username,password,extra,name,grouping,fav\n{}",
            ",,,,,,\n".repeat(100_001)
        );
        let plan = LastPassCsvInput::from(csv.as_str()).plan()?;
        assert!(plan.items.is_empty());
        assert_eq!(plan.source_count, 0.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        Ok(())
    }

    #[test]
    fn converts_logins_and_secure_notes_with_quoted_multiline_values() -> anyhow::Result<()> {
        let export = concat!(
            "url,username,password,extra,name,grouping,fav\n",
            "https://github.com/login,alice,secret,\"Recovery codes,\nelsewhere\",GitHub,Work,1\n",
            "http://sn,,,\"# Private note\n\nKeep offline\",Recovery,Personal,0\n",
        );
        let plan = LastPassCsvInput::from(export).plan()?;
        assert_eq!(plan.source_count, 2.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert_eq!(
            *plan.items.first().unwrap_or_else(|| panic!("import fixture must contain a login")),
            SecretValue::Login(LoginSecret {
                website_url: "https://github.com/login".to_owned(),
                username: "alice".to_owned(),
                password: "secret".to_owned(),
                notes: "Recovery codes,\nelsewhere\n\n## LastPass\n- name: GitHub\n- group: Work\n- favorite: true"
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
                note: "# Private note\n\nKeep offline\n\n## LastPass\n- group: Personal".to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn accepts_reordered_headers_bom_extra_columns_and_blank_rows() -> anyhow::Result<()> {
        let export = concat!(
            "\u{feff}name,password,url,extra,username,fav,grouping,totp,ignored\n",
            "Router,router-secret,,note,admin,false,Home,otpauth://totp/router?secret=ABC,value\n",
            ",,,,,,,,\n",
        );
        let plan = LastPassCsvInput::from(export).plan()?;
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(
            plan.items,
            vec![SecretValue::Login(LoginSecret {
                website_url: "Router".to_owned(),
                username: "admin".to_owned(),
                password: "router-secret".to_owned(),
                notes: concat!(
                    "note\n\n## LastPass\n- group: Home\n",
                    "- totp: otpauth://totp/router?secret=ABC",
                )
                .to_owned(),
            })]
        );
        Ok(())
    }
}
