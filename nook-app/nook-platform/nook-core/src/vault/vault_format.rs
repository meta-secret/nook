//! Owned parsing and serialization actions for the persisted vault format.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{VaultFormatError, VaultFormatResult};
use crate::vault_wire::{StoredVaultBlob, StoredVaultYaml as VaultYamlBlob};
use crate::{StoredSecretRecord, VaultArchitecture, VaultSchemaVersion};

mod model;
mod projection;
mod vault_yaml;

pub use model::*;
use nook_app_common::{Current, VersionFamily};
pub use vault_yaml::ProjectionMigration;
use vault_yaml::{StoredVaultYamlVersions, ValidatedProjection};

pub(crate) type StoredVaultYaml = Current<StoredVaultYamlVersions>;

enum ProjectionWriter {
    Current,
    CurrentForStore(VaultStoreIdentity),
}

/// An in-place label change is bound to the destination's identity and layout.
pub struct VaultLabelUpdate<'a> {
    pub store_id: &'a str,
    pub name: &'a str,
}

/// Borrowed persisted vault content with owned format transitions.
#[derive(derive_more::From)]
pub struct VaultFormatDocument<'a> {
    stored: &'a str,
}

impl VaultFormatDocument<'_> {
    /// Detect the persisted representation without accepting arbitrary JSON.
    pub fn detect(&self) -> VaultFormatResult<VaultFormat> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(VaultFormat::Yaml);
        }

        let first_line = trimmed
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");

        if first_line.starts_with("version:")
            || first_line.starts_with("data:")
            || first_line.starts_with("---")
            || first_line.starts_with("%YAML")
            || (first_line.starts_with('{')
                && serde_yaml::from_str::<serde_yaml::Mapping>(trimmed)
                    .is_ok_and(|root| root.contains_key("version") && root.contains_key("data")))
        {
            return Ok(VaultFormat::Yaml);
        }

        Err(VaultFormatError::UnrecognizedFormat {
            first_line: first_line.to_owned(),
        })
    }

    /// Maximum projection YAML schema this build reads and writes.
    #[must_use]
    pub const fn current_schema_version() -> VaultSchemaVersion {
        VaultSchemaVersion::CURRENT
    }

    /// Validate the root and its typed children before use.
    fn read_projection(
        &self,
        parse_error: fn(serde_yaml::Error) -> VaultFormatError,
    ) -> VaultFormatResult<ValidatedProjection> {
        // A final YAML block scalar can own the document’s trailing newline.
        StoredVaultYamlVersions::decode(self.stored, parse_error)?
            .curr()
            .try_into()
    }

    /// Return the revision of a recognized projection.
    pub fn schema_version(&self) -> VaultFormatResult<VaultSchemaVersion> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            // With no stored discriminator, report the schema of the first write.
            return Ok(Self::current_schema_version());
        }
        self.detect()?;
        Ok(
            StoredVaultYamlVersions::decode(self.stored, VaultFormatError::YamlParseVersion)?
                .version()
                .into(),
        )
    }

    /// Read the human-readable vault label from on-disk YAML.
    pub fn name(&self) -> VaultFormatResult<VaultName> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(VaultName::Unnamed);
        }
        self.detect()?;
        let vault = self.read_projection(VaultFormatError::YamlParseName)?;
        Ok(match vault.name {
            VaultName::Named(name) => VaultName::from(name.as_str()),
            VaultName::Unnamed => VaultName::Unnamed,
        })
    }

    /// Replace the human-readable vault label without decrypting records.
    pub fn rename(self, name: &str) -> VaultFormatResult<VaultYamlBlob> {
        self.rename_with_writer(name, ProjectionWriter::Current)
    }

    /// Rename an existing projection only at the assigned destination.
    pub fn rename_in_place(
        self,
        update: &VaultLabelUpdate<'_>,
    ) -> VaultFormatResult<VaultYamlBlob> {
        let expected =
            VaultStoreIdentity::Assigned(crate::StoreId::parse(update.store_id)?.to_string());
        self.rename_with_writer(update.name, ProjectionWriter::CurrentForStore(expected))
    }

    fn rename_with_writer(
        self,
        name: &str,
        writer: ProjectionWriter,
    ) -> VaultFormatResult<VaultYamlBlob> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Err(VaultFormatError::YamlMissingSections);
        }
        self.detect()?;
        let vault = self.read_projection(VaultFormatError::YamlParseName)?;
        let store_id = match &vault.store_id {
            VaultStoreIdentity::Assigned(id) => VaultStoreIdentityRef::Assigned(id),
            VaultStoreIdentity::Unassigned => VaultStoreIdentityRef::Unassigned,
        };
        VaultRecordSet {
            records: &vault.records,
            writer,
        }
        .write_yaml_with_name_architecture(
            store_id,
            VaultNameRef::Named(name),
            VaultVersionWrite::Version(vault.vault_version.into()),
            &vault.architecture,
        )
    }

    /// Read the monotonic revision counter from on-disk YAML.
    pub fn version(&self) -> VaultFormatResult<crate::VaultVersion> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(0.into());
        }
        self.detect()?;
        let vault = self.read_projection(VaultFormatError::YamlParseVersion)?;
        Ok(vault.vault_version.into())
    }

    /// Read the logical secret-store id from on-disk YAML.
    pub fn store_id(&self) -> VaultFormatResult<VaultStoreIdentity> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(VaultStoreIdentity::Unassigned);
        }
        self.detect()?;
        let vault = self.read_projection(VaultFormatError::YamlParseStoreId)?;
        Ok(vault.store_id)
    }

    /// Read grouped architecture metadata from on-disk YAML.
    pub fn architecture(&self) -> VaultFormatResult<VaultArchitecture> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(VaultArchitecture::default());
        }
        self.detect()?;
        let vault = self.read_projection(VaultFormatError::YamlParseArchitecture)?;
        Ok(vault.architecture)
    }

    /// Deserialize records using the selected persisted format.
    pub fn deserialize(&self, format: VaultFormat) -> VaultFormatResult<Vec<StoredSecretRecord>> {
        match format {
            VaultFormat::Yaml => self.deserialize_yaml(),
        }
    }

    /// Deserialize records from YAML.
    pub fn deserialize_yaml(&self) -> VaultFormatResult<Vec<StoredSecretRecord>> {
        let trimmed = self.stored.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let vault = self.read_projection(|_| VaultFormatError::YamlMissingSections)?;
        Ok(vault.records)
    }
}

