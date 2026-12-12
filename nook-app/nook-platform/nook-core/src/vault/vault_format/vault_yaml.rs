// Keep the archived Serde callback paths bound to V1 when the current types advance.
use self::StoredVaultYamlV1 as StoredVaultYaml;
use super::{VaultNameV1, VaultNameVersions, VaultStoreIdentityV1, VaultStoreIdentityVersions};
use super::{VaultNameV1 as VaultName, VaultStoreIdentityV1 as VaultStoreIdentity};
use crate::errors::{VaultFormatError, VaultFormatResult};
use crate::{
    AgeArmoredCiphertext, AuthEnvelopes, AuthKeyId, SecretId, StoredRecordPayload,
    StoredSecretRecord, VaultArchitecture, VaultMetaRecord,
};
use crate::{
    DeviceModeVersions, RecordTypeDeclarationV1, ReplicationTypeVersions,
    SentinelConfigurationVersions, VaultTypeVersions,
};
use nook_app_common::{
    Current, Initial, MigrationError, Nested, Next, ObjectId, VersionFamily, Versioned,
    VersionedObject,
};
use nook_auth2::RecordTypeDeclarationVersions;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct AuthYamlRecord {
    /// SHA256(public key) — public key is never stored in the vault file.
    pub(super) pk_id: String,
    pub(super) secrets_key: String,
    pub(super) members_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct MembersYamlRecord {
    pub(super) pk_id: String,
    pub(super) ciphertext: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(crate) struct StoredVaultYamlV1 {
    /// Explicit projection-cache schema.
    pub(super) schema_version: u32,
    /// Monotonic revision counter — incremented on every save.
    #[serde(default, skip_serializing_if = "StoredVaultYaml::version_is_zero")]
    pub(super) vault_version: u64,
    /// Logical secret-store identity — same id on every provider replica of this vault.
    #[serde(default, skip_serializing_if = "VaultStoreIdentity::is_unassigned")]
    pub(super) store_id: VaultStoreIdentityV1,
    /// Human-readable vault label.
    #[serde(default, skip_serializing_if = "VaultName::is_unnamed")]
    pub(super) name: VaultNameV1,
    /// Grouped vault architecture modes.
    #[serde(default, skip_serializing_if = "VaultArchitecture::is_default")]
    pub(super) architecture: VaultArchitecture,
    #[serde(default)]
    pub(super) secrets: Vec<StoredSecretRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) auth: Vec<AuthYamlRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) joins: Vec<StoredSecretRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) members: Vec<MembersYamlRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) sentinel_shares: Vec<StoredSecretRecord>,
}

impl Versioned for StoredVaultYamlV1 {
    type Family = StoredVaultYamlVersions;
    const VERSION: u32 = 1;
}

/// A projection has an explicit writer schema. Each child then routes by
/// its own version, including every declaration in the three row sections.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredVaultYamlV2 {
    schema_version: u32,
    pub(super) vault_version: u64,
    pub(super) store_id: Nested<VaultStoreIdentityVersions>,
    pub(super) name: Nested<VaultNameVersions>,
    pub(super) architecture: ProjectionArchitecture,
    secrets: Vec<ProjectionRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    auth: Vec<AuthYamlRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    joins: Vec<ProjectionRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    members: Vec<MembersYamlRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sentinel_shares: Vec<ProjectionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectionArchitecture {
    device_mode: Nested<DeviceModeVersions>,
    vault_type: Nested<VaultTypeVersions>,
    replication_type: Nested<ReplicationTypeVersions>,
    sentinel: Nested<SentinelConfigurationVersions>,
}

impl From<VaultArchitecture> for ProjectionArchitecture {
    fn from(value: VaultArchitecture) -> Self {
        Self {
            device_mode: Nested::new(value.device_mode.into()),
            vault_type: Nested::new(value.vault_type.into()),
            replication_type: Nested::new(value.replication_type.into()),
            sentinel: Nested::new(value.sentinel.into()),
        }
    }
}

