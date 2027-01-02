//! Admission of the published vault modes and the independently stored records.
//! The two wire fields never travel separately beyond the policy boundary.

use super::{SentinelConfiguration, SentinelPolicy, VaultArchitecture, VaultType};
use crate::errors::ValidationResult;
use crate::{
    AppId, SentinelShareEnvelope, StoredSecretRecord, ValidationError, VaultMetaRecord,
    VaultRecordValidationError,
};
use std::collections::BTreeSet;

/// A checked policy says which type of record may hold the vault keys.
/// It does not prove that any participant possesses those keys.
enum VaultKeyPolicy {
    Simple,
    Sentinel(CheckedSentinelPolicy),
}

enum CheckedSentinelPolicy {
    Collecting(SentinelPolicy),
    Ready(SentinelPolicy),
}

impl TryFrom<SentinelPolicy> for CheckedSentinelPolicy {
    type Error = ValidationError;

    fn try_from(policy: SentinelPolicy) -> ValidationResult<Self> {
        policy.validate()?;
        Ok(match policy {
            policy if policy.ready_participants == policy.required_participants => {
                Self::Ready(policy)
            }
            policy => Self::Collecting(policy),
        })
    }
}

impl TryFrom<&VaultArchitecture> for VaultKeyPolicy {
    type Error = ValidationError;

    fn try_from(architecture: &VaultArchitecture) -> ValidationResult<Self> {
        match architecture.vault_type {
            VaultType::Simple => match architecture.sentinel {
                SentinelConfiguration::Disabled => Ok(Self::Simple),
                SentinelConfiguration::Enabled(_) => {
                    Err(ValidationError::SimpleVaultHasSentinelPolicy)
                }
            },
            VaultType::Sentinel => {
                CheckedSentinelPolicy::try_from(SentinelPolicy::try_from(architecture.sentinel)?)
                    .map(Self::Sentinel)
            }
        }
    }
}

/// Pending genesis can be stored, but cannot authorize a secret write.
enum ShareIssuance {
    Pending,
    Complete,
}

enum DeviceEnvelopes {
    Absent,
    Present,
}

struct KeyInventory {
    envelopes: DeviceEnvelopes,
    shares: Vec<SentinelShareEnvelope>,
}

impl TryFrom<&[StoredSecretRecord]> for KeyInventory {
    type Error = VaultRecordValidationError;

    fn try_from(records: &[StoredSecretRecord]) -> Result<Self, Self::Error> {
        let mut inventory = Self {
            envelopes: DeviceEnvelopes::Absent,
            shares: Vec::new(),
        };
        let mut devices = BTreeSet::<AppId>::new();
        let mut indexes = BTreeSet::new();
        for record in records {
            let classified =
                VaultMetaRecord::try_from(record).map_err(VaultRecordValidationError::ShareSet)?;
            match classified {
                VaultMetaRecord::Auth(..) => inventory.envelopes = DeviceEnvelopes::Present,
                VaultMetaRecord::SentinelShare(device, share)
                    if devices.insert(device.clone()) && indexes.insert(share.share_index) =>
                {
                    inventory.shares.push(share);
                }
                VaultMetaRecord::SentinelShare(..) => {
                    return Err(ValidationError::InvalidSentinelShareSet.into());
                }
                VaultMetaRecord::Secret(..)
                | VaultMetaRecord::Member(..)
                | VaultMetaRecord::Join(..) => {}
            }
        }
        Ok(inventory)
    }
}

impl CheckedSentinelPolicy {
    fn admit(self, inventory: &KeyInventory) -> ValidationResult<ShareIssuance> {
        match inventory.envelopes {
            DeviceEnvelopes::Present => {
                return Err(ValidationError::SentinelVaultHasFullKeyEnvelopes);
            }
            DeviceEnvelopes::Absent => {}
        }
        match (self, inventory.shares.as_slice()) {
            (Self::Collecting(policy), []) if policy.ready_participants.is_zero() => {
                Ok(ShareIssuance::Pending)
            }
            (Self::Ready(policy), shares @ [_, ..])
                if policy
                    .required_participants
                    .matches_share_count(shares.len().into())
                    && shares.iter().all(|share| {
                        share.threshold == policy.threshold
                            && share.required_participants == policy.required_participants
                            && share.share_index.belongs_to(policy.required_participants)
                    }) =>
            {
                Ok(ShareIssuance::Complete)
            }
            (Self::Collecting(_) | Self::Ready(_), _) => {
                Err(ValidationError::InvalidSentinelShareSet)
            }
        }
    }
}

enum RecordProtection {
    Device,
    Sentinel(ShareIssuance),
}

impl VaultKeyPolicy {
    fn admit(
        self,
        records: &[StoredSecretRecord],
    ) -> Result<RecordProtection, VaultRecordValidationError> {
        let inventory = KeyInventory::try_from(records)?;
        match self {
            Self::Simple => match inventory.shares.as_slice() {
                [] => Ok(RecordProtection::Device),
                [_, ..] => Err(ValidationError::SimpleVaultHasSentinelShares.into()),
            },
            Self::Sentinel(policy) => policy
                .admit(&inventory)
                .map(RecordProtection::Sentinel)
                .map_err(Into::into),
        }
    }
}

impl VaultArchitecture {
    pub fn validate(&self) -> ValidationResult<()> {
        VaultKeyPolicy::try_from(self).map(drop)
    }

    /// A pending Sentinel projection contains no shares. Issued shares form one
    /// complete set under the validated policy and exclude full-key envelopes.
    pub fn validate_records(
        &self,
        records: &[StoredSecretRecord],
    ) -> Result<(), VaultRecordValidationError> {
        VaultKeyPolicy::try_from(self)?.admit(records).map(drop)
    }

    #[must_use]
    pub fn can_create_secret(&self) -> bool {
        matches!(
            VaultKeyPolicy::try_from(self),
            Ok(VaultKeyPolicy::Simple | VaultKeyPolicy::Sentinel(CheckedSentinelPolicy::Ready(_)))
        )
    }

    #[must_use]
    pub fn can_create_secret_with_records(&self, records: &[StoredSecretRecord]) -> bool {
        match VaultKeyPolicy::try_from(self) {
            Ok(VaultKeyPolicy::Simple) => true,
            Ok(policy @ VaultKeyPolicy::Sentinel(_)) => matches!(
                policy.admit(records),
                Ok(RecordProtection::Sentinel(ShareIssuance::Complete))
            ),
            Err(_) => false,
        }
    }

    #[must_use]
    pub fn is_sentinel_ready(&self) -> bool {
        matches!(
            VaultKeyPolicy::try_from(self),
            Ok(VaultKeyPolicy::Sentinel(CheckedSentinelPolicy::Ready(_)))
        )
    }
}
