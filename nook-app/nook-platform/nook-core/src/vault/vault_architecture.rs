#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Rust-owned vault architecture mode taxonomy and compatibility matrix.
//!
//! The grouped model deliberately keeps local device protection, vault key
//! access, sync-provider replication trust, onboarding ceremony, and provider
//! capability as separate concerns. UI and WASM callers should ask this module
//! for decisions instead of re-encoding the matrix in TypeScript.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{ValidationError, ValidationResult};
use crate::{StoredSecretRecord, VaultMetaRecord};
use nook_app_common::{
    Current, MigrationError, NestedPayload, ObjectId, ObjectVersion, ReadNested, VersionFamily,
    Versioned, VersionedObject,
};
use serde::de::SeqAccess;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use wasm_bindgen::prelude::wasm_bindgen;

mod application;
mod device_mode;
mod provider_replication;

pub use application::{VaultApplication, VaultConnectIntent};
pub use device_mode::{DeviceMode, DeviceModeV1, DeviceModeVersions};
pub use provider_replication::{
    ProviderJoinerIdentity, ProviderReplicationCapability, ReplicationSupport,
    SharedJoinerIdentityKind, SharedReplication,
};

#[wasm_bindgen(js_name = VaultType)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize)]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum VaultTypeV1 {
    /// Existing per-device full vault-key envelope model.
    #[default]
    Simple,
    /// Threshold-share vault access; one device alone is insufficient.
    Sentinel,
}

impl Versioned for VaultTypeV1 {
    type Family = VaultTypeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type VaultType = Current<VaultTypeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum VaultTypeVersions {
    V1(VaultTypeV1),
}

impl From<VaultTypeV1> for VaultTypeVersions {
    fn from(value: VaultTypeV1) -> Self {
        Self::V1(value)
    }
}

impl ReadNested for VaultTypeVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        payload.read().map(Self::V1)
    }
}

impl VersionFamily for VaultTypeVersions {
    type Current = VaultTypeV1;
    const ID: ObjectId = ObjectId::VaultType;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

impl VaultTypeV1 {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Sentinel => "sentinel",
        }
    }

    pub fn parse(value: &str) -> ValidationResult<Self> {
        match value {
            "" | "simple" => Ok(Self::Simple),
            "sentinel" => Ok(Self::Sentinel),
            other => Err(ValidationError::UnknownVaultType {
                vault_type: other.to_owned(),
            }),
        }
    }
}

impl TryFrom<String> for VaultTypeV1 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

#[wasm_bindgen(js_name = ReplicationType)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize)]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum ReplicationTypeV1 {
    /// Same owner / highly trusted devices may reuse sync-provider credentials.
    #[default]
    Personal,
    /// Joiners use their own provider account and require a provider grant.
    Shared,
}

impl Versioned for ReplicationTypeV1 {
    type Family = ReplicationTypeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type ReplicationType = Current<ReplicationTypeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ReplicationTypeVersions {
    V1(ReplicationTypeV1),
}

impl From<ReplicationTypeV1> for ReplicationTypeVersions {
    fn from(value: ReplicationTypeV1) -> Self {
        Self::V1(value)
    }
}

impl ReadNested for ReplicationTypeVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        payload.read().map(Self::V1)
    }
}

impl VersionFamily for ReplicationTypeVersions {
    type Current = ReplicationTypeV1;
    const ID: ObjectId = ObjectId::ReplicationType;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

impl TryFrom<String> for ReplicationTypeV1 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl ReplicationTypeV1 {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Shared => "shared",
        }
    }

    pub fn parse(value: &str) -> ValidationResult<Self> {
        match value {
            "" | "personal" => Ok(Self::Personal),
            "shared" => Ok(Self::Shared),
            other => Err(ValidationError::UnknownReplicationType {
                replication_type: other.to_owned(),
            }),
        }
    }

    #[must_use]
    #[allow(clippy::trivially_copy_pass_by_ref)] // serde skip_serializing_if requires &T.
    fn is_default(&self) -> bool {
        *self == Self::Personal
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingType {
    /// Send vault access plus allowed same-owner provider credentials.
    PersonalCredentialTransfer,
    /// Collect joiner provider identity, then grant shared provider storage.
    SharedProviderGrant,
}

impl OnboardingType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PersonalCredentialTransfer => "personal-credential-transfer",
            Self::SharedProviderGrant => "shared-provider-grant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SentinelPolicy {
    pub threshold: crate::SentinelThreshold,
    pub required_participants: crate::SentinelParticipantCount,
    pub ready_participants: crate::SentinelParticipantCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "state", content = "policy", rename_all = "snake_case")]