impl ProjectionArchitecture {
    pub(super) fn curr(self) -> Result<VaultArchitecture, MigrationError> {
        Ok(VaultArchitecture {
            device_mode: self.device_mode.curr()?,
            vault_type: self.vault_type.curr()?,
            replication_type: self.replication_type.curr()?,
            sentinel: self.sentinel.curr()?,
        })
    }
}

/// Signed rows retain their scalar declaration. Only the projection wraps
/// that declaration, leaving the opaque payload and identifier untouched.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ProjectionRecord {
    #[serde(rename = "id")]
    key: SecretId,
    #[serde(rename = "type")]
    secret_type: Nested<RecordTypeDeclarationVersions>,
    #[serde(rename = "data")]
    value: StoredRecordPayload,
}

impl From<StoredSecretRecord> for ProjectionRecord {
    fn from(row: StoredSecretRecord) -> Self {
        Self {
            key: row.key,
            secret_type: Nested::new(RecordTypeDeclarationVersions::V1(row.secret_type)),
            value: row.value,
        }
    }
}

impl ProjectionRecord {
    fn curr(mut self) -> Result<Self, MigrationError> {
        self.secret_type = Nested::new(self.secret_type.curr()?.into());
        Ok(self)
    }

    fn into_stored(self) -> VaultFormatResult<StoredSecretRecord> {
        Ok(StoredSecretRecord {
            key: self.key,
            secret_type: self.secret_type.curr()?.into_stored()?,
            value: self.value,
        })
    }
}

impl Versioned for StoredVaultYamlV2 {
    type Family = StoredVaultYamlVersions;
    const VERSION: u32 = 2;
}

impl From<StoredVaultYamlV1> for StoredVaultYamlV2 {
    fn from(value: StoredVaultYamlV1) -> Self {
        Self {
            schema_version: Self::VERSION,
            vault_version: value.vault_version,
            store_id: Nested::new(VaultStoreIdentityVersions::V1(value.store_id)),
            name: Nested::new(VaultNameVersions::V1(value.name)),
            architecture: value.architecture.into(),
            secrets: value
                .secrets
                .into_iter()
                .map(ProjectionRecord::from)
                .collect(),
            auth: value.auth,
            joins: value
                .joins
                .into_iter()
                .map(ProjectionRecord::from)
                .collect(),
            members: value.members,
            sentinel_shares: value
                .sentinel_shares
                .into_iter()
                .map(ProjectionRecord::from)
                .collect(),
        }
    }
}

pub(crate) enum StoredVaultYamlVersions {
    V1(StoredVaultYamlV1),
    V2(StoredVaultYamlV2),
}

impl From<StoredVaultYamlV2> for StoredVaultYamlVersions {
    fn from(value: StoredVaultYamlV2) -> Self {
        Self::V2(value)
    }
}

impl TryFrom<StoredVaultYamlVersions> for StoredVaultYamlV1 {
    type Error = MigrationError;

    fn try_from(value: StoredVaultYamlVersions) -> Result<Self, Self::Error> {
        match value {
            StoredVaultYamlVersions::V1(value) => Ok(value),
            StoredVaultYamlVersions::V2(_) => Err(MigrationError::TargetMismatch {
                requested: Self::VERSION,
                actual: StoredVaultYamlV2::VERSION,
            }),
        }
    }
}

const _: () = StoredVaultYamlVersions::CHECK;

impl VersionFamily for StoredVaultYamlVersions {
    type History = Next<Initial<StoredVaultYamlV1>, StoredVaultYamlV2>;
    const ID: ObjectId = ObjectId::StoredVaultYaml;

    fn version(&self) -> u32 {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V2(mut vault) = self else {
            return Err(MigrationError::TargetMismatch {
                requested: Self::CURRENT,
                actual: StoredVaultYamlV1::VERSION,
            });
        };
        // This pass runs even when the parent is already V2.
        vault.name = Nested::new(vault.name.curr()?.into());
        vault.store_id = Nested::new(vault.store_id.curr()?.into());
        vault.architecture = vault.architecture.curr()?.into();
        vault.secrets = Self::current_records(vault.secrets)?;
        vault.joins = Self::current_records(vault.joins)?;
        vault.sentinel_shares = Self::current_records(vault.sentinel_shares)?;
        Ok(vault)
    }
}