/// Record collection that owns serialization options at the format boundary.
pub struct VaultRecordSet<'a> {
    records: &'a [StoredSecretRecord],
    writer: ProjectionWriter,
}

impl<'a> From<&'a [StoredSecretRecord]> for VaultRecordSet<'a> {
    fn from(records: &'a [StoredSecretRecord]) -> Self {
        Self {
            records,
            writer: ProjectionWriter::Current,
        }
    }
}

impl VaultRecordSet<'_> {
    /// Bind the replacement to the verified destination, if present.
    pub fn replacing(mut self, prior: &VaultFormatDocument<'_>) -> VaultFormatResult<Self> {
        if !prior.stored.trim().is_empty() {
            self.writer = ProjectionWriter::CurrentForStore(prior.store_id()?);
        }
        Ok(self)
    }

    /// Serialize records using the selected persisted format.
    pub fn write(&self, format: VaultFormat) -> VaultFormatResult<StoredVaultBlob> {
        match format {
            VaultFormat::Yaml => self.write_yaml().map(StoredVaultBlob::Yaml),
        }
    }

    pub fn write_yaml(&self) -> VaultFormatResult<VaultYamlBlob> {
        self.write_yaml_with_store(
            VaultStoreIdentityRef::Unassigned,
            VaultVersionWrite::Initial,
        )
    }

    pub fn write_yaml_with_store(
        &self,
        store_id: VaultStoreIdentityRef<'_>,
        vault_version: VaultVersionWrite,
    ) -> VaultFormatResult<VaultYamlBlob> {
        self.write_yaml_with_name(store_id, VaultNameRef::Unnamed, vault_version)
    }

    pub fn write_yaml_with_name(
        &self,
        store_id: VaultStoreIdentityRef<'_>,
        vault_name: VaultNameRef<'_>,
        vault_version: VaultVersionWrite,
    ) -> VaultFormatResult<VaultYamlBlob> {
        self.write_yaml_with_name_architecture(
            store_id,
            vault_name,
            vault_version,
            &VaultArchitecture::default(),
        )
    }

    pub fn write_yaml_with_name_architecture(
        &self,
        store_id: VaultStoreIdentityRef<'_>,
        vault_name: VaultNameRef<'_>,
        vault_version: VaultVersionWrite,
        architecture: &VaultArchitecture,
    ) -> VaultFormatResult<VaultYamlBlob> {
        architecture.validate_records(self.records)?;
        let version = match vault_version {
            VaultVersionWrite::Initial => 0,
            VaultVersionWrite::Version(version) => version.into(),
        };
        let identity = VaultStoreIdentity::try_from(store_id)?;
        let name = VaultName::from(vault_name);
        if let ProjectionWriter::CurrentForStore(expected) = &self.writer
            && expected != &identity
        {
            return Err(crate::ValidationError::StoreIdInvalid.into());
        }
        let mut vault = StoredVaultYaml::try_from(self.records)?;
        vault.vault_version = version;
        vault.store_id = identity.into();
        vault.name = name.into();
        vault.architecture = architecture.clone().into();
        serde_yaml::to_string(&StoredVaultYamlVersions::V2(vault))
            .map(VaultYamlBlob::from)
            .map_err(VaultFormatError::YamlSerialize)
    }

    pub fn serialize(
        records: &[StoredSecretRecord],
        format: VaultFormat,
    ) -> VaultFormatResult<StoredVaultBlob> {
        VaultRecordSet::from(records).write(format)
    }

    pub fn serialize_yaml(records: &[StoredSecretRecord]) -> VaultFormatResult<VaultYamlBlob> {
        VaultRecordSet::from(records).write_yaml()
    }

    pub fn serialize_yaml_with_store(
        records: &[StoredSecretRecord],
        store_id: VaultStoreIdentityRef<'_>,
        vault_version: VaultVersionWrite,
    ) -> VaultFormatResult<VaultYamlBlob> {
        VaultRecordSet::from(records).write_yaml_with_store(store_id, vault_version)
    }

    pub fn serialize_yaml_with_name(
        records: &[StoredSecretRecord],
        store_id: VaultStoreIdentityRef<'_>,
        vault_name: VaultNameRef<'_>,
        vault_version: VaultVersionWrite,
    ) -> VaultFormatResult<VaultYamlBlob> {
        VaultRecordSet::from(records).write_yaml_with_name(store_id, vault_name, vault_version)
    }

    pub fn serialize_yaml_with_name_architecture(
        records: &[StoredSecretRecord],
        store_id: VaultStoreIdentityRef<'_>,
        vault_name: VaultNameRef<'_>,
        vault_version: VaultVersionWrite,
        architecture: &VaultArchitecture,
    ) -> VaultFormatResult<VaultYamlBlob> {
        VaultRecordSet::from(records).write_yaml_with_name_architecture(
            store_id,
            vault_name,
            vault_version,
            architecture,
        )
    }
}

