#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Connect-time vault assessment and session hydration from stored YAML.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::vault_format::{DeviceRecords, ProjectionRead, ResolvedRecords, SentinelRecords};
use nook_auth2::AssessConnectAccessRequest;

use crate::errors::VaultResult;
use crate::{
    AppKey, ConnectAccessStatus, Database, StoredSecretRecord, VaultArchitecture, VaultCrypto,
    VaultError, VaultFormatDocument, VaultKeys, VaultMetaState, VaultRecordView,
};
use std::fmt;
use wasm_bindgen::prelude::wasm_bindgen;

/// Connect pre-flight status shared by every host adapter.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultAccessStatus {
    NewVault,
    Ready,
    NeedsEnrollment,
    JoinPending,
    /// The selected remote provider holds none of this vault's events yet.
    RemoteMissing,
}

impl fmt::Display for VaultAccessStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewVault => f.write_str("new_vault"),
            Self::Ready => f.write_str("ready"),
            Self::NeedsEnrollment => f.write_str("needs_enrollment"),
            Self::JoinPending => f.write_str("join_pending"),
            Self::RemoteMissing => f.write_str("remote_missing"),
        }
    }
}

impl From<ConnectAccessStatus> for VaultAccessStatus {
    fn from(status: ConnectAccessStatus) -> Self {
        match status {
            ConnectAccessStatus::Ready => Self::Ready,
            ConnectAccessStatus::NeedsEnrollment => Self::NeedsEnrollment,
            ConnectAccessStatus::JoinPending => Self::JoinPending,
        }
    }
}

/// Decrypted session material loaded from a stored vault blob.
pub struct LoadedVault {
    pub database: Database,
    pub meta: VaultMetaState,
    pub secrets_key: crate::SymmetricKey,
    pub members_key: crate::SymmetricKey,
}

/// Unlocked vault material without a hydrated plaintext secret database.
/// ```compile_fail,E0451
/// use nook_core::{UnlockedVault, VaultMetaState, SymmetricKey};
/// let forge = |meta: VaultMetaState, secrets_key: SymmetricKey, members_key: SymmetricKey| {
///     UnlockedVault { meta, secrets_key, members_key }
/// };
/// ```
pub struct UnlockedVault {
    meta: VaultMetaState,
    secrets_key: crate::SymmetricKey,
    members_key: crate::SymmetricKey,
}

/// Extracted session data; this DTO cannot invoke hydration or mint an unlocked capability.
pub struct UnlockedVaultMaterial {
    pub meta: VaultMetaState,
    pub secrets_key: crate::SymmetricKey,
    pub members_key: crate::SymmetricKey,
}

/// Non-secret top-level YAML metadata captured without decrypting records.
pub struct VaultContentMetadata {
    pub store_id: String,
    pub vault_name: String,
    pub version: crate::VaultVersion,
    pub architecture: VaultArchitecture,
}

/// Borrowed stored vault content awaiting a connect action.
#[derive(derive_more::From)]
pub struct VaultContent<'a> {
    document: VaultFormatDocument<'a>,
}

impl<'a> From<&'a str> for VaultContent<'a> {
    fn from(content: &'a str) -> Self {
        Self {
            document: content.into(),
        }
    }
}

enum ConnectProjection {
    NewVault,
    Existing(Vec<StoredSecretRecord>),
}

impl TryFrom<&VaultContent<'_>> for ConnectProjection {
    type Error = VaultError;

    fn try_from(content: &VaultContent<'_>) -> VaultResult<Self> {
        let records = content.document.read_records()?;
        match VaultRecordView::from(records.as_slice()).has_multi_device_records() {
            Ok(true) => Ok(Self::Existing(records)),
            Ok(false) => Ok(Self::NewVault),
            Err(cause) => Err(cause.into()),
        }
    }
}