impl StoredVaultYamlVersions {
    fn current_records(
        records: Vec<ProjectionRecord>,
    ) -> Result<Vec<ProjectionRecord>, MigrationError> {
        records.into_iter().map(ProjectionRecord::curr).collect()
    }
}

pub(super) struct ValidatedProjection {
    pub(super) records: Vec<StoredSecretRecord>,
    pub(super) architecture: VaultArchitecture,
    pub(super) name: super::VaultName,
    pub(super) store_id: super::VaultStoreIdentity,
    pub(super) vault_version: u64,
}

impl StoredVaultYamlV2 {
    pub(super) fn from_records(records: &[StoredSecretRecord]) -> VaultFormatResult<Self> {
        // The signed-row partitioner also rejects browser-local credentials.
        let partition = StoredVaultYamlV1::from_records(records)?;
        Ok(StoredVaultYamlVersions::V1(partition).curr()?)
    }

    /// Validate every section before exposing even a label or authorizing a rewrite.
    pub(super) fn admit(self) -> VaultFormatResult<ValidatedProjection> {
        let mut records = self
            .secrets
            .into_iter()
            .map(ProjectionRecord::into_stored)
            .collect::<VaultFormatResult<Vec<_>>>()?;
        records.extend(
            self.auth
                .into_iter()
                .map(AuthYamlRecord::into_stored_record)
                .collect::<VaultFormatResult<Vec<_>>>()?,
        );
        records.extend(
            self.joins
                .into_iter()
                .map(ProjectionRecord::into_stored)
                .collect::<VaultFormatResult<Vec<_>>>()?,
        );
        records.extend(
            self.members
                .into_iter()
                .map(MembersYamlRecord::into_stored_record)
                .collect::<VaultFormatResult<Vec<_>>>()?,
        );
        records.extend(
            self.sentinel_shares
                .into_iter()
                .map(ProjectionRecord::into_stored)
                .collect::<VaultFormatResult<Vec<_>>>()?,
        );
        if records
            .iter()
            .any(|record| StoredVaultYamlV1::is_local_device_wrapper(record.value.as_str()))
        {
            return Err(VaultFormatError::InvalidAuthRecord(
                "browser-local device wrapper in vault projection".to_owned(),
            ));
        }
        let architecture = self.architecture.curr()?;
        architecture.validate_records(&records)?;
        Ok(ValidatedProjection {
            records,
            architecture,
            name: self.name.curr()?,
            store_id: self.store_id.curr()?,
            vault_version: self.vault_version,
        })
    }
}

impl AuthYamlRecord {
    pub(super) fn from_stored_record(record: &StoredSecretRecord) -> VaultFormatResult<Self> {
        let envelopes = crate::AuthEnvelopes::parse(record.value.as_str())
            .map_err(|error| VaultFormatError::InvalidAuthRecord(error.to_string()))?;
        Ok(Self {
            pk_id: crate::AuthKeyId::parse(record.key.as_str())
                .map_or_else(|_| record.key.to_string(), |id| id.to_string()),
            secrets_key: envelopes.secrets_key.as_str().to_owned(),
            members_key: envelopes.members_key.as_str().to_owned(),
        })
    }

