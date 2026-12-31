//! Recognition, supported schema decoding and semantic admission are separate.
//! A schema query cannot grant record access.
use super::{
    StoredVaultYamlVersions, ValidatedProjection, VaultFormat, VaultFormatDocument,
    VaultFormatError, VaultFormatResult, VaultSchemaVersion,
};
use nook_app_common::VersionFamily;
use serde_yaml::Mapping;

pub(super) enum Inspection<'a> {
    Empty,
    Yaml(RecognizedYaml<'a>),
}

pub(super) struct RecognizedYaml<'a> {
    stored: &'a str,
}

impl<'a> TryFrom<&VaultFormatDocument<'a>> for Inspection<'a> {
    type Error = VaultFormatError;

    fn try_from(document: &VaultFormatDocument<'a>) -> VaultFormatResult<Self> {
        let stored = document.stored;
        let trimmed = stored.trim();
        let Some(line) = trimmed.lines().next() else {
            return Ok(Self::Empty);
        };
        let first_line = line.trim();
        match first_line {
            line if line.starts_with("version:")
                || line.starts_with("data:")
                || line.starts_with("---")
                || line.starts_with("%YAML") =>
            {
                Ok(Self::Yaml(RecognizedYaml { stored }))
            }
            line if line.starts_with('{')
                && serde_yaml::from_str::<Mapping>(trimmed).is_ok_and(|root| {
                    root.contains_key("version") && root.contains_key("data")
                }) =>
            {
                Ok(Self::Yaml(RecognizedYaml { stored }))
            }
            _ => Err(VaultFormatError::UnrecognizedFormat {
                first_line: first_line.to_owned(),
            }),
        }
    }
}

impl From<Inspection<'_>> for VaultFormat {
    fn from(inspection: Inspection<'_>) -> Self {
        match inspection {
            Inspection::Empty | Inspection::Yaml(_) => Self::Yaml,
        }
    }
}

impl TryFrom<Inspection<'_>> for VaultSchemaVersion {
    type Error = VaultFormatError;

    fn try_from(inspection: Inspection<'_>) -> VaultFormatResult<Self> {
        match inspection {
            Inspection::Empty => Ok(Self::CURRENT),
            Inspection::Yaml(document) => {
                Ok(document.decode(ProjectionRead::Version)?.version().into())
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::vault) enum ProjectionRead {
    StoreId,
    Version,
    Name,
    Architecture,
    Records,
}

impl RecognizedYaml<'_> {
    fn decode(self, purpose: ProjectionRead) -> VaultFormatResult<StoredVaultYamlVersions> {
        let error: fn(serde_yaml::Error) -> VaultFormatError = match purpose {
            ProjectionRead::StoreId => VaultFormatError::YamlParseStoreId,
            ProjectionRead::Version => VaultFormatError::YamlParseVersion,
            ProjectionRead::Name => VaultFormatError::YamlParseName,
            ProjectionRead::Architecture => VaultFormatError::YamlParseArchitecture,
            ProjectionRead::Records => |_| VaultFormatError::YamlMissingSections,
        };
        // A final YAML block scalar can own the trailing newline.
        StoredVaultYamlVersions::decode(self.stored, error)
    }
}

pub(in crate::vault) enum Projection {
    Empty,
    Stored(ValidatedProjection),
}

impl VaultFormatDocument<'_> {
    pub(in crate::vault) fn inspect(
        &self,
        purpose: ProjectionRead,
    ) -> VaultFormatResult<Projection> {
        match Inspection::try_from(self)? {
            Inspection::Empty => Ok(Projection::Empty),
            Inspection::Yaml(document) => Ok(Projection::Stored(ValidatedProjection::try_from(
                document.decode(purpose)?.curr(),
            )?)),
        }
    }
}
