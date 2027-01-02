#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Bounded archive reads and format admission bound to the original ZIP.
use super::items::ExportData;
use super::{
    OnePasswordArchiveError, OnePasswordEntry, OnePasswordImportError, OnePasswordImportPlan,
};
use crate::secrets::import_support::archive::{
    ArchiveEntry, ArchiveError, BoundedExport, EntryError, OpenedArchive,
};
use serde::Deserialize;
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
        let archive = BoundedExport::try_from(bytes)
            .and_then(BoundedExport::open)
            .map_err(|error| match error {
                ArchiveError::TooLarge => OnePasswordImportError::ArchiveTooLarge(error),
                ArchiveError::Invalid(_) => OnePasswordArchiveError::InvalidContents(error).into(),
            })?;
        Ok(Self { archive })
    }
}
impl<'a> OnePasswordArchive<'a> {
    pub(super) fn check(mut self) -> Result<CheckedOnePasswordArchive<'a>, OnePasswordImportError> {
        let attributes_json = OnePasswordEntry::Attributes.read(&mut self.archive)?;
        let attributes: ExportAttributes = serde_json::from_str(&attributes_json)
            .map_err(|error| OnePasswordImportError::InvalidAttributes(error.into()))?;
        if let ExportDescription::Unsupported = attributes.description {
            return Err(OnePasswordArchiveError::UnexpectedDescription.into());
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
        let data = OnePasswordEntry::Data.read(&mut self.archive)?;
        ExportData::try_from(data.as_str()).map(ExportData::plan)
    }
}
impl OnePasswordEntry {
    fn read(
        self,
        archive: &mut OpenedArchive<'_>,
    ) -> Result<zeroize::Zeroizing<String>, OnePasswordImportError> {
        archive
            .read(ArchiveEntry::OnePassword(self))
            .map_err(|error| match error {
                EntryError::Missing { entry, .. } => OnePasswordImportError::MissingEntry {
                    entry,
                    source: error,
                },
                EntryError::TooLarge | EntryError::Size(_) => match self {
                    Self::Attributes => OnePasswordImportError::AttributesTooLarge(error),
                    Self::Data => OnePasswordImportError::ExportDataTooLarge(error),
                },
                EntryError::Invalid(_) | EntryError::Read(_) => {
                    OnePasswordArchiveError::Entry(error).into()
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::OnePasswordArchiveFixture;
    use super::{OnePasswordArchive, OnePasswordArchiveError, OnePasswordImportError};
    use crate::secrets::import_support::archive::ArchiveEntry;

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
            Err(OnePasswordImportError::InvalidData(_))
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
        let Err(error) = OnePasswordArchive::try_from(bytes.as_slice())?.check() else {
            anyhow::bail!("description must reject first");
        };
        assert!(matches!(
            error,
            OnePasswordImportError::InvalidArchive(OnePasswordArchiveError::UnexpectedDescription)
        ));
        assert_eq!(
            error.to_string(),
            "This is not a valid 1Password 1PUX archive: export.attributes has an unexpected description"
        );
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
            Err(OnePasswordImportError::AttributesTooLarge(_))
        ));
        Ok(())
    }

    #[test]
    fn oversized_data_is_rejected_only_after_attribute_admission() -> anyhow::Result<()> {
        let data = "x".repeat(usize::try_from(ArchiveEntry::MAX_EXPORT_DATA_BYTES)? + 1);
        let bytes = OnePasswordArchiveFixture {
            attributes: OnePasswordArchiveFixture::current_attributes(),
            data: &data,
        }
        .build()?;
        let checked = OnePasswordArchive::try_from(bytes.as_slice())?.check()?;
        assert!(matches!(
            checked.plan(),
            Err(OnePasswordImportError::ExportDataTooLarge(_))
        ));
        Ok(())
    }
}