impl VaultStoreIdentityV1 {
    #[must_use]
    pub fn default_name_for_store_id(store_id: &str) -> String {
        let suffix = store_id
            .rsplit('_')
            .next()
            .filter(|part| !part.is_empty())
            .unwrap_or(store_id);
        format!("Vault {suffix}")
    }
}

impl TryFrom<VaultStoreIdentityRef<'_>> for VaultStoreIdentityV1 {
    type Error = VaultFormatError;

    fn try_from(store_id: VaultStoreIdentityRef<'_>) -> Result<Self, Self::Error> {
        match store_id {
            VaultStoreIdentityRef::Assigned(id) => {
                Ok(Self::Assigned(crate::StoreId::parse(id)?.to_string()))
            }
            VaultStoreIdentityRef::Unassigned => Ok(Self::Unassigned),
        }
    }
}

impl From<&str> for VaultNameV1 {
    fn from(value: &str) -> Self {
        match value.trim() {
            value if !value.is_empty() => Self::Named(value.to_owned()),
            _ => Self::Unnamed,
        }
    }
}

impl From<VaultNameRef<'_>> for VaultNameV1 {
    fn from(value: VaultNameRef<'_>) -> Self {
        match value {
            VaultNameRef::Named(value) => Self::from(value),
            VaultNameRef::Unnamed => Self::Unnamed,
        }
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module, clippy::unnecessary_wraps)]
mod tests {
    use crate::RecordTypeDeclarationV1;
    use crate::{DeviceMode, ReplicationType, SecretType, SentinelConfiguration, VaultType};

