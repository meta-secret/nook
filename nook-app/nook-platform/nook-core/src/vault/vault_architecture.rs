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
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use wasm_bindgen::prelude::wasm_bindgen;

mod application;
mod device_mode;
mod provider_replication;

pub use application::{UnknownVaultConnectIntent, VaultApplication, VaultConnectIntent};
pub use device_mode::{DeviceMode, DeviceModeV2, DeviceModeVersions};
pub use provider_replication::{
    ProviderJoinerIdentity, ProviderReplicationCapability, ReplicationSupport,
    SharedJoinerIdentityKind, SharedReplication,
};

#[wasm_bindgen(js_name = VaultType)]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize, strum::IntoStaticStr,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum VaultTypeV2 {
    /// Existing per-device full vault-key envelope model.
    #[default]
    Simple,
    /// Threshold-share vault access; one device alone is insufficient.
    Sentinel,
}

impl Versioned for VaultTypeV2 {
    type Family = VaultTypeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub type VaultType = Current<VaultTypeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum VaultTypeVersions {
    V2(VaultTypeV2),
}

impl From<VaultTypeV2> for VaultTypeVersions {
    fn from(value: VaultTypeV2) -> Self {
        Self::V2(value)
    }
}

impl VersionFamily for VaultTypeVersions {
    type Current = VaultTypeV2;
    const ID: ObjectId = ObjectId::VaultType;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(value) = self;
        value
    }
}

impl TryFrom<&str> for VaultTypeV2 {
    type Error = ValidationError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "simple" => Ok(Self::Simple),
            "sentinel" => Ok(Self::Sentinel),
            other => Err(ValidationError::UnknownVaultType {
                vault_type: other.to_owned(),
            }),
        }
    }
}

impl TryFrom<String> for VaultTypeV2 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_from(value.as_str())
    }
}

#[wasm_bindgen(js_name = ReplicationType)]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize, strum::IntoStaticStr,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum ReplicationTypeV2 {
    /// Same owner / highly trusted devices may reuse sync-provider credentials.
    #[default]
    Personal,
    /// Joiners use their own provider account and require a provider grant.
    Shared,
}

impl Versioned for ReplicationTypeV2 {
    type Family = ReplicationTypeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub type ReplicationType = Current<ReplicationTypeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum ReplicationTypeVersions {
    V2(ReplicationTypeV2),
}

impl From<ReplicationTypeV2> for ReplicationTypeVersions {
    fn from(value: ReplicationTypeV2) -> Self {
        Self::V2(value)
    }
}

impl VersionFamily for ReplicationTypeVersions {
    type Current = ReplicationTypeV2;
    const ID: ObjectId = ObjectId::ReplicationType;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(value) = self;
        value
    }
}

impl TryFrom<String> for ReplicationTypeV2 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_from(value.as_str())
    }
}

impl TryFrom<&str> for ReplicationTypeV2 {
    type Error = ValidationError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "personal" => Ok(Self::Personal),
            "shared" => Ok(Self::Shared),
            other => Err(ValidationError::UnknownReplicationType {
                replication_type: other.to_owned(),
            }),
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingType {
    /// Send vault access plus allowed same-owner provider credentials.
    PersonalCredentialTransfer,
    /// Collect joiner provider identity, then grant shared provider storage.
    SharedProviderGrant,
}

impl From<ReplicationType> for OnboardingType {
    fn from(replication: ReplicationType) -> Self {
        match replication {
            ReplicationType::Personal => Self::PersonalCredentialTransfer,
            ReplicationType::Shared => Self::SharedProviderGrant,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum SentinelConfigurationVersions {
    V1(SentinelConfigurationV1),
}

impl From<SentinelConfigurationV1> for SentinelConfigurationVersions {
    fn from(value: SentinelConfigurationV1) -> Self {
        Self::V1(value)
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

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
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
}

impl TryFrom<SentinelConfigurationV1> for SentinelPolicy {
    type Error = ValidationError;

    fn try_from(configuration: SentinelConfigurationV1) -> Result<Self, Self::Error> {
        match configuration {
            SentinelConfigurationV1::Enabled(policy) => Ok(policy),
            SentinelConfigurationV1::Disabled => Err(ValidationError::InvalidSentinelPolicy),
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
    pub device_mode: DeviceModeV2,
    pub vault_type: VaultTypeV2,
    /// New vault genesis does not select or derive behavior from replication;
    /// providers are configured after creation.
    pub replication_type: ReplicationTypeV2,
    /// Sentinel quorum policy.
    pub sentinel: SentinelConfigurationV1,
}

#[derive(Deserialize)]
struct VaultArchitectureWire {
    device_mode: DeviceModeV2,
    vault_type: VaultTypeV2,
    replication_type: ReplicationTypeV2,
    sentinel: SentinelConfigurationV1,
}

impl TryFrom<VaultArchitectureWire> for VaultArchitecture {
    type Error = ValidationError;
    fn try_from(wire: VaultArchitectureWire) -> Result<Self, Self::Error> {
        let architecture = Self {
            device_mode: DeviceModeVersions::V2(wire.device_mode).curr(),
            vault_type: VaultTypeVersions::V2(wire.vault_type).curr(),
            replication_type: ReplicationTypeVersions::V2(wire.replication_type).curr(),
            sentinel: SentinelConfigurationVersions::V1(wire.sentinel).curr(),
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
                let policy = SentinelPolicy::try_from(self.sentinel)?;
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
                    return if SentinelPolicy::try_from(self.sentinel)?
                        .ready_participants
                        .is_zero()
                    {
                        Ok(())
                    } else {
                        Err(ValidationError::InvalidSentinelShareSet)
                    };
                }

                let policy = SentinelPolicy::try_from(self.sentinel)?;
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
    use crate::{AppKey, SecretId, StoredRecordPayload};
    use crate::{
        CreateSentinelRootShareRecordsRequest, RecordTypeDeclarationV1, SentinelShareEnvelope,
    };

    use std::slice;

    use super::*;

    #[test]
    fn empty_architecture_modes_cannot_select_security_defaults() {
        assert!(DeviceMode::try_from("").is_err());
        assert!(VaultType::try_from("").is_err());
        assert!(ReplicationType::try_from("").is_err());
    }

    #[test]
    fn architecture_requires_explicit_modes_and_sentinel_state() -> anyhow::Result<()> {
        let architecture = VaultArchitecture::simple_personal(DeviceMode::Standard);
        let encoded = serde_json::to_value(&architecture)?;
        for field in ["device_mode", "vault_type", "replication_type", "sentinel"] {
            let mut missing = encoded.clone();
            let Some(fields) = missing.as_object_mut() else {
                anyhow::bail!("architecture should be an object");
            };
            fields.remove(field);
            assert!(serde_json::from_value::<VaultArchitecture>(missing).is_err());
        }
        let decoded: VaultArchitecture = serde_json::from_value(encoded)?;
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
            OnboardingType::from(architecture.replication_type),
            OnboardingType::PersonalCredentialTransfer
        );
        architecture.validate()?;
        Ok(())
    }

    #[test]
    fn onboarding_type_is_derived_from_replication_type() {
        let personal = VaultArchitecture::simple_personal(DeviceMode::Standard);
        assert_eq!(
            OnboardingType::from(personal.replication_type),
            OnboardingType::PersonalCredentialTransfer
        );

        let shared = VaultArchitecture {
            replication_type: ReplicationType::Shared,
            ..VaultArchitecture::default()
        };
        assert_eq!(
            OnboardingType::from(shared.replication_type),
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
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let (_, shares) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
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
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );
        let (keys, shares) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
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
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let (_, shares) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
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
