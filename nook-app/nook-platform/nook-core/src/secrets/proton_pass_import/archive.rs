#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Unique selected data is read only after checking for ambiguous entries.
use super::{ArmoredProtonExport, PreparedExport, ProtonPassExportError, ProtonPassImportError};
use crate::secrets::import_support::archive::{
    ArchiveEntry, ArchiveIndex, EntryError, OpenedArchive,
};
use zeroize::Zeroizing;
struct ProtonDataMember {
    index: ArchiveIndex,
    format: DataFormat,
}
enum DataFormat {
    Json,
    Pgp,
}
#[derive(derive_more::From)]
pub(super) struct ProtonPassArchive<'a> {
    archive: OpenedArchive<'a>,
}
impl ProtonPassArchive<'_> {
    pub(super) const DATA_FILE: &'static str = "Proton Pass/data.json";
    pub(super) fn select_data(mut self) -> Result<SelectedProtonPassData, ProtonPassImportError> {
        let mut selected = None;
        for index in self.archive.indices() {
            let name = self.archive.name(index)?;
            let format = match name.as_str() {
                Self::DATA_FILE => DataFormat::Json,
                "data.pgp" => DataFormat::Pgp,
                _ if name.ends_with("/data.pgp") => DataFormat::Pgp,
                _ => continue,
            };
            if let Some(_previous) = selected.replace(ProtonDataMember { index, format }) {
                return Err(ProtonPassExportError::AmbiguousDataFiles.into());
            }
        }
        let ProtonDataMember { index, format } =
            selected.ok_or(ProtonPassImportError::MissingDataFile)?;
        let text =
            self.archive
                .read(ArchiveEntry::ProtonData(index))
                .map_err(|error| match error {
                    EntryError::TooLarge => ProtonPassImportError::ExportTooLarge,
                    EntryError::Invalid | EntryError::Missing(_) => {
                        ProtonPassExportError::InvalidContents.into()
                    }
                })?;
        Ok(SelectedProtonPassData(match format {
            DataFormat::Json => SelectedContent::Json(text),
            DataFormat::Pgp => SelectedContent::Pgp(text),
        }))
    }
}
/// The selected entry is private and cannot be replaced by an unadmitted file.
/// ```compile_fail,E0603
/// use nook_core::proton_pass_import::archive::SelectedProtonPassData;
/// ```
pub(super) struct SelectedProtonPassData(SelectedContent);
enum SelectedContent {
    Json(Zeroizing<String>),
    Pgp(Zeroizing<String>),
}

impl SelectedProtonPassData {
    pub(super) fn prepare(
        self,
        password: &str,
    ) -> Result<PreparedExport<'_>, ProtonPassImportError> {
        match self.0 {
            SelectedContent::Json(json) => PreparedExport::plain(&json),
            SelectedContent::Pgp(armor) => PreparedExport::try_from(ArmoredProtonExport {
                armor: armor.as_bytes(),
                password,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ProtonPassZipFixture;
    use super::super::{ProtonPassExportError, ProtonPassImportError, ProtonPassImportInput};
    use super::{ArchiveEntry, ProtonPassArchive};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn mixed_plain_and_encrypted_data_is_rejected_in_both_orders() -> anyhow::Result<()> {
        let json = ProtonPassZipFixture {
            name: ProtonPassArchive::DATA_FILE,
            data: br#"{"vaults":{}}"#,
        };
        let armor = ProtonPassZipFixture {
            name: "data.pgp",
            data: b"encrypted",
        };
        let nested = ProtonPassZipFixture {
            name: "nested/data.pgp",
            data: b"encrypted",
        };
        for files in [[&armor, &json], [&json, &nested]] {
            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            for file in files {
                writer.start_file(file.name, SimpleFileOptions::default())?;
                writer.write_all(file.data)?;
            }
            let bytes = writer.finish()?.into_inner();
            for password in ["", "nook-synthetic"] {
                assert!(matches!(
                    ProtonPassImportInput::from(bytes.as_slice()).prepare(password),
                    Err(ProtonPassImportError::InvalidExport(
                        ProtonPassExportError::AmbiguousDataFiles
                    ))
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn invalid_utf8_selected_data_preserves_archive_error() -> anyhow::Result<()> {
        let bytes = ProtonPassZipFixture {
            name: ProtonPassArchive::DATA_FILE,
            data: &[0xff],
        }
        .build()?;
        assert!(matches!(
            ProtonPassImportInput::from(bytes.as_slice()).plan(),
            Err(ProtonPassImportError::InvalidExport(
                ProtonPassExportError::InvalidContents
            ))
        ));
        Ok(())
    }

    #[test]
    fn encrypted_filename_detection_preserves_case_and_suffix_rules() -> anyhow::Result<()> {
        for (name, encrypted) in [
            ("data.pgp", true),
            ("nested/data.pgp", true),
            ("nested/DATA.PGP", false),
            ("otherdata.pgp", false),
        ] {
            let bytes = ProtonPassZipFixture {
                name,
                data: b"encrypted",
            }
            .build()?;
            match ProtonPassImportInput::from(bytes.as_slice()).plan() {
                Err(ProtonPassImportError::EncryptedExport) => {
                    assert!(encrypted);
                }
                Err(ProtonPassImportError::MissingDataFile) => {
                    assert!(!encrypted);
                }
                _ => anyhow::bail!("missing data must retain filename classification"),
            }
        }
        Ok(())
    }

    #[test]
    fn zip_limit_does_not_reduce_plain_json_allowance() -> anyhow::Result<()> {
        let mut json = " ".repeat(usize::try_from(ArchiveEntry::MAX_EXPORT_DATA_BYTES)?);
        json.push_str(r#"{"vaults":{}}"#);
        assert!(
            ProtonPassImportInput::from(json.as_bytes())
                .plan()?
                .items
                .is_empty()
        );
        let bytes = ProtonPassZipFixture {
            name: ProtonPassArchive::DATA_FILE,
            data: json.as_bytes(),
        }
        .build()?;
        assert!(matches!(
            ProtonPassImportInput::from(bytes.as_slice()).plan(),
            Err(ProtonPassImportError::ExportTooLarge)
        ));
        Ok(())
    }
}
