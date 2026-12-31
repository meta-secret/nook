//! Explicit import boundary for the flat v3.6.0 projection. This cache never
//! supplies events, and ordinary projection readers still require tagged V2.

use super::{
    AuthYamlRecord, MembersYamlRecord, ProjectionRecord, StoredVaultYamlV2,
    StoredVaultYamlVersions, VaultArchitecture, VaultFormatError, VaultFormatResult, VaultName,
    VaultStoreIdentity,
};
use crate::vault_wire::StoredVaultYaml;
use crate::{
    DeviceMode, RecordTypeDeclarationV1, ReplicationType, SecretId, SentinelConfiguration, StoreId,
    StoredRecordPayload, VaultFormatDocument, VaultType,
};
use nook_app_common::ObjectVersion;
use serde::Deserialize;
use serde_yaml::Value;

/// Only converted projections require replacement during staging.
pub enum ProjectionMigration {
    Current,
    Converted(StoredVaultYaml),
}

// Frozen import layout. The old writer always emitted secrets and the schema,
// but omitted a zero counter, unnamed label, empty metadata sections, and the
// entire architecture when it was standard/simple/personal with no Sentinel.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatProjection {
    schema_version: ObjectVersion,
    #[serde(default)]
    vault_version: u64,
    store_id: StoreId,
    #[serde(default)]
    name: VaultName,
    #[serde(default)]
    architecture: FlatArchitecture,
    secrets: Vec<FlatRecord>,
    #[serde(default)]
    auth: Vec<AuthYamlRecord>,
    #[serde(default)]
    joins: Vec<FlatRecord>,
    #[serde(default)]
    members: Vec<MembersYamlRecord>,
    #[serde(default)]
    sentinel_shares: Vec<FlatRecord>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatArchitecture {
    device_mode: DeviceMode,
    vault_type: VaultType,
    // Personal was omitted even when the other modes were written.
    #[serde(default)]
    replication_type: ReplicationType,
    sentinel: SentinelConfiguration,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatRecord {
    id: SecretId,
    #[serde(default, rename = "type")]
    declaration: RecordTypeDeclarationV1,
    data: StoredRecordPayload,
}

impl From<FlatRecord> for ProjectionRecord {
    fn from(row: FlatRecord) -> Self {
        Self {
            key: row.id,
            secret_type: row.declaration.into(),
            value: row.data,
        }
    }
}

impl FlatProjection {
    // The current metadata structs accept unknown fields on ordinary reads.
    // A rewrite would drop them, so require the exact historical row fields.
    fn admits_fields(root: &serde_yaml::Mapping) -> bool {
        StoredVaultYamlVersions::named_fields(root)
            && [("auth", 3), ("members", 2)]
                .into_iter()
                .all(|(section, count)| match root.get(section) {
                    None => true,
                    Some(Value::Sequence(rows)) => rows
                        .iter()
                        .all(|row| matches!(row, Value::Mapping(fields) if fields.len() == count)),
                    Some(_) => false,
                })
    }

    fn convert(self, expected: &StoreId) -> VaultFormatResult<StoredVaultYaml> {
        if self.schema_version != ObjectVersion::new(1) {
            return Err(VaultFormatError::YamlMissingSections);
        }
        if &self.store_id != expected {
            return Err(crate::ValidationError::StoreIdInvalid.into());
        }
        let architecture = VaultArchitecture {
            device_mode: self.architecture.device_mode,
            vault_type: self.architecture.vault_type,
            replication_type: self.architecture.replication_type,
            sentinel: self.architecture.sentinel,
        };
        let converted = StoredVaultYamlVersions::V2(StoredVaultYamlV2 {
            vault_version: self.vault_version,
            store_id: VaultStoreIdentity::Assigned(self.store_id.to_string()).into(),
            name: self.name.into(),
            architecture: architecture.into(),
            secrets: self
                .secrets
                .into_iter()
                .map(ProjectionRecord::from)
                .collect(),
            auth: self.auth,
            joins: self.joins.into_iter().map(ProjectionRecord::from).collect(),
            members: self.members,
            sentinel_shares: self
                .sentinel_shares
                .into_iter()
                .map(ProjectionRecord::from)
                .collect(),
        });
        let text = serde_yaml::to_string(&converted).map_err(VaultFormatError::YamlSerialize)?;
        VaultFormatDocument::from(text.as_str()).validate_for_storage()?;
        Ok(StoredVaultYaml::from(text))
    }
}

impl VaultFormatDocument<'_> {
    /// Select by the explicit root discriminator before invoking either codec.
    /// Preserve current bytes and require the physical row's exact store ID.
    pub fn migrate_v1(&self, expected: &StoreId) -> VaultFormatResult<ProjectionMigration> {
        let Value::Mapping(root) =
            serde_yaml::from_str(self.stored).map_err(VaultFormatError::YamlParseVersion)?
        else {
            return Err(VaultFormatError::YamlMissingSections);
        };
        match (root.get("schema_version"), root.get("version")) {
            (Some(Value::Number(_)), None) if FlatProjection::admits_fields(&root) => {
                let source: FlatProjection = serde_yaml::from_str(self.stored)
                    .map_err(VaultFormatError::YamlParseVersion)?;
                source.convert(expected).map(ProjectionMigration::Converted)
            }
            (None, Some(Value::String(_))) => {
                if self.store_id()? != VaultStoreIdentity::Assigned(expected.to_string()) {
                    return Err(crate::ValidationError::StoreIdInvalid.into());
                }
                self.validate_for_storage()?;
                Ok(ProjectionMigration::Current)
            }
            _ => Err(VaultFormatError::YamlMissingSections),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // v3.6.0 example ciphertext, using generated-format IDs as written by
    // the application instead of the example's human-readable labels.
    const FLAT: &str = include_str!("../../../../fixtures/generation/v3.6.0-projection.yaml");

    #[test]
    fn migration_preserves_encrypted_rows_and_does_not_rewrite_the_result() -> anyhow::Result<()> {
        let store = StoreId::parse("store_SMypl8K0w9Y")?;
        let original: FlatProjection = serde_yaml::from_str(FLAT)?;
        let source = VaultFormatDocument::from(FLAT);
        assert!(source.deserialize_yaml().is_err());
        let ProjectionMigration::Converted(converted) = source.migrate_v1(&store)? else {
            anyhow::bail!("flat projection must be converted");
        };
        let target = VaultFormatDocument::from(&converted);
        assert_eq!(target.architecture()?, VaultArchitecture::default());
        assert_eq!(target.name()?, VaultName::Unnamed);
        assert_eq!(u64::from(target.version()?), 0);
        let records = target.deserialize_yaml()?;
        assert_eq!(records.len(), 3);
        for (record, previous) in records.iter().zip(original.secrets) {
            assert_eq!(record.key, previous.id);
            assert_eq!(record.secret_type, previous.declaration);
            assert_eq!(record.value, previous.data);
        }
        assert!(matches!(
            target.migrate_v1(&store)?,
            ProjectionMigration::Current
        ));
        assert!(
            target
                .migrate_v1(&StoreId::parse("store_abcdefghijk")?)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn migration_retains_passkey_mode_label_and_save_counter() -> anyhow::Result<()> {
        let store = StoreId::parse("store_SMypl8K0w9Y")?;
        let text = format!(
            "{FLAT}vault_version: 42\nname: Personal\narchitecture:\n  device_mode: anti-hacker\n  vault_type: simple\n  sentinel: {{state: disabled}}\n"
        );
        let ProjectionMigration::Converted(converted) =
            VaultFormatDocument::from(text.as_str()).migrate_v1(&store)?
        else {
            anyhow::bail!("expected a migrated projection");
        };
        let target = VaultFormatDocument::from(&converted);
        assert_eq!(
            target.architecture()?,
            VaultArchitecture {
                device_mode: DeviceMode::AntiHacker,
                ..VaultArchitecture::default()
            }
        );
        assert_eq!(target.name()?, VaultName::Named("Personal".to_owned()));
        assert_eq!(u64::from(target.version()?), 42);
        Ok(())
    }

    #[test]
    fn migration_preserves_recipient_envelopes() -> anyhow::Result<()> {
        let store = StoreId::parse("store_SMypl8K0w9Y")?;
        let device = crate::AppKey::generate()?;
        let keys = crate::VaultKeys::generate()?;
        let auth = device.auth_record(&keys.secrets_key, &keys.members_key)?;
        let rows = serde_yaml::to_string(&[AuthYamlRecord::try_from(&auth)?])?;
        let source = format!("{FLAT}auth:\n{rows}");
        let ProjectionMigration::Converted(converted) =
            VaultFormatDocument::from(source.as_str()).migrate_v1(&store)?
        else {
            anyhow::bail!("expected a migrated projection");
        };
        let target = VaultFormatDocument::from(&converted);
        assert!(target.deserialize_yaml()?.contains(&auth));
        Ok(())
    }

    #[test]
    fn migration_rejects_ambiguous_damaged_and_unprotected_input() -> anyhow::Result<()> {
        let store = StoreId::parse("store_SMypl8K0w9Y")?;
        for invalid in [
            FLAT.replace("schema_version: 1", "schema_version: 2"),
            FLAT.replace("schema_version: 1", "schema_version: '1'"),
            FLAT.replace("store_SMypl8K0w9Y", "store_abcdefghijk"),
            FLAT.replace("secrets:", "joins:"),
            FLAT.replace("api-key", "unknown"),
            FLAT.replace("secret_aaaaaaaaaaa", "label"),
            FLAT.replace("BEGIN AGE", "DAMAGED"),
            format!("{FLAT}version: V2\n"),
            format!("{FLAT}schema_version: 1\n"),
            format!("{FLAT}architecture: {{vault_type: simple}}\n"),
            "schema_version: 1\nstore_id: store_SMypl8K0w9Y\nsecrets:\n- {id: secret_aaaaaaaaaaa, type: api-key, data: cleartext}".to_owned(),
        ] {
            assert!(VaultFormatDocument::from(invalid.as_str()).migrate_v1(&store).is_err());
        }
        Ok(())
    }
}
