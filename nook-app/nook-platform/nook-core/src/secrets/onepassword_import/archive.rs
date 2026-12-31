#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Bounded archive reads and format admission bound to the original ZIP.
use super::items::ExportData;
use super::{OnePasswordImportError, OnePasswordImportPlan};
use serde::Deserialize;
use std::io::{Cursor, Read};
use zip::{ZipArchive, result::ZipError};
#[derive(Debug, Deserialize)]
#[serde(from = "u32")]
enum ExportVersion {
    V3,
    Unsupported(super::UnsupportedOnePasswordExportVersion),
}

impl From<u32> for ExportVersion {
    fn from(version: u32) -> Self {
        match version {
            3 => Self::V3,
            value => Self::Unsupported(value.into()),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(from = "String")]
enum ExportDescription {
    Unencrypted,
    Unsupported,
}

impl From<String> for ExportDescription {
    fn from(description: String) -> Self {
        match description.as_str() {
            "1Password Unencrypted Export" => Self::Unencrypted,
            _ => Self::Unsupported,
        }
    }
}
pub(super) const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
const MAX_EXPORT_DATA_BYTES: u64 = 64 * 1024 * 1024;
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportAttributes {
    version: ExportVersion,
    description: ExportDescription,
}

pub(super) struct OnePasswordArchive<'a> {
    archive: BoundedOnePasswordZip<'a>,
}
impl<'a> OnePasswordArchive<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, OnePasswordImportError> {
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(OnePasswordImportError::ArchiveTooLarge);
        }
        Ok(Self {
            archive: BoundedOnePasswordZip {
                archive: ZipArchive::new(Cursor::new(bytes))?,
            },
        })
    }
    pub(super) fn check(self) -> Result<CheckedOnePasswordArchive<'a>, OnePasswordImportError> {
        let read = self.archive.read(OnePasswordEntry::Attributes)?;
        let attributes_json = read.text;
        let attributes: ExportAttributes = serde_json::from_str(&attributes_json)
            .map_err(|_| OnePasswordImportError::InvalidAttributes)?;
        if let ExportDescription::Unsupported = attributes.description {
            return Err(OnePasswordImportError::InvalidArchive(
                "export.attributes has an unexpected description".to_owned(),
            ));
        }
        if let ExportVersion::Unsupported(version) = attributes.version {
            return Err(OnePasswordImportError::UnsupportedVersion(version));
        }
        Ok(CheckedOnePasswordArchive {
            archive: read.archive,
        })
    }
}
/// Consumers cannot construct an admitted archive or replace its ZIP.
/// ```compile_fail,E0603
/// use nook_core::onepassword_import::archive::CheckedOnePasswordArchive;
/// ```
pub(super) struct CheckedOnePasswordArchive<'a> {
    archive: BoundedOnePasswordZip<'a>,
}
impl CheckedOnePasswordArchive<'_> {
    pub(super) fn plan(self) -> Result<OnePasswordImportPlan, OnePasswordImportError> {
        let data = self.archive.read(OnePasswordEntry::Data)?;
        ExportData::try_from(data.text.as_str()).map(ExportData::plan)
    }
}
#[derive(Clone, Copy)]
enum OnePasswordEntry {
    Attributes,
    Data,
}
struct OnePasswordEntrySpec {
    name: &'static str,
    max_bytes: u64,
    too_large: OnePasswordImportError,
}

impl From<OnePasswordEntry> for OnePasswordEntrySpec {
    fn from(entry: OnePasswordEntry) -> Self {
        match entry {
            OnePasswordEntry::Attributes => Self {
                name: "export.attributes",
                max_bytes: 64 * 1024,
                too_large: OnePasswordImportError::ArchiveTooLarge,
            },
            OnePasswordEntry::Data => Self {
                name: "export.data",
                max_bytes: MAX_EXPORT_DATA_BYTES,
                too_large: OnePasswordImportError::ExportDataTooLarge,
            },
        }
    }
}

struct BoundedOnePasswordZip<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
}
struct ReadOnePasswordEntry<'a> {
    archive: BoundedOnePasswordZip<'a>,
    text: zeroize::Zeroizing<String>,
}
impl<'a> BoundedOnePasswordZip<'a> {
    fn read(
        mut self,
        entry: OnePasswordEntry,
    ) -> Result<ReadOnePasswordEntry<'a>, OnePasswordImportError> {
        let OnePasswordEntrySpec {
            name,
            max_bytes,
            too_large,
        } = entry.into();
        let file = self.archive.by_name(name).map_err(|error| match error {
            ZipError::FileNotFound => OnePasswordImportError::MissingEntry(name),
            other => other.into(),
        })?;
        if file.size() > max_bytes {
            return Err(too_large);
        }
        let mut text = zeroize::Zeroizing::new(String::new());
        file.take(max_bytes + 1)
            .read_to_string(&mut text)
            .map_err(ZipError::from)?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > max_bytes {
            return Err(too_large);
        }
        Ok(ReadOnePasswordEntry {
            archive: self,
            text,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::OnePasswordArchiveFixture;
    use super::{MAX_EXPORT_DATA_BYTES, OnePasswordArchive, OnePasswordImportError};

    #[test]
    fn admission_retains_original_archive_until_consuming_data_read() -> anyhow::Result<()> {
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: "invalid data",
        }
        .build()?;
        let original = bytes.clone();
        let checked = OnePasswordArchive::open(&bytes)?.check()?;
        assert!(matches!(
            checked.plan(),
            Err(OnePasswordImportError::InvalidData)
        ));
        assert_eq!(bytes, original);
        Ok(())
    }

    #[test]
    fn dropping_admission_preserves_original_input() -> anyhow::Result<()> {
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: r#"{"accounts":[]}"#,
        }
        .build()?;
        let original = bytes.clone();
        {
            let _checked = OnePasswordArchive::open(&bytes)?.check()?;
        }
        assert_eq!(bytes, original);
        assert!(
            OnePasswordArchive::open(&bytes)?
                .check()?
                .plan()?
                .items
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn description_rejection_precedes_version_and_data_errors() -> anyhow::Result<()> {
        let bytes = OnePasswordArchiveFixture {
            attributes: r#"{"version":4,"description":"wrong"}"#,
            data: "invalid data",
        }
        .build()?;
        match OnePasswordArchive::open(&bytes)?.check() {
            Err(OnePasswordImportError::InvalidArchive(message)) => {
                assert_eq!(message, "export.attributes has an unexpected description");
            }
            _ => anyhow::bail!("description must reject first"),
        }
        Ok(())
    }

    #[test]
    fn oversized_attributes_reject_before_json_parsing() -> anyhow::Result<()> {
        let attributes = "x".repeat(64 * 1024 + 1);
        let bytes = OnePasswordArchiveFixture {
            attributes: &attributes,
            data: "invalid data",
        }
        .build()?;
        assert!(matches!(
            OnePasswordArchive::open(&bytes)?.check(),
            Err(OnePasswordImportError::ArchiveTooLarge)
        ));
        Ok(())
    }

    #[test]
    fn oversized_data_is_rejected_only_after_attribute_admission() -> anyhow::Result<()> {
        let data = "x".repeat(usize::try_from(MAX_EXPORT_DATA_BYTES)? + 1);
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: &data,
        }
        .build()?;
        let checked = OnePasswordArchive::open(&bytes)?.check()?;
        assert!(matches!(
            checked.plan(),
            Err(OnePasswordImportError::ExportDataTooLarge)
        ));
        Ok(())
    }
}