pub enum SentinelConfigurationV1 {
    #[default]
    Disabled,
    Enabled(SentinelPolicy),
}

impl Versioned for SentinelConfigurationV1 {
    type Family = SentinelConfigurationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type SentinelConfiguration = Current<SentinelConfigurationVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum SentinelConfigurationVersions {
    V1(SentinelConfigurationV1),
}

impl From<SentinelConfigurationV1> for SentinelConfigurationVersions {
    fn from(value: SentinelConfigurationV1) -> Self {
        Self::V1(value)
    }
}

impl ReadNested for SentinelConfigurationVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        payload.read().map(Self::V1)
    }
}

impl VersionFamily for SentinelConfigurationVersions {
    type Current = SentinelConfigurationV1;
    const ID: ObjectId = ObjectId::SentinelConfiguration;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

impl SentinelConfigurationV1 {
    #[must_use]
    pub fn policy_or_default(self) -> SentinelPolicy {
        match self {
            Self::Disabled => SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 0.into(),
            },
            Self::Enabled(policy) => policy,
        }
    }

    pub fn policy(self) -> ValidationResult<SentinelPolicy> {
        match self {
            Self::Enabled(policy) => Ok(policy),
            Self::Disabled => Err(ValidationError::InvalidSentinelPolicy),
        }
    }
}

impl Default for SentinelPolicy {
    fn default() -> Self {
        Self {
            threshold: 2.into(),
            required_participants: 3.into(),
            ready_participants: 0.into(),
        }
    }
}

impl SentinelPolicy {
    #[must_use]
    pub fn is_ready(self) -> bool {
        self.threshold.is_valid_for(self.required_participants)
            && self
                .ready_participants
                .has_reached(self.required_participants)
    }