impl VaultContent<'_> {
    /// A deliberate fresh start never parses pre-existing bytes.
    pub fn requires_genesis(&self, intent: VaultGenesisIntent) -> VaultResult<bool> {
        match intent {
            VaultGenesisIntent::ForceFresh => Ok(true),
            VaultGenesisIntent::DetectExisting => Ok(matches!(
                ConnectProjection::try_from(self)?,
                ConnectProjection::NewVault
            )),
        }
    }

    pub fn access_status(&self, identity: &AppKey) -> VaultResult<VaultAccessStatus> {
        match ConnectProjection::try_from(self)? {
            ConnectProjection::NewVault => Ok(VaultAccessStatus::NewVault),
            ConnectProjection::Existing(records) => Ok(VaultMetaState::assess_connect_access(
                AssessConnectAccessRequest {
                    records: &records,
                    identity,
                },
            )?
            .into()),
        }
    }
}

impl TryFrom<VaultContent<'_>> for VaultContentMetadata {
    type Error = VaultError;

    /// Read all metadata from one validated projection without decrypting secrets.
    fn try_from(content: VaultContent<'_>) -> VaultResult<Self> {
        Ok(VaultContentMetadata::try_from(
            content.document.inspect(ProjectionRead::StoreId)?,
        )?)
    }
}

impl VaultContent<'_> {
    /// Resolve keys and retain encrypted records without decrypting user items.
    pub fn unlock(self, identity: &AppKey) -> VaultResult<UnlockedVault> {
        let projection = self.document.inspect(ProjectionRead::Architecture)?;
        DeviceRecords::try_from(projection)?
            .open(identity)?
            .try_into()
    }

    pub fn load(self, identity: &AppKey) -> VaultResult<LoadedVault> {
        self.unlock(identity)?.hydrate()
    }

    /// Reconstruct a Sentinel vault using local participant identities.
    pub fn load_sentinel(self, identities: &[AppKey]) -> VaultResult<LoadedVault> {
        let projection = self.document.inspect(ProjectionRead::Architecture)?;
        let records = SentinelRecords::try_from(projection)?.reconstruct(identities)?;
        UnlockedVault::try_from(records)?.hydrate()
    }

    /// Browser contributions stay bound to the admitted Sentinel projection.
    pub fn load_sentinel_from_opened(
        self,
        opened: &[crate::OpenedSentinelShare],
    ) -> VaultResult<LoadedVault> {
        let projection = self.document.inspect(ProjectionRead::Architecture)?;
        let records = SentinelRecords::try_from(projection)?.combine(opened)?;
        UnlockedVault::try_from(records)?.hydrate()
    }
}

impl TryFrom<ResolvedRecords> for UnlockedVault {
    type Error = VaultError;

    fn try_from(resolved: ResolvedRecords) -> VaultResult<Self> {
        let meta = resolved.meta()?;
        let VaultKeys {
            secrets_key,
            members_key,
        } = resolved.into();
        Ok(Self {
            meta,
            secrets_key,
            members_key,
        })
    }
}

