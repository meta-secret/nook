#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Keeper header aliases and ordered custom-field schema.
use super::super::import_support::{CsvHeader, CsvHeaders};
use super::{KeeperColumn, KeeperImportError};
use crate::secrets::import_support::CsvExportColumn;
use crate::secrets::import_support::csv_reader::OptionalPasswordColumn;
use csv::StringRecord;
use std::{collections, num::ParseIntError};

#[derive(Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum KeeperOptionalColumn {
    Folder,
    SharedFolder,
}

impl KeeperOptionalColumn {
    fn find(self, headers: &CsvHeaders) -> CsvExportColumn {
        headers.find_variant(self)
    }
}

#[derive(Clone)]
pub(super) struct KeeperColumns {
    pub(super) folder: CsvExportColumn,
    pub(super) title: usize,
    pub(super) login: usize,
    pub(super) password: OptionalPasswordColumn,
    pub(super) website: usize,
    pub(super) notes: usize,
    pub(super) shared_folder: CsvExportColumn,
    pub(super) custom_fields: Vec<CustomFieldColumn>,
}

#[derive(Clone)]
pub(super) enum CustomFieldColumn {
    Named {
        name: String,
        value_index: usize,
    },
    Paired {
        name_index: usize,
        value_index: usize,
    },
    Blob {
        index: usize,
    },
}

struct KeeperHeaders<'a> {
    record: &'a StringRecord,
    headers: CsvHeaders,
}
impl TryFrom<&StringRecord> for KeeperColumns {
    type Error = KeeperImportError;
    fn try_from(record: &StringRecord) -> Result<Self, Self::Error> {
        Self::try_from(KeeperHeaders::from(record))
    }
}
impl<'a> From<&'a StringRecord> for KeeperHeaders<'a> {
    fn from(record: &'a StringRecord) -> Self {
        Self {
            record,
            headers: CsvHeaders::from(record),
        }
    }
}

impl TryFrom<KeeperHeaders<'_>> for KeeperColumns {
    type Error = KeeperImportError;

    fn try_from(input: KeeperHeaders<'_>) -> Result<Self, Self::Error> {
        let folder = KeeperOptionalColumn::Folder.find(&input.headers);
        let title = KeeperColumn::Title.require(&input.headers)?;
        let login = KeeperColumn::Login.require(&input.headers)?;
        let password = KeeperColumn::Password
            .find(&input.headers)
            .allow_empty_password(KeeperImportError::MissingColumn(KeeperColumn::Password))?;
        let website = KeeperColumn::WebsiteAddress.require(&input.headers)?;
        let notes = KeeperColumn::Notes.require(&input.headers)?;
        let shared_folder = KeeperOptionalColumn::SharedFolder.find(&input.headers);

        let known = [
            folder,
            CsvExportColumn::Exported(title),
            CsvExportColumn::Exported(login),
            KeeperColumn::Password.find(&input.headers),
            CsvExportColumn::Exported(website),
            CsvExportColumn::Exported(notes),
            shared_folder,
        ]
        .into_iter()
        .filter_map(|column| match column {
            CsvExportColumn::Exported(index) => Some(index),
            CsvExportColumn::NotExported => None,
        })
        .collect::<collections::HashSet<_>>();

        Ok(Self {
            folder,
            title,
            login,
            password,
            website,
            notes,
            shared_folder,
            custom_fields: input.custom_columns(&known),
        })
    }
}

impl KeeperHeaders<'_> {
    fn custom_columns(&self, known: &collections::HashSet<usize>) -> Vec<CustomFieldColumn> {
        let mut paired = collections::BTreeMap::<usize, KeeperCustomPairColumns>::new();
        let mut named = Vec::new();
        let mut blob = CsvExportColumn::NotExported;
        let mut trailing = Vec::new();

        for (index, header) in self.record.iter().enumerate() {
            if known.contains(&index) {
                continue;
            }
            let raw = header.trim_start_matches('\u{feff}').trim();
            if raw.is_empty() {
                continue;
            }
            match KeeperCustomHeader::from(raw) {
                KeeperCustomHeader::Pair(pair) => {
                    let entry = paired.entry(pair.index).or_default();
                    match pair.component {
                        KeeperCustomPairComponent::Name => {
                            entry.name = CsvExportColumn::Exported(index);
                        }
                        KeeperCustomPairComponent::Value => {
                            entry.value = CsvExportColumn::Exported(index);
                        }
                    }
                }
                KeeperCustomHeader::Blob => blob = CsvExportColumn::Exported(index),
                KeeperCustomHeader::Named => named.push(CustomFieldColumn::Named {
                    name: raw.to_owned(),
                    value_index: index,
                }),
                KeeperCustomHeader::Trailing => trailing.push(index),
            }
        }

        let mut custom_fields = Vec::new();
        for (_, pair) in paired {
            if let (CsvExportColumn::Exported(name_index), CsvExportColumn::Exported(value_index)) =
                (pair.name, pair.value)
            {
                custom_fields.push(CustomFieldColumn::Paired {
                    name_index,
                    value_index,
                });
            }
        }
        custom_fields.append(&mut named);
        if let CsvExportColumn::Exported(index) = blob {
            custom_fields.push(CustomFieldColumn::Blob { index });
        } else {
            for chunk in trailing.chunks(2) {
                match *chunk {
                    [name_index, value_index] => {
                        custom_fields.push(CustomFieldColumn::Paired {
                            name_index,
                            value_index,
                        });
                    }
                    [index] => custom_fields.push(CustomFieldColumn::Blob { index }),
                    _ => {}
                }
            }
        }

        custom_fields
    }
}
// Custom fields are resolved in record order, so later blobs and pair components win.
enum KeeperCustomHeader {
    Pair(KeeperCustomPairHeader),
    Blob,
    Named,
    Trailing,
}