    use std::{error, io};

    use super::*;
    use crate::{SecretId, StoredRecordPayload};

    type TestResult = Result<(), Box<dyn error::Error>>;

    struct VaultFormatTestData;

    impl VaultFormatTestData {
        fn sid(label: &str) -> SecretId {
            SecretId::from_vault_record(label)
        }

        fn sample_records() -> Vec<StoredSecretRecord> {
            vec![
                    StoredSecretRecord {
                        key: Self::sid("secret_aaaaaaaaaaa"),
                        secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
                        value: StoredRecordPayload::from_trusted(
                            "-----BEGIN AGE ENCRYPTED FILE-----\nline1\nline2\n-----END AGE ENCRYPTED FILE-----"
                                .to_owned(),
                        ),
                    },
                    StoredSecretRecord {
                        key: Self::sid("secret_ccccccccccc"),
                        secret_type: RecordTypeDeclarationV1::Secret(SecretType::ApiKey),
                        value: StoredRecordPayload::from_trusted(
                            "-----BEGIN AGE ENCRYPTED FILE-----\nsecret\n-----END AGE ENCRYPTED FILE-----"
                                .to_owned(),
                        ),
                    },
                ]
        }

        fn detect_stored_format(stored: &str) -> VaultFormatResult<VaultFormat> {
            VaultFormatDocument::from(stored).detect()
        }

        fn serialize_stored(
            records: &[StoredSecretRecord],
            format: VaultFormat,
        ) -> VaultFormatResult<StoredVaultBlob> {
            VaultRecordSet::serialize(records, format)
        }

        fn deserialize_stored(
            stored: &str,
            format: VaultFormat,
        ) -> VaultFormatResult<Vec<StoredSecretRecord>> {
            VaultFormatDocument::from(stored).deserialize(format)
        }

        fn serialize_stored_yaml(
            records: &[StoredSecretRecord],
        ) -> VaultFormatResult<VaultYamlBlob> {
            VaultRecordSet::serialize_yaml(records)
        }

        fn serialize_stored_yaml_with_store(
            records: &[StoredSecretRecord],
            store_id: VaultStoreIdentityRef<'_>,
            version: VaultVersionWrite,
        ) -> VaultFormatResult<VaultYamlBlob> {
            VaultRecordSet::serialize_yaml_with_store(records, store_id, version)
        }

        fn serialize_stored_yaml_with_name(
            records: &[StoredSecretRecord],
            store_id: VaultStoreIdentityRef<'_>,
            name: VaultNameRef<'_>,
            version: VaultVersionWrite,
        ) -> VaultFormatResult<VaultYamlBlob> {
            VaultRecordSet::serialize_yaml_with_name(records, store_id, name, version)
        }

        fn serialize_stored_yaml_with_name_architecture(
            records: &[StoredSecretRecord],
            store_id: VaultStoreIdentityRef<'_>,
            name: VaultNameRef<'_>,
            version: VaultVersionWrite,
            architecture: &VaultArchitecture,
        ) -> VaultFormatResult<VaultYamlBlob> {
            VaultRecordSet::serialize_yaml_with_name_architecture(
                records,
                store_id,
                name,
                version,
                architecture,
            )
        }

        fn deserialize_stored_yaml(stored: &str) -> VaultFormatResult<Vec<StoredSecretRecord>> {
            VaultFormatDocument::from(stored).deserialize_yaml()
        }

        fn read_vault_schema_version(stored: &str) -> VaultFormatResult<VaultSchemaVersion> {
            VaultFormatDocument::from(stored).schema_version()
        }

        fn read_vault_version(stored: &str) -> VaultFormatResult<crate::VaultVersion> {
            VaultFormatDocument::from(stored).version()
        }

        fn read_vault_store_id(stored: &str) -> VaultFormatResult<VaultStoreIdentity> {
            VaultFormatDocument::from(stored).store_id()
        }

        fn read_vault_architecture(stored: &str) -> VaultFormatResult<VaultArchitecture> {
            VaultFormatDocument::from(stored).architecture()
        }

        fn read_vault_name(stored: &str) -> VaultFormatResult<VaultName> {
            VaultFormatDocument::from(stored).name()
        }