    pub(super) fn into_stored_record(self) -> VaultFormatResult<StoredSecretRecord> {
        let pk_id = AuthKeyId::parse(&self.pk_id)?;
        Ok(StoredSecretRecord {
            key: SecretId::from_vault_record(pk_id.as_str()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(
                serde_json::to_string(&AuthEnvelopes {
                    secrets_key: AgeArmoredCiphertext::try_from(self.secrets_key)?,
                    members_key: AgeArmoredCiphertext::try_from(self.members_key)?,
                })
                .map_err(VaultFormatError::JsonSerialize)?,
            ),
        })
    }
}

impl MembersYamlRecord {
    pub(super) fn into_stored_record(self) -> VaultFormatResult<StoredSecretRecord> {
        let pk_id = AuthKeyId::parse(&self.pk_id)?;
        Ok(StoredSecretRecord {
            key: SecretId::from_vault_record(&pk_id.member_record_key()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_age_armored(AgeArmoredCiphertext::try_from(
                self.ciphertext,
            )?),
        })
    }
}

impl StoredVaultYamlV1 {
    pub(super) fn from_records(records: &[StoredSecretRecord]) -> VaultFormatResult<Self> {
        let mut vault = Self {
            schema_version: Self::VERSION,
            ..Self::default()
        };
        for record in records {
            // Device-protection wrappers are browser-local state. Keep this final
            // serialization boundary defensive even if a caller accidentally
            // mixes an IndexedDB wrapper into the vault record collection.
            if Self::is_local_device_wrapper(record.value.as_str()) {
                if !record.secret_type.is_undeclared() {
                    return Err(VaultFormatError::InvalidAuthRecord(
                        "browser-local device wrapper cannot be a typed vault secret".to_owned(),
                    ));
                }
                continue;
            }
            match (record)
                .classify()
                .map_err(|error| VaultFormatError::InvalidAuthRecord(error.to_string()))?
            {
                VaultMetaRecord::Join(..) => vault.joins.push(record.clone()),
                VaultMetaRecord::Member(auth_id, _) => vault.members.push(MembersYamlRecord {
                    pk_id: auth_id.to_string(),
                    ciphertext: record.value.as_str().to_owned(),
                }),
                VaultMetaRecord::Auth(..) => {
                    vault.auth.push(AuthYamlRecord::from_stored_record(record)?);
                }
                VaultMetaRecord::SentinelShare(..) => vault.sentinel_shares.push(record.clone()),
                VaultMetaRecord::Secret(..) => vault.secrets.push(record.clone()),
            }
        }
        for secret in &mut vault.secrets {
            if let Ok(id) = crate::SecretId::parse(secret.key.as_str()) {
                secret.key = id;
            }
        }
        Ok(vault)
    }

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub(super) fn version_is_zero(version: &u64) -> bool {
        *version == 0
    }

    fn is_local_device_wrapper(value: &str) -> bool {
        let Ok(payload) = serde_json::from_str::<serde_json::Value>(value) else {
            return false;
        };
        // A versioned keyring contains [version, wrapper]. Even a bad
        // discriminator must not let browser-local key material through.
        let candidate = match payload.as_array().map(Vec::as_slice) {
            Some([_, wrapper]) => wrapper,
            _ => &payload,
        };
        let Some(fields) = candidate.as_object() else {
            return false;
        };
        // Marker fields can be missing or malformed in corrupted/future local wrappers.
        // Identify browser-local material by the remaining required structural fields.
        let has_fields =
            |required: &[&str]| required.iter().all(|field| fields.contains_key(*field));
        has_fields(&["credentialId", "userHandle", "prfInput", "kdf"])
            || has_fields(&["kdf", "iterations", "salt", "cipher", "nonce", "ciphertext"])
    }
}

#[cfg(test)]
mod tests {
    use crate::{CreateSentinelShareRecordsRequest, SentinelShareEnvelope};
    use crate::{DeviceIdentity, DeviceMode, DeviceSigningPublicKey, SecretType};
    use crate::{
        PasskeyDeviceProtectionMode, PasskeyRegistration, PasskeyRegistrationInput,
        WebAuthnPrfInput,
    };

    use std::slice;

    use super::super::{
        StoredVaultYaml as CurrentVaultYaml, VaultFormatDocument, VaultNameRef, VaultRecordSet,
        VaultStoreIdentityRef, VaultVersionWrite,
    };
    use super::*;

    struct VaultYamlTestData;

    impl VaultYamlTestData {
        fn sid(label: &str) -> SecretId {
            SecretId::from_vault_record(label)
        }

        fn serialize_stored_yaml(
            records: &[StoredSecretRecord],
        ) -> VaultFormatResult<super::super::VaultYamlBlob> {
            VaultRecordSet::serialize_yaml(records)
        }

