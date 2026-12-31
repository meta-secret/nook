#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Bounded archive reads and format admission bound to the original ZIP.
use super::items::ExportData;
use super::{OnePasswordImportError, OnePasswordImportPlan};
use crate::secrets::import_support::archive::{ArchiveError, OpenedArchive};
use serde::Deserialize;
use std::io::Read;
use zip::result;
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
const MAX_EXPORT_DATA_BYTES: u64 = 64 * 1024 * 1024;
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportAttributes {
    version: ExportVersion,
    description: ExportDescription,
}

pub(super) struct OnePasswordArchive<'a> {
    archive: OpenedArchive<'a>,
}
impl<'a> TryFrom<&'a [u8]> for OnePasswordArchive<'a> {
    type Error = OnePasswordImportError;
    fn try_from(bytes: &'a [u8]) -> Result<Self, Self::Error> {
        let archive = OpenedArchive::try_from(bytes).map_err(|error| match error {
            ArchiveError::TooLarge => OnePasswordImportError::ArchiveTooLarge,
            ArchiveError::Invalid => OnePasswordImportError::archive(error),
        })?;
        Ok(Self { archive })
    }
}
impl<'a> OnePasswordArchive<'a> {
    pub(super) fn check(mut self) -> Result<CheckedOnePasswordArchive<'a>, OnePasswordImportError> {
        let attributes_json = OnePasswordEntry {
            name: "export.attributes",
            max_bytes: 64 * 1024,
            too_large: OnePasswordImportError::ArchiveTooLarge,
        }
        .read(&mut self.archive)?;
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
            archive: self.archive,
        })
    }
}
/// Consumers cannot construct an admitted archive or replace its ZIP.
/// ```compile_fail,E0603
/// use nook_core::onepassword_import::archive::CheckedOnePasswordArchive;
/// ```
pub(super) struct CheckedOnePasswordArchive<'a> {
    archive: OpenedArchive<'a>,
}
impl CheckedOnePasswordArchive<'_> {
    pub(super) fn plan(mut self) -> Result<OnePasswordImportPlan, OnePasswordImportError> {
        let data = OnePasswordEntry {
            name: "export.data",
            max_bytes: MAX_EXPORT_DATA_BYTES,
            too_large: OnePasswordImportError::ExportDataTooLarge,
        }
        .read(&mut self.archive)?;
        ExportData::try_from(data.as_str()).map(ExportData::plan)
    }
}
struct OnePasswordEntry {
    name: &'static str,
    max_bytes: u64,
    too_large: OnePasswordImportError,
}
impl OnePasswordEntry {
    fn read(
        self,
        archive: &mut OpenedArchive<'_>,
    ) -> Result<zeroize::Zeroizing<String>, OnePasswordImportError> {
        let Self {
            name,
            max_bytes,
            too_large,
        } = self;
        let file = archive.by_name(name).map_err(|error| match error {
            result::ZipError::FileNotFound => OnePasswordImportError::MissingEntry(name),
            other => OnePasswordImportError::archive(other),
        })?;
        if file.size() > max_bytes {
            return Err(too_large);
        }
        let mut text = zeroize::Zeroizing::new(String::new());
        file.take(max_bytes + 1)
            .read_to_string(&mut text)
            .map_err(OnePasswordImportError::archive)?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > max_bytes {
            return Err(too_large);
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::OnePasswordArchiveFixture;
    use super::{MAX_EXPORT_DATA_BYTES, OnePasswordArchive, OnePasswordImportError};

    #[test]
    fn invalid_data_is_reported_after_valid_attributes() -> anyhow::Result<()> {
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: "invalid data",
        }
        .build()?;
        let checked = OnePasswordArchive::try_from(bytes.as_slice())?.check()?;
        assert!(matches!(
            checked.plan(),
            Err(OnePasswordImportError::InvalidData)
        ));
        Ok(())
    }

    #[test]
    fn empty_accounts_produce_no_items() -> anyhow::Result<()> {
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: r#"{"accounts":[]}"#,
        }
        .build()?;
        assert!(
            OnePasswordArchive::try_from(bytes.as_slice())?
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
        match OnePasswordArchive::try_from(bytes.as_slice())?.check() {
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
            OnePasswordArchive::try_from(bytes.as_slice())?.check(),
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
        let checked = OnePasswordArchive::try_from(bytes.as_slice())?.check()?;
        assert!(matches!(
            checked.plan(),
            Err(OnePasswordImportError::ExportDataTooLarge)
        ));
        Ok(())
    }
}