        fn set_vault_name(stored: &str, name: &str) -> VaultFormatResult<VaultYamlBlob> {
            VaultFormatDocument::from(stored).rename(name)
        }
    }

    #[test]
    fn writer_rejects_other_stores_and_invalid_projection_sources() -> TestResult {
        let current = VaultRecordSet::from([].as_slice()).write_yaml_with_store(
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultVersionWrite::Initial,
        )?;
        let source = current.as_str();
        let writer =
            VaultRecordSet::from([].as_slice()).replacing(&VaultFormatDocument::from(source))?;
        assert!(
            writer
                .write_yaml_with_store(
                    VaultStoreIdentityRef::Assigned("store_abcdefghijk"),
                    VaultVersionWrite::Initial,
                )
                .is_err()
        );
        assert!(
            VaultFormatDocument::from(source)
                .rename_in_place(&VaultLabelUpdate {
                    store_id: "store_abcdefghijk",
                    name: "Renamed",
                })
                .is_err()
        );
        let future_child = current
            .as_str()
            .replace("store_id:\n    version: V1", "store_id:\n    version: V99");
        assert_ne!(future_child, current.as_str());
        for invalid in [
            "schema_version: 1\nsecrets: []\n",
            "schema_version: 99\nsecrets: []\n",
            "schema_version: 2\nsecrets: []\n",
            "version: V1\ndata: {schema_version: 1, secrets: []}\n",
            "[V1, {schema_version: 1, secrets: []}]",
            "[V2, {}]",
            "version: V2\ndata: []",
            "version: 2\ndata: {}",
            "version: V2\ndata: {}\ndata: {}",
            "schema_version: 1\nsecrets:\n- id: first\n  type: [1, login]\n  data: opaque\n",
            future_child.as_str(),
        ] {
            let doc = VaultFormatDocument::from(invalid);
            assert!(VaultRecordSet::from([].as_slice()).replacing(&doc).is_err());
            assert!(
                doc.rename_in_place(&VaultLabelUpdate {
                    store_id: "store_SMypl8K0w9Y",
                    name: "Renamed",
                })
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn yaml_roundtrip_stored_records() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let stored = VaultFormatTestData::serialize_stored_yaml(&records)?;
        assert!(stored.as_str().contains("secret_aaaaaaaaaaa"));
        assert!(stored.as_str().contains('|'));
        assert!(!stored.as_str().contains("\\n"));

        let parsed = VaultFormatTestData::deserialize_stored_yaml(stored.as_str())?;
        assert_eq!(parsed, records);
        Ok(())
    }

    #[test]
    fn final_block_scalar_preserves_the_payload_line_ending() -> TestResult {
        for payload in ["first\nlast", "first\nlast\n", "first\nlast\n\n"] {
            let records = [StoredSecretRecord {
                key: VaultFormatTestData::sid("secret_aaaaaaaaaaa"),
                secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
                value: StoredRecordPayload::from_trusted(payload.to_owned()),
            }];
            let stored = VaultRecordSet::serialize_yaml(&records)?;
            let projection = VaultFormatDocument::from(stored.as_str());
            assert_eq!(projection.deserialize_yaml()?, records);
        }
        Ok(())
    }

    #[test]
    fn detect_yaml_and_reject_json_objects() -> TestResult {
        assert!(VaultFormatTestData::detect_stored_format(r#"{"key":"a","value":"b"}"#).is_err());
        assert_eq!(
            VaultFormatTestData::detect_stored_format("{data: {}, version: V2}")?,
            VaultFormat::Yaml
        );
        assert!(VaultFormatTestData::detect_stored_format("secrets: []").is_err());
        Ok(())
    }

    #[test]
    fn detect_empty_defaults_to_yaml() -> TestResult {
        assert_eq!(
            VaultFormatDocument::from("  ").schema_version()?,
            VaultFormatDocument::current_schema_version()
        );
        assert_eq!(
            VaultFormatTestData::detect_stored_format("")?,
            VaultFormat::Yaml
        );
        assert_eq!(
            VaultFormatTestData::detect_stored_format("   \n  \n")?,
            VaultFormat::Yaml
        );
        Ok(())
    }

    #[test]
    fn detect_yaml_document_header() -> TestResult {
        assert_eq!(
            VaultFormatTestData::detect_stored_format("%YAML 1.2\n---\nversion: V2\ndata: {}\n")?,
            VaultFormat::Yaml
        );
        Ok(())
    }

    #[test]
    fn detect_unrecognized_format_fails() -> TestResult {
        assert!(VaultFormatTestData::detect_stored_format("not a vault file").is_err());
        assert!(VaultFormatTestData::detect_stored_format("key: value").is_err());
        Ok(())
    }

    #[test]
    fn empty_stored_records_roundtrip_yaml() -> TestResult {
        let stored = VaultFormatTestData::serialize_stored(&[], VaultFormat::Yaml)?;
        let parsed = VaultFormatTestData::deserialize_stored(stored.as_str(), VaultFormat::Yaml)?;
        assert!(parsed.is_empty());
        assert!(VaultFormatTestData::deserialize_stored_yaml("")?.is_empty());
        assert!(VaultFormatTestData::deserialize_stored_yaml("  \n")?.is_empty());
        Ok(())
    }

    #[test]
    fn yaml_requires_secrets_auth_joins_sections() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let wrapped = VaultFormatTestData::serialize_stored_yaml(&records)?;
        assert_eq!(
            VaultFormatTestData::deserialize_stored_yaml(wrapped.as_str())?,
            records
        );

        let root = serde_yaml::to_string(&records)?;
        assert!(VaultFormatTestData::deserialize_stored_yaml(&root).is_err());
        Ok(())
    }

    #[test]
    fn serialize_stored_matches_format_specific_helpers() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        assert_eq!(
            VaultFormatTestData::serialize_stored(&records, VaultFormat::Yaml)?.as_str(),
            VaultFormatTestData::serialize_stored_yaml(&records)?.as_str()
        );
        Ok(())
    }

    #[test]
    fn yaml_preserves_multiline_armored_value_exactly() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let stored = VaultFormatTestData::serialize_stored_yaml(&records)?;
        let parsed = VaultFormatTestData::deserialize_stored_yaml(stored.as_str())?;

        let parsed_record = parsed
            .first()
            .unwrap_or_else(|| panic!("parsed fixture must contain one record"));
        let source_record = records
            .first()
            .unwrap_or_else(|| panic!("source fixture must contain one record"));
        assert_eq!(parsed_record.value, source_record.value);
        assert!(parsed_record.value.as_str().contains('\n'));
        Ok(())
    }

    #[test]
    fn yaml_rejects_root_sequences() -> TestResult {
        assert!(VaultFormatTestData::detect_stored_format("- key: a\n  value: b\n").is_err());
        assert!(VaultFormatTestData::deserialize_stored_yaml("- key: a\n  value: b\n").is_err());
        Ok(())
    }

    #[test]
    fn serialize_empty_yaml_has_secrets_key() -> TestResult {
        let stored = VaultFormatTestData::serialize_stored_yaml(&[])?;
        assert!(stored.as_str().contains("secrets:"));
        assert!(!stored.as_str().contains("auth:"));
        assert!(VaultFormatTestData::deserialize_stored_yaml(stored.as_str())?.is_empty());
        Ok(())
    }

    #[test]
    fn yaml_carries_only_device_key_access() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let yaml = VaultFormatTestData::serialize_stored_yaml(&records)?;
        assert!(!yaml.as_str().contains("unlock:"));
        assert!(!yaml.as_str().contains("envelope:"));

        assert_eq!(
            VaultFormatTestData::deserialize_stored_yaml(yaml.as_str())?,
            records
        );
        Ok(())
    }

