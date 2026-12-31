#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Selected bounded data entry owns its archive and admitted entry index.
use super::{PreparedExport, ProtonPassImportError};
use std::io::{Cursor, Read};
use zeroize::Zeroizing;
use zip::ZipArchive;
pub(super) const MAX_EXPORT_DATA_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const DATA_FILE: &str = "Proton Pass/data.json";
enum DataFormat {
    Json,
    Pgp,
}
pub(super) struct ProtonPassArchive<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
}
impl<'a> ProtonPassArchive<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, ProtonPassImportError> {
        Ok(Self {
            archive: ZipArchive::new(Cursor::new(bytes)).map_err(ProtonPassImportError::invalid)?,
        })
    }
    pub(super) fn select_data(
        mut self,
    ) -> Result<SelectedProtonPassData<'a>, ProtonPassImportError> {
        let mut selected = None;
        for index in 0..self.archive.len() {
            let file = self
                .archive
                .by_index(index)
                .map_err(ProtonPassImportError::invalid)?;
            let name = file.name().map_err(ProtonPassImportError::invalid)?;
            let format = match name.as_ref() {
                DATA_FILE => DataFormat::Json,
                "data.pgp" => DataFormat::Pgp,
                _ if name.ends_with("/data.pgp") => DataFormat::Pgp,
                _ => continue,
            };
            if selected.replace((index, format)).is_some() {
                return Err(ProtonPassImportError::InvalidExport(
                    "ambiguous data files".to_owned(),
                ));
            }
        }
        let (index, format) = selected.ok_or(ProtonPassImportError::MissingDataFile)?;
        if self
            .archive
            .by_index(index)
            .map_err(ProtonPassImportError::invalid)?
            .size()
            > MAX_EXPORT_DATA_BYTES
        {
            return Err(ProtonPassImportError::ExportTooLarge);
        }
        Ok(SelectedProtonPassData {
            archive: self,
            index,
            format,
        })
    }
}
/// The selected entry is private and cannot be replaced by an unadmitted file.
/// ```compile_fail,E0603
/// use nook_core::proton_pass_import::archive::SelectedProtonPassData;
/// ```
pub(super) struct SelectedProtonPassData<'bytes> {
    archive: ProtonPassArchive<'bytes>,
    index: usize,
    format: DataFormat,
}
#[cfg(test)]
impl<'bytes> SelectedProtonPassData<'bytes> {
    fn cancel(self) -> ProtonPassArchive<'bytes> {
        self.archive
    }
}

impl SelectedProtonPassData<'_> {
    pub(super) fn prepare(self, password: &str) -> Result<PreparedExport, ProtonPassImportError> {
        match self.format {
            DataFormat::Json => PreparedExport::plain(&self.read()?),
            DataFormat::Pgp => PreparedExport::encrypted(self.read()?.as_bytes(), password),
        }
    }

    fn read(mut self) -> Result<Zeroizing<String>, ProtonPassImportError> {
        let mut json = Zeroizing::new(String::new());
        self.archive
            .archive
            .by_index(self.index)
            .map_err(ProtonPassImportError::invalid)?
            .take(MAX_EXPORT_DATA_BYTES + 1)
            .read_to_string(&mut json)
            .map_err(ProtonPassImportError::invalid)?;
        if u64::try_from(json.len()).unwrap_or(u64::MAX) > MAX_EXPORT_DATA_BYTES {
            return Err(ProtonPassImportError::ExportTooLarge);
        }
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ProtonPassZipFixture;
    use super::super::{ProtonPassImportError, ProtonPassImportInput};
    use super::{DATA_FILE, MAX_EXPORT_DATA_BYTES, ProtonPassArchive};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn mixed_plain_and_encrypted_data_is_rejected_in_both_orders() -> anyhow::Result<()> {
        for names in [["data.pgp", DATA_FILE], [DATA_FILE, "nested/data.pgp"]] {
            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            for name in names {
                writer.start_file(name, SimpleFileOptions::default())?;
                writer.write_all(if name == DATA_FILE {
                    br#"{"vaults":{}}"#
                } else {
                    b"encrypted"
                })?;
            }
            let bytes = writer.finish()?.into_inner();
            for password in ["", "nook-synthetic"] {
                assert!(matches!(
                    ProtonPassImportInput::from(bytes.as_slice()).prepare(password),
                    Err(ProtonPassImportError::InvalidExport(_))
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn selected_entry_reads_original_bytes_and_cancellation_returns_archive() -> anyhow::Result<()>
    {
        let json = r#"{"vaults":{}}"#;
        let bytes = ProtonPassZipFixture {
            name: DATA_FILE,
            data: json.as_bytes(),
        }
        .build()?;
        let archive = ProtonPassArchive::open(&bytes)?;
        let archive = archive.select_data()?.cancel();
        let selected = archive.select_data()?;
        assert_eq!(selected.read()?.as_str(), json);
        Ok(())
    }

    #[test]
    fn invalid_utf8_selected_data_preserves_archive_error() -> anyhow::Result<()> {
        let bytes = ProtonPassZipFixture {
            name: DATA_FILE,
            data: &[0xff],
        }
        .build()?;
        assert!(matches!(
            ProtonPassImportInput::from(bytes.as_slice()).plan(),
            Err(ProtonPassImportError::InvalidExport(_))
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
        let mut json = " ".repeat(usize::try_from(MAX_EXPORT_DATA_BYTES)?);
        json.push_str(r#"{"vaults":{}}"#);
        assert!(
            ProtonPassImportInput::from(json.as_bytes())
                .plan()?
                .items
                .is_empty()
        );
        let bytes = ProtonPassZipFixture {
            name: DATA_FILE,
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
