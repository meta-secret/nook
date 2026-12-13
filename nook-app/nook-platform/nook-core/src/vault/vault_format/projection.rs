//! Structural admission at the YAML boundary. Serde dispatches the family variants.

use super::VaultFormatDocument;
use super::{StoredVaultYamlV1, StoredVaultYamlVersions, VaultFormatError, VaultFormatResult};
use crate::VaultSchemaVersion;
use nook_app_common::{VersionFamily, Versioned};
use serde_yaml::{Mapping, Value};

impl VaultFormatDocument<'_> {
    /// Check the storage envelope of every protected field, even when this
    /// device has no key with which to decrypt the projection.
    pub fn validate_for_storage(&self) -> VaultFormatResult<()> {
        if self
            .deserialize_yaml()?
            .iter()
            .any(|record| !record.is_protected_for_storage())
        {
            return Err(VaultFormatError::InvalidAuthRecord(
                "missing encrypted storage envelope".to_owned(),
            ));
        }
        Ok(())
    }
}

impl StoredVaultYamlVersions {
    pub(super) fn decode(
        stored: &str,
        parse_error: fn(serde_yaml::Error) -> VaultFormatError,
    ) -> VaultFormatResult<Self> {
        // Mapping admission rejects duplicate keys in either order. Decode the
        // original bytes below so scalar spelling stays with the owning codec.
        let Value::Mapping(root) = serde_yaml::from_str(stored).map_err(parse_error)? else {
            return Err(VaultFormatError::YamlMissingSections);
        };
        if root.contains_key("schema_version") {
            if root.contains_key("version") || root.contains_key("data") {
                return Err(VaultFormatError::YamlMissingSections);
            }
            let legacy: StoredVaultYamlV1 = serde_yaml::from_str(stored).map_err(parse_error)?;
            return match legacy.schema_version {
                StoredVaultYamlV1::VERSION => Ok(Self::V1(legacy)),
                found if found > Self::CURRENT => Err(VaultFormatError::UnsupportedSchemaVersion {
                    found: found.into(),
                    max_supported: VaultSchemaVersion::CURRENT,
                }),
                _ => Err(VaultFormatError::YamlMissingSections),
            };
        }
        if !matches!(root.get("data"), Some(Value::Mapping(_))) || !Self::named_fields(&root) {
            return Err(VaultFormatError::YamlMissingSections);
        }
        match serde_yaml::from_str(stored).map_err(parse_error)? {
            Self::V1(_) => Err(VaultFormatError::YamlMissingSections),
            current => Ok(current),
        }
    }

    // Serde also accepts structs as sequences and enum tags as ordinals.
    // A projection has named fields throughout. Only row sections are lists.
    fn named_fields(fields: &Mapping) -> bool {
        fields
            .iter()
            .all(|(key, value)| match (key.as_str(), value) {
                (Some("version"), Value::String(_)) => fields.contains_key("data"),
                (Some("kind" | "state"), Value::String(_)) => true,
                (Some("data"), Value::Number(_)) if fields.contains_key("version") => false,
                (None | Some("version" | "kind" | "state"), _) | (_, Value::Tagged(_)) => false,
                (
                    Some("secrets" | "auth" | "joins" | "members" | "sentinel_shares"),
                    Value::Sequence(rows),
                ) => rows
                    .iter()
                    .all(|row| matches!(row, Value::Mapping(fields) if Self::named_fields(fields))),
                (_, Value::Sequence(_)) => false,
                (_, Value::Mapping(nested)) => Self::named_fields(nested),
                _ => true,
            })
    }
}