        fn serialize_stored_yaml_with_name_architecture(
            records: &[StoredSecretRecord],
            store_id: VaultStoreIdentityRef<'_>,
            name: VaultNameRef<'_>,
            version: VaultVersionWrite,
            architecture: &VaultArchitecture,
        ) -> VaultFormatResult<super::super::VaultYamlBlob> {
            VaultRecordSet::serialize_yaml_with_name_architecture(
                records,
                store_id,
                name,
                version,
                architecture,
            )
        }

        fn deserialize_stored_yaml(stored: &str) -> VaultFormatResult<Vec<StoredSecretRecord>> {
            VaultFormatDocument::new(stored).deserialize_yaml()
        }

        fn auth_to_stored_record(record: AuthYamlRecord) -> VaultFormatResult<StoredSecretRecord> {
            AuthYamlRecord::into_stored_record(record)
        }

        fn partition_yaml_records(
            records: &[StoredSecretRecord],
        ) -> VaultFormatResult<CurrentVaultYaml> {
            CurrentVaultYaml::from_records(records)
        }
    }

    #[test]
    fn projection_migration_preserves_nested_values_and_opaque_rows() -> anyhow::Result<()> {
        use nook_app_common::Migration;

        let record = StoredSecretRecord {
            key: VaultYamlTestData::sid("example"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
            value: StoredRecordPayload::from_trusted("encrypted".to_owned()),
        };
        let architecture = VaultArchitecture::simple_personal(DeviceMode::AntiHacker);
        let stored = VaultYamlTestData::serialize_stored_yaml_with_name_architecture(
            slice::from_ref(&record),
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultNameRef::Named("Team"),
            VaultVersionWrite::Version(17.into()),
            &architecture,
        )?;
        let doc = VaultFormatDocument::new(stored.as_str());
        assert_eq!(doc.architecture()?, architecture);
        assert_eq!(doc.deserialize_yaml()?, vec![record]);
        assert_eq!(doc.rename("Team")?.as_str(), stored.as_str());

        let future = Migration {
            from: VaultNameVersions::CURRENT,
            to: 2,
        };
        let name = VaultNameVersions::V1(VaultNameV1::Named("Team".to_owned()));
        assert!(
            matches!(name.migrate(future), Err(MigrationError::Unsupported(request)) if request == future)
        );
        Ok(())
    }

    #[test]
    fn auth_and_join_records_use_dedicated_yaml_sections() -> anyhow::Result<()> {
        use crate::multi_device::{DeviceIdentity, JoinRequest};

        let device_id = "abc123def4567890";
        let auth_id = format!("key_{}", "a".repeat(64));
        let joiner = DeviceIdentity::generate()?;
        let join_request = JoinRequest {
            device_id: joiner.device_id().clone(),
            public_key: joiner.public_key(),
            signing_public_key: DeviceSigningPublicKey::default(),
            requested_at: "2026-01-01T00:00:00Z".to_owned(),
        };
        let join_id = join_request.device_id.as_str();
        let records = vec![
            StoredSecretRecord {
                key: VaultYamlTestData::sid("github.com"),
                secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
                value: StoredRecordPayload::from_trusted("encrypted-user-secret".to_owned()),
            },
            VaultYamlTestData::auth_to_stored_record(AuthYamlRecord {
                pk_id: auth_id,
                secrets_key:
                    "-----BEGIN AGE ENCRYPTED FILE-----\nsecrets\n-----END AGE ENCRYPTED FILE-----"
                        .to_owned(),
                members_key:
                    "-----BEGIN AGE ENCRYPTED FILE-----\nmembers\n-----END AGE ENCRYPTED FILE-----"
                        .to_owned(),
            })?,
            StoredSecretRecord {
                key: VaultYamlTestData::sid(join_id),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from_trusted(serde_json::to_string(&join_request)?),
            },
        ];

        let stored = VaultYamlTestData::serialize_stored_yaml(&records)?;
        assert!(stored.as_str().contains("secrets:"));
        assert!(stored.as_str().contains("auth:"));
        assert!(stored.as_str().contains("joins:"));
        assert!(stored.as_str().contains("pk_id: "));
        assert!(stored.as_str().contains("secrets_key: "));
        assert!(stored.as_str().contains("members_key: "));
        assert!(!stored.as_str().contains("dec: "));
        assert!(!stored.as_str().contains("auth:\n- key:"));
        assert!(!stored.as_str().contains(device_id));

        assert_eq!(
            VaultYamlTestData::deserialize_stored_yaml(stored.as_str())?.len(),
            3
        );
        Ok(())
    }

    #[test]
    fn member_records_use_pk_id_and_ciphertext_yaml_fields() -> anyhow::Result<()> {
        let auth_id = format!("key_{}", "c".repeat(64));
        let records = vec![StoredSecretRecord {
            key: VaultYamlTestData::sid(&format!("member:{auth_id}")),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(
                "-----BEGIN AGE ENCRYPTED FILE-----\nline\n-----END AGE ENCRYPTED FILE-----"
                    .to_owned(),
            ),
        }];

        let stored = VaultYamlTestData::serialize_stored_yaml(&records)?;
        assert!(stored.as_str().contains("members:"));
        assert!(stored.as_str().contains("pk_id:"));
        assert!(stored.as_str().contains("ciphertext:"));
        assert!(stored.as_str().contains(&auth_id));
        assert!(!stored.as_str().contains("member:"));

        let parsed = VaultYamlTestData::deserialize_stored_yaml(stored.as_str())?;
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed.first().map(|record| record.key.as_str()),
            Some(format!("member:{auth_id}").as_str())
        );
        Ok(())
    }

