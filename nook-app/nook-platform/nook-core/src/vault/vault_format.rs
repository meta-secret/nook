//! Owned parsing and serialization actions for the persisted vault format.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{VaultFormatError, VaultFormatResult};
use crate::vault_wire::StoredVaultYaml as VaultYamlBlob;
use crate::{StoredSecretRecord, VaultArchitecture, VaultSchemaVersion};

mod access;
mod inspection;
mod model;
pub(super) use access::{DeviceRecords, ResolvedRecords, SentinelRecords};
use inspection::Inspection;
pub(super) use inspection::{Projection, ProjectionRead};
mod projection;
mod vault_yaml;

pub use model::*;
use nook_app_common::{Current, VersionFamily};
pub use vault_yaml::ProjectionMigration;
pub(super) use vault_yaml::StoredVaultYamlVersions;
use vault_yaml::ValidatedProjection;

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
    /// Recognition does not establish that the schema or records are supported.
    pub fn detect(&self) -> VaultFormatResult<VaultFormat> {
        Inspection::try_from(self).map(VaultFormat::from)
    }

    /// Maximum projection YAML schema this build reads and writes.
    #[must_use]
    pub const fn current_schema_version() -> VaultSchemaVersion {
        VaultSchemaVersion::CURRENT
    }

    /// Return the revision of a recognized projection.
    pub fn schema_version(&self) -> VaultFormatResult<VaultSchemaVersion> {
        Inspection::try_from(self)?.try_into()
    }

    /// Read the human-readable vault label from on-disk YAML.
    pub fn name(&self) -> VaultFormatResult<VaultName> {
        match self.inspect(ProjectionRead::Name)? {
            Projection::Empty => Ok(VaultName::Unnamed),
            Projection::Stored(vault) => Ok(vault.name),
        }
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
            VaultStoreIdentity::try_from(VaultStoreIdentityRef::Assigned(update.store_id))?;
        self.rename_with_writer(update.name, ProjectionWriter::CurrentForStore(expected))
    }

    fn rename_with_writer(
        self,
        name: &str,
        writer: ProjectionWriter,
    ) -> VaultFormatResult<VaultYamlBlob> {
        let Projection::Stored(vault) = self.inspect(ProjectionRead::Name)? else {
            return Err(VaultFormatError::YamlMissingSections);
        };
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
            VaultVersionWrite::Version(vault.vault_version),
            &vault.architecture,
        )
    }

    /// Read the monotonic revision counter from on-disk YAML.
    pub fn version(&self) -> VaultFormatResult<crate::VaultVersion> {
        match self.inspect(ProjectionRead::Version)? {
            Projection::Empty => Ok(0.into()),
            Projection::Stored(vault) => Ok(vault.vault_version),
        }
    }

    /// Read the logical secret-store id from on-disk YAML.
    pub fn store_id(&self) -> VaultFormatResult<VaultStoreIdentity> {
        match self.inspect(ProjectionRead::StoreId)? {
            Projection::Empty => Ok(VaultStoreIdentity::Unassigned),
            Projection::Stored(vault) => Ok(vault.store_id),
        }
    }

    /// Read grouped architecture metadata from on-disk YAML.
    pub fn architecture(&self) -> VaultFormatResult<VaultArchitecture> {
        match self.inspect(ProjectionRead::Architecture)? {
            Projection::Empty => Ok(VaultArchitecture::default()),
            Projection::Stored(vault) => Ok(vault.architecture),
        }
    }

    /// Detect a stored projection, then decode and admit its records.
    pub fn read_records(&self) -> VaultFormatResult<Vec<StoredSecretRecord>> {
        match self.inspect(ProjectionRead::Records)? {
            Projection::Empty => Ok(Vec::new()),
            Projection::Stored(vault) => Ok(vault.records),
        }
    }

    /// An explicit YAML input goes directly through the strict storage codec.
    pub fn deserialize_yaml(&self) -> VaultFormatResult<Vec<StoredSecretRecord>> {
        if self.stored.trim().is_empty() {
            return Ok(Vec::new());
        }
        let schema = StoredVaultYamlVersions::decode(self.stored, |_| {
            VaultFormatError::YamlMissingSections
        })?;
        Ok(ValidatedProjection::try_from(schema.curr())?.records)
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
        StoredVaultYamlVersions::V2(vault).try_into()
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

impl TryFrom<VaultStoreIdentityRef<'_>> for VaultStoreIdentityV1 {
    type Error = VaultFormatError;
    fn try_from(store_id: VaultStoreIdentityRef<'_>) -> VaultFormatResult<VaultStoreIdentity> {
        match store_id {
            VaultStoreIdentityRef::Assigned(id) => {
                crate::StoreId::parse(id)?;
                Ok(VaultStoreIdentity::Assigned(id.to_owned()))
            }
            VaultStoreIdentityRef::Unassigned => Ok(VaultStoreIdentity::Unassigned),
        }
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

impl From<&str> for VaultNameV1 {
    fn from(value: &str) -> Self {
        match value.trim() {
            "" => Self::Unnamed,
            name => Self::Named(name.to_owned()),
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

        assert!(!stored.as_str().contains("unlock:"));
        assert!(!stored.as_str().contains("envelope:"));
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
            let projection = VaultFormatDocument::from(&stored);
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
        let Err(error @ VaultFormatError::UnrecognizedFormat) =
            VaultFormatTestData::detect_stored_format("sensitive-input-marker")
        else {
            panic!("unknown documents must fail recognition");
        };
        assert!(!format!("{error} {error:?}").contains("sensitive-input-marker"));
        Ok(())
    }

    #[test]
    fn detect_empty_defaults_to_yaml() -> TestResult {
        assert!(VaultFormatTestData::deserialize_stored_yaml("")?.is_empty());
        assert!(VaultFormatTestData::deserialize_stored_yaml("  \n")?.is_empty());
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