impl From<UnlockedVault> for UnlockedVaultMaterial {
    fn from(unlocked: UnlockedVault) -> Self {
        Self {
            meta: unlocked.meta,
            secrets_key: unlocked.secrets_key,
            members_key: unlocked.members_key,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultGenesisIntent {
    DetectExisting,
    ForceFresh,
}

impl UnlockedVault {
    /// Consume resolved keys into a hydrated plaintext session database.
    pub fn hydrate(self) -> VaultResult<LoadedVault> {
        let crypto = VaultCrypto::new(&self.secrets_key)?;
        let stored_records = self.meta.to_stored_records()?;
        let user_records = VaultRecordView::from(stored_records.as_slice()).user_records()?;
        let db = Database::from_stored_records_with_crypto(&user_records, &crypto)?;
        Ok(LoadedVault {
            database: db,
            meta: self.meta,
            secrets_key: self.secrets_key,
            members_key: self.members_key,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{MultiDeviceError, RecordTypeDeclarationV1, VaultType};
    use crate::{
        SecretId, SentinelConfiguration, StoredRecordPayload, ValidationError, VaultFormatError,
        VaultNameRef, VaultStoreIdentityRef, VaultVersionWrite,
    };

    use super::*;
    use crate::VaultRecordValidationError;
    use crate::test_support;

    #[test]
    fn vault_access_status_labels_are_stable_across_host_bindings() {
        assert_eq!(
            format!("access: {}", VaultAccessStatus::NewVault),
            "access: new_vault"
        );
        assert_eq!(
            format!("access: {}", VaultAccessStatus::Ready),
            "access: ready"
        );
        assert_eq!(
            format!("access: {}", VaultAccessStatus::NeedsEnrollment),
            "access: needs_enrollment"
        );
        assert_eq!(
            format!("access: {}", VaultAccessStatus::JoinPending),
            "access: join_pending"
        );
        assert_eq!(
            format!("access: {}", VaultAccessStatus::RemoteMissing),
            "access: remote_missing"
        );
    }
    use crate::{
        DeviceMode, ReplicationType, SentinelPolicy, StoreId, VaultRecordSet, VaultResult,
    };

    #[test]
    fn encrypted_unlock_rejects_user_rows_without_a_secret_type() {
        let record = StoredSecretRecord {
            key: SecretId::from_vault_record("secret_missingtype"),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from(
                "-----BEGIN AGE ENCRYPTED FILE-----\ninvalid".to_owned(),
            ),
        };

        assert!(matches!(
            crate::VaultMetaRecord::try_from(&record),
            Err(MultiDeviceError::MissingSecretType)
        ));
        assert!(VaultRecordSet::serialize_yaml(&[record]).is_err());
    }

    #[test]
    fn empty_content_requires_genesis() -> VaultResult<()> {
        assert!(VaultContent::from("invalid").requires_genesis(VaultGenesisIntent::ForceFresh)?);
        assert!(
            VaultContent::from("invalid")
                .requires_genesis(VaultGenesisIntent::DetectExisting)
                .is_err()
        );
        assert!(
            VaultContent::from("").requires_genesis(crate::VaultGenesisIntent::DetectExisting)?
        );
        assert!(
            VaultContent::from("  ").requires_genesis(crate::VaultGenesisIntent::DetectExisting)?
        );
        Ok(())
    }

    #[test]
    fn genesis_yaml_reports_ready_for_enrolled_device() -> VaultResult<()> {
        let (keys, identity, yaml) = test_support::simple_genesis_projection()?;
        assert!(
            !VaultContent::from(&yaml)
                .requires_genesis(crate::VaultGenesisIntent::DetectExisting)?
        );
        assert_eq!(
            VaultContent::from(&yaml).access_status(&identity)?,
            VaultAccessStatus::Ready
        );
        let loaded = VaultContent::from(&yaml).load(&identity)?;
        assert_eq!(loaded.secrets_key, keys.secrets_key);
        assert!(loaded.database.list().is_empty());
        assert!(loaded.meta.auth.len() + loaded.meta.members.len() >= 2);
        Ok(())
    }

    #[test]
    fn sentinel_yaml_rejects_full_device_key_envelopes_before_write() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let identity = AppKey::generate();
        let records = vec![identity.auth_record(&keys.secrets_key, &keys.members_key)?];
        let architecture = VaultArchitecture {
            device_mode: DeviceMode::Standard,
            vault_type: VaultType::Sentinel,
            replication_type: ReplicationType::Personal,
            sentinel: SentinelConfiguration::Enabled(SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            }),
        };
        let store_id = StoreId::generate()?;
        let error = VaultRecordSet::serialize_yaml_with_name_architecture(
            &records,
            VaultStoreIdentityRef::Assigned(store_id.as_str()),
            VaultNameRef::Unnamed,
            VaultVersionWrite::Initial,
            &architecture,
        )
        .err()
        .ok_or_else(|| anyhow::anyhow!("vault connect test should reject invalid input"))?;

        assert!(matches!(
            error,
            VaultFormatError::Validation(VaultRecordValidationError::Policy(
                ValidationError::SentinelVaultHasFullKeyEnvelopes
            ))
        ));
        let pending = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 0.into(),
            },
        );
        let projection = VaultRecordSet::from([].as_slice()).write_yaml_with_name_architecture(
            VaultStoreIdentityRef::Assigned(store_id.as_str()),
            VaultNameRef::Unnamed,
            VaultVersionWrite::Initial,
            &pending,
        )?;
        assert!(
            VaultContent::from(&projection).load(&identity).is_err(),
            "sentinel vault must reject ordinary single-device unlock even before shares exist"
        );
        Ok(())
    }
}