    pub fn validate(self) -> ValidationResult<()> {
        if !self.threshold.is_valid_for(self.required_participants)
            || !self.required_participants.is_supported_quorum()
            || !self
                .ready_participants
                .fits_within(self.required_participants)
        {
            return Err(ValidationError::InvalidSentinelPolicy);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "VaultArchitectureWire")]
#[serde(rename_all = "snake_case")]
pub struct VaultArchitecture {
    #[serde(default)]
    pub device_mode: DeviceModeV1,
    #[serde(default)]
    pub vault_type: VaultTypeV1,
    /// New vault genesis does not select or derive behavior from replication;
    /// providers are configured after creation.
    #[serde(default, skip_serializing_if = "ReplicationType::is_default")]
    pub replication_type: ReplicationTypeV1,
    /// Sentinel quorum policy.
    #[serde(default)]
    pub sentinel: SentinelConfigurationV1,
}

#[derive(Deserialize)]
struct VaultArchitectureWire {
    #[serde(default)]
    device_mode: DeviceModeV1,
    #[serde(default)]
    vault_type: VaultTypeV1,
    #[serde(default)]
    replication_type: ReplicationTypeV1,
    #[serde(default)]
    sentinel: SentinelConfigurationV1,
}

#[derive(Debug, thiserror::Error)]
enum ArchitectureReadError {
    #[error(transparent)]
    Migration(#[from] MigrationError),
    #[error(transparent)]
    Validation(#[from] ValidationError),
}

impl TryFrom<VaultArchitectureWire> for VaultArchitecture {
    type Error = ArchitectureReadError;
    fn try_from(wire: VaultArchitectureWire) -> Result<Self, Self::Error> {
        let architecture = Self {
            device_mode: DeviceModeVersions::V1(wire.device_mode).curr()?,
            vault_type: VaultTypeVersions::V1(wire.vault_type).curr()?,
            replication_type: ReplicationTypeVersions::V1(wire.replication_type).curr()?,
            sentinel: SentinelConfigurationVersions::V1(wire.sentinel).curr()?,
        };
        architecture.validate()?;
        Ok(architecture)
    }
}

impl Default for VaultArchitecture {
    fn default() -> Self {
        Self {
            device_mode: DeviceMode::Standard,
            vault_type: VaultType::Simple,
            replication_type: ReplicationType::Personal,
            sentinel: SentinelConfiguration::Disabled,
        }
    }
}

impl VaultArchitecture {
    /// Serde omission callback for the default architecture.
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn draft(
        device_mode: DeviceMode,
        vault_type: VaultType,
        replication_type: ReplicationType,
    ) -> ValidationResult<Self> {
        let architecture = Self {
            device_mode,
            vault_type,
            replication_type,
            sentinel: match vault_type {
                VaultType::Simple => SentinelConfiguration::Disabled,
                VaultType::Sentinel => SentinelConfiguration::Enabled(SentinelPolicy {
                    threshold: 2.into(),
                    required_participants: 2.into(),
                    ready_participants: 0.into(),
                }),
            },
        };
        architecture.validate()?;
        Ok(architecture)
    }

    #[must_use]
    pub fn simple_personal(device_mode: DeviceMode) -> Self {
        Self {
            device_mode,
            vault_type: VaultType::Simple,
            replication_type: ReplicationType::Personal,
            sentinel: SentinelConfiguration::Disabled,
        }
    }

    #[must_use]
    pub fn sentinel_personal(device_mode: DeviceMode, policy: SentinelPolicy) -> Self {
        Self {
            device_mode,
            vault_type: VaultType::Sentinel,
            replication_type: ReplicationType::Personal,
            sentinel: SentinelConfiguration::Enabled(policy),
        }
    }

    pub fn validate(&self) -> ValidationResult<()> {
        match self.vault_type {
            VaultType::Simple => {
                if !matches!(self.sentinel, SentinelConfiguration::Disabled) {
                    return Err(ValidationError::SimpleVaultHasSentinelPolicy);
                }
            }
            VaultType::Sentinel => {
                let policy = self.sentinel.policy()?;
                policy.validate()?;
            }
        }
        Ok(())
    }

    /// Validate architecture invariants that depend on persisted vault records.
    ///
    /// A sentinel vault must never carry a full per-device vault-key envelope. Once
    /// shares have been issued they form one complete, internally consistent set
    /// matching the persisted policy; partial or mixed generations fail closed.
    pub fn validate_records(&self, records: &[StoredSecretRecord]) -> ValidationResult<()> {
        self.validate()?;
        let mut share_devices = BTreeSet::new();
        let mut share_indexes = BTreeSet::new();
        let mut shares = Vec::new();
        let mut has_auth = false;

        for record in records {
            let classified = (record)
                .classify()
                .map_err(|_| ValidationError::InvalidSentinelShareSet)?;
            match classified {
                VaultMetaRecord::Auth(..) => has_auth = true,
                VaultMetaRecord::SentinelShare(device_id, share) => {
                    if !share_devices.insert(device_id) || !share_indexes.insert(share.share_index)
                    {
                        return Err(ValidationError::InvalidSentinelShareSet);
                    }
                    shares.push(share);
                }
                _ => {}
            }
        }

        match self.vault_type {
            VaultType::Simple => {
                if shares.is_empty() {
                    Ok(())
                } else {
                    Err(ValidationError::SimpleVaultHasSentinelShares)
                }
            }
            VaultType::Sentinel => {
                if has_auth {
                    return Err(ValidationError::SentinelVaultHasFullKeyEnvelopes);
                }
                if shares.is_empty() {
                    return if self.sentinel.policy()?.ready_participants.is_zero() {
                        Ok(())
                    } else {
                        Err(ValidationError::InvalidSentinelShareSet)
                    };
                }

                let policy = self.sentinel.policy()?;
                if !policy
                    .required_participants
                    .matches_share_count(shares.len().into())
                    || policy.ready_participants != policy.required_participants
                    || shares.iter().any(|share| {
                        share.threshold != policy.threshold
                            || share.required_participants != policy.required_participants
                            || !share.share_index.belongs_to(policy.required_participants)
                    })
                {
                    return Err(ValidationError::InvalidSentinelShareSet);
                }
                Ok(())
            }
        }
    }

    #[must_use]
    pub fn onboarding_type(&self) -> OnboardingType {
        match self.replication_type {
            ReplicationType::Personal => OnboardingType::PersonalCredentialTransfer,
            ReplicationType::Shared => OnboardingType::SharedProviderGrant,
        }
    }

    #[must_use]
    pub fn can_create_secret(&self) -> bool {
        match self.vault_type {
            VaultType::Simple => true,
            VaultType::Sentinel => self.sentinel.policy_or_default().is_ready(),
        }
    }

    #[must_use]
    pub fn can_create_secret_with_records(&self, records: &[StoredSecretRecord]) -> bool {
        match self.vault_type {
            VaultType::Simple => true,
            VaultType::Sentinel => {
                records.iter().any(|record| {
                    record
                        .key
                        .as_str()
                        .starts_with(crate::SENTINEL_SHARE_RECORD_PREFIX)
                }) && self.validate_records(records).is_ok()
            }
        }
    }

    #[must_use]
    pub fn is_sentinel_ready(&self) -> bool {
        self.vault_type == VaultType::Sentinel && self.sentinel.policy_or_default().is_ready()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        CreateSentinelShareRecordsRequest, RecordTypeDeclarationV1, SentinelShareEnvelope,
    };
    use crate::{DeviceIdentity, SecretId, StoredRecordPayload};

    use std::slice;

    use super::*;

    #[test]
    fn architecture_omits_default_personal_replication() -> anyhow::Result<()> {
        let architecture = VaultArchitecture::simple_personal(DeviceMode::Standard);
        let encoded = serde_json::to_value(&architecture)?;
        assert!(encoded.get("replication_type").is_none());
        let decoded: VaultArchitecture = serde_json::from_value(serde_json::json!({
            "device_mode": "standard",
            "vault_type": "simple",
            "replication_type": "personal"
        }))?;
        assert_eq!(decoded, architecture);
        Ok(())
    }

    #[test]
    fn draft_builds_the_vault_type_specific_policy() -> anyhow::Result<()> {
        let simple = VaultArchitecture::draft(
            DeviceMode::AntiHacker,
            VaultType::Simple,
            ReplicationType::Shared,
        )?;
        assert_eq!(simple.device_mode, DeviceMode::AntiHacker);
        assert_eq!(simple.replication_type, ReplicationType::Shared);
        assert_eq!(simple.sentinel, SentinelConfiguration::Disabled);

        let sentinel = VaultArchitecture::draft(
            DeviceMode::Standard,
            VaultType::Sentinel,
            ReplicationType::Personal,
        )?;
        assert_eq!(
            sentinel.sentinel,
            SentinelConfiguration::Enabled(SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 0.into(),
            })
        );
        Ok(())
    }

    #[test]
    fn sentinel_architecture_uses_only_sentinel_wire_names() -> anyhow::Result<()> {
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 0.into(),
            },
        );