    #[test]
    fn invalid_reserved_sentinel_share_never_enters_secret_yaml() {
        let invalid = StoredSecretRecord {
            key: VaultYamlTestData::sid("sentinel_share:0123456789abcdef"),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(r#"{"version":3}"#.to_owned()),
        };
        assert!(matches!(
            VaultYamlTestData::partition_yaml_records(&[invalid]),
            Err(VaultFormatError::InvalidAuthRecord(_))
        ));
    }

    #[test]
    fn local_device_wrapper_is_excluded_from_yaml_partition() -> anyhow::Result<()> {
        let credential_id = crate::WebAuthnCredentialId::try_from(vec![7u8; 48])?;
        let user_handle = crate::WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let prf_output = crate::WebAuthnPrfOutput::try_from(vec![10u8; 32])?;
        let material = PasskeyRegistration::new(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&prf_output)?;
        let local_record = material.record().to_json()?;
        let unsupported = local_record.replace(r#""version":4"#, r#""version":99"#);
        let unknown = local_record.replace(
            r#""protection":"passkey-wrapped-local""#,
            r#""protection":"future-local-wrapper""#,
        );
        let missing = local_record.replace(r#""protection":"passkey-wrapped-local","#, "");
        let numeric = local_record.replace(
            "\"protection\":\"passkey-wrapped-local\"",
            "\"protection\":7",
        );
        let invalid_typed = StoredSecretRecord {
            key: VaultYamlTestData::sid("typed_wrapper_shape"),
            secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
            value: StoredRecordPayload::from_trusted(
                r#"{"version":4,"protection":"passkey-wrapped-local","credentialId":7,"userHandle":"local","prfInput":"local","kdf":"HKDF-SHA256"}"#.to_owned(),
            ),
        };
        assert_ne!(unsupported, local_record);
        assert_ne!(unknown, local_record);
        assert_ne!(missing, local_record);
        assert_ne!(numeric, local_record);
        assert!(matches!(
            VaultYamlTestData::partition_yaml_records(&[invalid_typed]),
            Err(VaultFormatError::InvalidAuthRecord(_))
        ));
        let records = [local_record, unsupported, unknown, missing, numeric]
            .into_iter()
            .enumerate()
            .map(|(index, value)| StoredSecretRecord {
                key: VaultYamlTestData::sid(&format!("device_identity_wrapped_{index}")),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from_trusted(value),
            })
            .collect::<Vec<_>>();
        let architecture = VaultArchitecture {
            device_mode: DeviceMode::AntiHacker,
            ..VaultArchitecture::default()
        };

        let yaml = VaultYamlTestData::serialize_stored_yaml_with_name_architecture(
            &records,
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultNameRef::Named("Anti-hacker vault"),
            VaultVersionWrite::Version(1.into()),
            &architecture,
        )?;
        let stored = yaml.as_str();
        assert!(stored.contains("device_mode:"));
        assert!(stored.contains("anti-hacker"));
        assert!(stored.contains("secrets: []"));
        assert!(!stored.contains("passkey-wrapped-local"));
        assert!(!stored.contains("future-local-wrapper"));
        assert!(!stored.contains("version: 99"));
        assert!(!stored.contains("credentialId"));
        assert!(!stored.contains("ciphertext"));
        assert!(!stored.contains("AGE-SECRET-KEY-"));
        Ok(())
    }

    #[test]
    fn sentinel_records_use_dedicated_yaml_section() -> anyhow::Result<()> {
        let keys = crate::VaultKeys::generate()?;
        let first = DeviceIdentity::generate()?;
        let second = DeviceIdentity::generate()?;
        let shares = SentinelShareEnvelope::create_sentinel_share_records(
            CreateSentinelShareRecordsRequest {
                keys: &keys,
                participants: &[first, second],
                threshold: 2.into(),
            },
        )?;
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            crate::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );

        let yaml = VaultYamlTestData::serialize_stored_yaml_with_name_architecture(
            &shares,
            VaultStoreIdentityRef::Assigned("store_SMypl8K0w9Y"),
            VaultNameRef::Named("Sentinel vault"),
            VaultVersionWrite::Version(1.into()),
            &architecture,
        )?;
        assert!(yaml.as_str().contains("sentinel_shares:"));
        assert!(!yaml.as_str().contains("auth:"));
        assert!(yaml.as_str().contains("secrets: []"));

        let parsed = VaultYamlTestData::deserialize_stored_yaml(yaml.as_str())?;
        assert_eq!(parsed, shares);
        for record in &parsed {
            assert!(matches!(
                (record).classify()?,
                VaultMetaRecord::SentinelShare(..)
            ));
        }
        Ok(())
    }

    #[test]
    fn auth_envelopes_roundtrip_through_internal_json() -> anyhow::Result<()> {
        let auth_id = format!("key_{}", "b".repeat(64));
        let record = VaultYamlTestData::auth_to_stored_record(AuthYamlRecord {
            pk_id: auth_id.clone(),
            secrets_key: "-----BEGIN AGE ENCRYPTED FILE-----\ns\n-----END AGE ENCRYPTED FILE-----"
                .to_owned(),
            members_key: "-----BEGIN AGE ENCRYPTED FILE-----\nm\n-----END AGE ENCRYPTED FILE-----"
                .to_owned(),
        })?;

        let yaml = VaultYamlTestData::serialize_stored_yaml(slice::from_ref(&record))?;
        assert!(yaml.as_str().contains("secrets_key:"));
        assert!(yaml.as_str().contains("members_key:"));
        assert!(!yaml.as_str().contains("dek:"));
        assert!(!yaml.as_str().contains("mek:"));

        let parsed = VaultYamlTestData::deserialize_stored_yaml(yaml.as_str())?;
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed.first().map(|record| record.key.as_str()),
            Some(auth_id.as_str())
        );

        let record = parsed
            .first()
            .unwrap_or_else(|| panic!("vault YAML fixture must contain one record"));
        let envelopes = crate::AuthEnvelopes::parse(record.value.as_str())?;
        assert!(
            envelopes
                .secrets_key
                .as_str()
                .contains("BEGIN AGE ENCRYPTED FILE")
        );
        assert!(
            envelopes
                .members_key
                .as_str()
                .contains("BEGIN AGE ENCRYPTED FILE")
        );
        Ok(())
    }
}