    #[test]
    fn store_id_roundtrip() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let yaml = VaultFormatTestData::serialize_stored_yaml_with_store(
            &records,
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultVersionWrite::Version(1.into()),
        )?;
        assert!(yaml.as_str().contains("store_id:"));
        assert!(yaml.as_str().starts_with("version: V2\ndata:\n"));
        assert!(!yaml.as_str().contains("schema_version:"));
        assert!(yaml.as_str().contains("vault_version: 1"));
        assert_eq!(
            VaultFormatTestData::read_vault_schema_version(yaml.as_str())?,
            VaultSchemaVersion::CURRENT
        );
        assert_eq!(
            u64::from(VaultFormatTestData::read_vault_version(yaml.as_str())?),
            1
        );
        assert_eq!(
            VaultFormatTestData::read_vault_store_id(yaml.as_str())?,
            VaultStoreIdentity::Assigned("store_SMypl8K0w9Y".to_owned())
        );
        Ok(())
    }

    #[test]
    fn architecture_roundtrips_when_explicit() -> TestResult {
        let architecture = VaultArchitecture {
            device_mode: DeviceMode::AntiHacker,
            vault_type: VaultType::Sentinel,
            replication_type: ReplicationType::Shared,
            sentinel: SentinelConfiguration::Enabled(crate::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 0.into(),
            }),
        };
        let yaml = VaultFormatTestData::serialize_stored_yaml_with_name_architecture(
            &[],
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultNameRef::Named("Team vault"),
            VaultVersionWrite::Version(7.into()),
            &architecture,
        )?;
        assert!(yaml.as_str().contains("architecture:"));
        assert!(yaml.as_str().contains("device_mode:"));
        assert_eq!(
            VaultFormatTestData::read_vault_architecture(yaml.as_str())?,
            architecture
        );
        Ok(())
    }

    #[test]
    fn invalid_architecture_metadata_is_rejected() -> TestResult {
        let yaml = VaultRecordSet::from([].as_slice()).write_yaml()?;
        let invalid = &yaml.as_str().replace("state: disabled", "state: enabled");
        assert_ne!(invalid.as_str(), yaml.as_str());
        assert!(VaultFormatTestData::read_vault_architecture(invalid).is_err());
        Ok(())
    }

    #[test]
    fn unknown_architecture_mode_reports_stable_validation_key() -> TestResult {
        use error::Error;

        let yaml = VaultRecordSet::from([].as_slice()).write_yaml()?;
        let invalid = &yaml
            .as_str()
            .replace("data: standard", "data: future-device-mode");
        assert_ne!(invalid.as_str(), yaml.as_str());
        let error = VaultFormatTestData::read_vault_architecture(invalid)
            .err()
            .ok_or_else(|| io::Error::other("vault format test should reject invalid input"))?;
        let source = error
            .source()
            .ok_or_else(|| io::Error::other("test source value must exist"))?
            .to_string();
        assert!(
            source.contains("errors.validation.unknown_device_mode:future-device-mode"),
            "{source}"
        );
        Ok(())
    }

    #[test]
    fn vault_name_roundtrip_and_update() -> TestResult {
        let records = VaultFormatTestData::sample_records();
        let yaml = VaultFormatTestData::serialize_stored_yaml_with_name(
            &records,
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultNameRef::Named("  Personal vault  "),
            VaultVersionWrite::Version(1.into()),
        )?;
        assert!(yaml.as_str().contains("name:"));
        assert_eq!(
            VaultFormatTestData::read_vault_name(yaml.as_str())?,
            VaultName::Named("Personal vault".to_owned())
        );
        assert_eq!(
            VaultFormatTestData::deserialize_stored_yaml(yaml.as_str())?,
            records
        );

        let renamed = VaultFormatTestData::set_vault_name(yaml.as_str(), "Work vault")?;
        assert_eq!(
            VaultFormatTestData::read_vault_name(renamed.as_str())?,
            VaultName::Named("Work vault".to_owned())
        );
        assert_eq!(
            u64::from(VaultFormatTestData::read_vault_version(renamed.as_str())?),
            1
        );
        assert_eq!(
            VaultFormatTestData::read_vault_store_id(renamed.as_str())?,
            VaultStoreIdentity::Assigned("store_SMypl8K0w9Y".to_owned())
        );
        assert_eq!(
            VaultFormatTestData::deserialize_stored_yaml(renamed.as_str())?,
            records
        );
        Ok(())
    }

    #[test]
    fn unsupported_schema_version_is_rejected() -> TestResult {
        let yaml = VaultRecordSet::from([].as_slice()).write_yaml()?;
        let unsupported = yaml.as_str().replacen("version: V2", "version: V99", 1);
        let doc = VaultFormatDocument::from(unsupported.as_str());
        assert!(doc.schema_version().is_err());
        assert!(doc.deserialize_yaml().is_err());
        assert!(doc.rename("Team").is_err());
        Ok(())
    }
}