        let encoded = serde_json::to_value(&architecture)?;
        assert!(encoded.get("vault_type").is_some());
        assert!(encoded.get("sentinel").is_some());

        let decoded: VaultArchitecture = serde_json::from_value(encoded)?;
        assert_eq!(decoded, architecture);
        Ok(())
    }

    #[test]
    fn defaults_match_current_vault_behavior() -> anyhow::Result<()> {
        let architecture = VaultArchitecture::default();
        assert_eq!(architecture.device_mode, DeviceMode::Standard);
        assert_eq!(architecture.vault_type, VaultType::Simple);
        assert_eq!(architecture.replication_type, ReplicationType::Personal);
        assert!(architecture.can_create_secret());
        assert_eq!(
            architecture.onboarding_type(),
            OnboardingType::PersonalCredentialTransfer
        );
        architecture.validate()?;
        Ok(())
    }

    #[test]
    fn onboarding_type_is_derived_from_replication_type() {
        let personal = VaultArchitecture::simple_personal(DeviceMode::Standard);
        assert_eq!(
            personal.onboarding_type(),
            OnboardingType::PersonalCredentialTransfer
        );

        let shared = VaultArchitecture {
            replication_type: ReplicationType::Shared,
            ..VaultArchitecture::default()
        };
        assert_eq!(
            shared.onboarding_type(),
            OnboardingType::SharedProviderGrant
        );
    }

    #[test]
    fn sentinel_requires_valid_threshold_and_all_participants_before_secret_creation()
    -> anyhow::Result<()> {
        let not_ready = VaultArchitecture::sentinel_personal(
            DeviceMode::AntiHacker,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 2.into(),
            },
        );
        not_ready.validate()?;
        assert!(!not_ready.can_create_secret());