impl From<&str> for KeeperCustomHeader {
    fn from(raw: &str) -> Self {
        if let Ok(pair) = KeeperCustomPairHeader::try_from(raw) {
            return Self::Pair(pair);
        }
        match CsvHeader::from(raw).normalized().as_str() {
            "customfields" => Self::Blob,
            _ if raw.starts_with('$') => Self::Named,
            _ => Self::Trailing,
        }
    }
}

#[derive(Default)]
struct KeeperCustomPairColumns {
    name: CsvExportColumn,
    value: CsvExportColumn,
}
enum KeeperCustomPairComponent {
    Name,
    Value,
}
#[derive(Debug, thiserror::Error)]
enum KeeperCustomHeaderError {
    #[error("unrecognized custom field header")]
    Unrecognized,
    #[error("invalid custom field index")]
    Index(#[from] ParseIntError),
    #[error("custom field indices start at one")]
    Zero,
}
struct KeeperCustomPairHeader {
    index: usize,
    component: KeeperCustomPairComponent,
}
impl TryFrom<&str> for KeeperCustomPairHeader {
    type Error = KeeperCustomHeaderError;
    fn try_from(header: &str) -> Result<Self, Self::Error> {
        let trimmed = header.trim();
        let lower = trimmed.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("custom field")
            .ok_or(KeeperCustomHeaderError::Unrecognized)?;
        let rest = rest.trim_start();
        let (number, kind) = if let Some(rest) = rest.strip_suffix(" name") {
            (rest.trim(), KeeperCustomPairComponent::Name)
        } else {
            let rest = rest
                .strip_suffix(" value")
                .ok_or(KeeperCustomHeaderError::Unrecognized)?;
            (rest.trim(), KeeperCustomPairComponent::Value)
        };
        let index = number.parse::<usize>()?;
        if let 0 = index {
            return Err(KeeperCustomHeaderError::Zero);
        }
        Ok(Self {
            index,
            component: kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CsvExportColumn, CustomFieldColumn, KeeperColumns, KeeperCustomPairComponent,
        KeeperCustomPairHeader,
    };
    use csv::StringRecord;

    #[test]
    fn aliases_choose_primary_name_before_earlier_alias_columns() -> anyhow::Result<()> {
        let headers = StringRecord::from(vec![
            "Name",
            "Username",
            "Login URL",
            "Note",
            "Title",
            "Login",
            "Password",
            "Website Address",
            "Notes",
            "Title",
        ]);
        let columns = KeeperColumns::try_from(&headers)?;
        assert_eq!(columns.title, 4);
        assert_eq!(columns.login, 5);
        assert_eq!(columns.website, 7);
        assert_eq!(columns.notes, 8);
        Ok(())
    }

    #[test]
    fn duplicate_folders_select_first_and_custom_blobs_select_last() -> anyhow::Result<()> {
        let headers = StringRecord::from(vec![
            "Title",
            "Login",
            "Password",
            "Website Address",
            "Notes",
            "Folder",
            "SharedFolder",
            "folder",
            "Shared Folder",
            "Custom Fields",
            "custom_fields",
            "$kind",
        ]);
        let columns = KeeperColumns::try_from(&headers)?;
        assert_eq!(columns.folder, CsvExportColumn::Exported(5));
        assert_eq!(columns.shared_folder, CsvExportColumn::Exported(6));
        assert!(matches!(
            columns.custom_fields.as_slice(),
            [
                CustomFieldColumn::Named {
                    value_index: 11,
                    ..
                },
                CustomFieldColumn::Blob { index: 10 },
            ]
        ));
        Ok(())
    }

    #[test]
    fn paired_headers_keep_positive_index_and_component_rules() {
        for header in [
            "Custom Field0 Name",
            "Custom Field-1 Value",
            "Custom Field1 Other",
            "Field1 Name",
        ] {
            assert!(KeeperCustomPairHeader::try_from(header).is_err());
        }
        let Ok(pair) = KeeperCustomPairHeader::try_from("  CUSTOM FIELD 12 VALUE  ") else {
            panic!("expected value component")
        };
        assert_eq!(pair.index, 12);
        assert!(matches!(pair.component, KeeperCustomPairComponent::Value));
    }

    #[test]
    fn numbered_pairs_sort_and_duplicate_components_choose_last_column() -> anyhow::Result<()> {
        let headers = StringRecord::from(vec![
            "Title",
            "Login",
            "Password",
            "Website Address",
            "Notes",
            "Custom Field2 Name",
            "Custom Field2 Value",
            "Custom Field1 Name",
            "Custom Field1 Value",
            "Custom Field1 Name",
            "Custom Field3 Name",
            "$type",
        ]);
        let columns = KeeperColumns::try_from(&headers)?;
        assert!(matches!(
            columns.custom_fields.as_slice(),
            [
                CustomFieldColumn::Paired {
                    name_index: 9,
                    value_index: 8
                },
                CustomFieldColumn::Paired {
                    name_index: 5,
                    value_index: 6
                },
                CustomFieldColumn::Named {
                    value_index: 11,
                    ..
                }
            ]
        ));
        Ok(())
    }
}
