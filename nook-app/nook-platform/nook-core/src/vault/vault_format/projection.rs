//! Structural admission at the YAML boundary. Serde dispatches the family variants.

use super::VaultFormatDocument;
use super::{StoredVaultYamlVersions, VaultFormatError, VaultFormatResult};
use crate::vault_sync::VaultRevision;
use crate::{
    StoreId, StoredSecretRecord, VaultRecordFailure, VaultStoreIdentity, VaultSyncError,
    VaultYamlError,
};
use serde_yaml::{Mapping, Value};

impl VaultFormatDocument<'_> {
    /// Check the storage envelope even when this device cannot decrypt it.
    pub fn validate_for_storage(&self) -> VaultFormatResult<()> {
        Self::validate_envelopes(&self.deserialize_yaml()?)
    }

    /// Bind the physical row to the same admitted projection whose envelopes
    /// are inspected. A valid projection from another vault cannot migrate.
    pub(in crate::vault) fn validate_for_store(
        &self,
        expected: &crate::StoreId,
    ) -> VaultFormatResult<()> {
        let super::Projection::Stored(vault) = self.inspect(super::ProjectionRead::StoreId)? else {
            return Err(crate::ValidationError::StoreIdInvalid.into());
        };
        match &vault.store_id {
            super::VaultStoreIdentity::Assigned(id) if crate::StoreId::parse(id)? == *expected => {
                Self::validate_envelopes(&vault.records)
            }
            super::VaultStoreIdentity::Unassigned | super::VaultStoreIdentity::Assigned(_) => {
                Err(crate::ValidationError::StoreIdInvalid.into())
            }
        }
    }

    fn validate_envelopes(records: &[StoredSecretRecord]) -> VaultFormatResult<()> {
        match records
            .iter()
            .find(|record| !record.is_protected_for_storage())
        {
            Some(_) => Err(VaultFormatError::InvalidAuthRecord(
                VaultRecordFailure::MissingEnvelope.into(),
            )),
            None => Ok(()),
        }
    }
}

impl TryFrom<VaultFormatDocument<'_>> for VaultRevision {
    type Error = VaultSyncError;

    fn try_from(document: VaultFormatDocument<'_>) -> Result<Self, Self::Error> {
        // Neither parser diagnostics nor record classification details (which
        // can include a record key) may cross the sync boundary.
        let projection = document
            .decode_yaml_projection()
            .map_err(|error| match error {
                VaultFormatError::InvalidAuthRecord(reason) => {
                    VaultFormatError::InvalidAuthRecord(reason.for_sync())
                }
                other => other,
            })?;
        let VaultStoreIdentity::Assigned(store_id) = projection.store_id else {
            return Err(VaultSyncError::MissingStoreId);
        };
        VaultFormatDocument::validate_envelopes(&projection.records)?;
        Ok(Self {
            store_id: StoreId::try_from(store_id).map_err(VaultFormatError::from)?,
            version: projection.vault_version,
        })
    }
}

impl StoredVaultYamlVersions {
    pub(super) fn decode(
        stored: &str,
        parse_error: fn(VaultYamlError) -> VaultFormatError,
    ) -> VaultFormatResult<Self> {
        // Mapping admission rejects duplicate keys in either order. Decode the
        // original bytes below so scalar spelling stays with the owning codec.
        let Value::Mapping(root) = serde_yaml::from_str(stored)
            .map_err(VaultYamlError::from)
            .map_err(parse_error)?
        else {
            return Err(VaultFormatError::YamlMissingSections);
        };
        if !matches!(root.get("data"), Some(Value::Mapping(_))) || !Self::named_fields(&root) {
            return Err(VaultFormatError::YamlMissingSections);
        }
        serde_yaml::from_str(stored)
            .map_err(VaultYamlError::from)
            .map_err(parse_error)
    }

    // Serde also accepts structs as sequences and enum tags as ordinals.
    // A projection has named fields throughout. Only row sections are lists.
    pub(super) fn named_fields(fields: &Mapping) -> bool {
        fields
            .iter()
            .all(|(key, value)| match (key.as_str(), value) {
                (Some("version"), Value::String(_)) => fields.contains_key("data"),
                (Some("kind" | "state"), Value::String(_)) => true,
                (Some("data"), Value::Number(_)) if fields.contains_key("version") => false,
                (
                    Some("secrets" | "auth" | "joins" | "members" | "sentinel_shares"),
                    Value::Sequence(rows),
                ) => rows
                    .iter()
                    .all(|row| matches!(row, Value::Mapping(fields) if Self::named_fields(fields))),
                (None | Some("version" | "kind" | "state"), _)
                | (_, Value::Tagged(_) | Value::Sequence(_)) => false,
                (_, Value::Mapping(nested)) => Self::named_fields(nested),
                _ => true,
            })
    }
}