        let ready = VaultArchitecture::sentinel_personal(
            DeviceMode::AntiHacker,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 3.into(),
            },
        );
        ready.validate()?;
        assert!(ready.can_create_secret());

        let invalid = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 1.into(),
                required_participants: 1.into(),
                ready_participants: 1.into(),
            },
        );
        assert!(invalid.validate().is_err());
        Ok(())
    }

    #[test]
    fn sentinel_secret_creation_requires_actual_share_records() -> anyhow::Result<()> {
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
        let ready = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );

        assert!(ready.can_create_secret());
        assert!(!ready.can_create_secret_with_records(&[]));
        let one_share = shares
            .get(..1)
            .unwrap_or_else(|| panic!("sentinel fixture must contain one share"));
        assert!(!ready.can_create_secret_with_records(one_share));
        assert!(ready.can_create_secret_with_records(&shares));
        Ok(())
    }

    #[test]
    fn sentinel_record_validation_rejects_full_key_envelopes_and_mixed_share_sets()
    -> anyhow::Result<()> {
        let keys = crate::VaultKeys::generate()?;
        let first = DeviceIdentity::generate()?;
        let second = DeviceIdentity::generate()?;
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );
        let shares = SentinelShareEnvelope::create_sentinel_share_records(
            CreateSentinelShareRecordsRequest {
                keys: &keys,
                participants: &[first.clone(), second.clone()],
                threshold: 2.into(),
            },
        )?;
        architecture.validate_records(&shares)?;

        let auth = first.auth_record(&keys.secrets_key, &keys.members_key)?;
        let mut shares_with_auth = shares.clone();
        shares_with_auth.push(auth);
        assert_eq!(
            architecture.validate_records(&shares_with_auth),
            Err(ValidationError::SentinelVaultHasFullKeyEnvelopes)
        );

        assert_eq!(
            architecture.validate_records(
                shares
                    .get(..1)
                    .unwrap_or_else(|| panic!("sentinel fixture must contain one share"))
            ),
            Err(ValidationError::InvalidSentinelShareSet)
        );

        let stale_readiness = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 1.into(),
            },
        );
        assert_eq!(
            stale_readiness.validate_records(&shares),
            Err(ValidationError::InvalidSentinelShareSet)
        );

        let mut duplicate_index = shares;
        let first_envelope = SentinelShareEnvelope::parse_sentinel_share_envelope(
            duplicate_index.first().map_or_else(
                || panic!("sentinel fixture must contain a first share"),
                |share| share.value.as_str(),
            ),
        )?;
        let mut second_envelope = SentinelShareEnvelope::parse_sentinel_share_envelope(
            duplicate_index.get(1).map_or_else(
                || panic!("sentinel fixture must contain a second share"),
                |share| share.value.as_str(),
            ),
        )?;
        second_envelope.share_index = first_envelope.share_index;
        let Some(second_share) = duplicate_index.get_mut(1) else {
            anyhow::bail!("sentinel fixture must contain two shares");
        };
        second_share.value =
            StoredRecordPayload::from_trusted(serde_json::to_string(&second_envelope)?);
        assert_eq!(
            architecture.validate_records(&duplicate_index),
            Err(ValidationError::InvalidSentinelShareSet)
        );
        Ok(())
    }

    #[test]
    fn simple_record_validation_rejects_sentinel_shares() -> anyhow::Result<()> {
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
        assert_eq!(
            VaultArchitecture::default().validate_records(&shares),
            Err(ValidationError::SimpleVaultHasSentinelShares)
        );
        Ok(())
    }

    #[test]
    fn malformed_sentinel_share_prefix_fails_closed_for_every_vault_type() {
        let malformed = StoredSecretRecord {
            key: SecretId::from_vault_record("sentinel_share:0123456789abcdef"),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted("not-a-share-envelope".to_owned()),
        };
        let sentinel = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 0.into(),
            },
        );

        assert_eq!(
            sentinel.validate_records(slice::from_ref(&malformed)),
            Err(ValidationError::InvalidSentinelShareSet)
        );
        assert_eq!(
            VaultArchitecture::default().validate_records(&[malformed]),
            Err(ValidationError::InvalidSentinelShareSet)
        );
    }
}

mod sentinel_projection;
pub use sentinel_projection::{
    SentinelPolicyDraft, SentinelPolicyDraftAdmission, SentinelPolicyDraftEvaluation,
};
