//! Admission of the published vault modes and the independently stored records.
//! The two wire fields never travel separately beyond the policy boundary.

use super::{SentinelConfiguration, SentinelPolicy, VaultArchitecture, VaultType};
use crate::errors::ValidationResult;
use crate::{AppId, SentinelShareEnvelope, StoredSecretRecord, ValidationError, VaultMetaRecord};
use std::collections::BTreeSet;

/// A checked policy says which type of record may hold the vault keys.
/// It does not prove that any participant possesses those keys.
pub(super) enum VaultKeyPolicy {
    Simple,
    Sentinel(CheckedSentinelPolicy),
}

pub(super) struct CheckedSentinelPolicy(SentinelPolicy);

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
                let policy = architecture.sentinel.policy()?;
                policy.validate()?;
                Ok(Self::Sentinel(CheckedSentinelPolicy(policy)))
            }
        }
    }
}

/// Pending genesis can be stored, but cannot authorize a secret write.
pub(super) enum ShareIssuance {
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
    type Error = ValidationError;

    fn try_from(records: &[StoredSecretRecord]) -> ValidationResult<Self> {
        let mut inventory = Self {
            envelopes: DeviceEnvelopes::Absent,
            shares: Vec::new(),
        };
        let mut devices = BTreeSet::<AppId>::new();
        let mut indexes = BTreeSet::new();
        for record in records {
            let classified = record
                .classify()
                .map_err(|_| ValidationError::InvalidSentinelShareSet)?;
            match classified {
                VaultMetaRecord::Auth(..) => inventory.envelopes = DeviceEnvelopes::Present,
                VaultMetaRecord::SentinelShare(device, share)
                    if devices.insert(device.clone()) && indexes.insert(share.share_index) =>
                {
                    inventory.shares.push(share);
                }
                VaultMetaRecord::SentinelShare(..) => {
                    return Err(ValidationError::InvalidSentinelShareSet);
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
    pub(super) fn is_ready(&self) -> bool {
        self.0.ready_participants == self.0.required_participants
    }

    fn admit(&self, inventory: &KeyInventory) -> ValidationResult<ShareIssuance> {
        let Self(policy) = self;
        match inventory.envelopes {
            DeviceEnvelopes::Present => {
                return Err(ValidationError::SentinelVaultHasFullKeyEnvelopes);
            }
            DeviceEnvelopes::Absent => {}
        }
        match inventory.shares.as_slice() {
            [] if policy.ready_participants.is_zero() => Ok(ShareIssuance::Pending),
            [] => Err(ValidationError::InvalidSentinelShareSet),
            shares
                if policy
                    .required_participants
                    .matches_share_count(shares.len().into())
                    && policy.ready_participants == policy.required_participants
                    && shares.iter().all(|share| {
                        share.threshold == policy.threshold
                            && share.required_participants == policy.required_participants
                            && share.share_index.belongs_to(policy.required_participants)
                    }) =>
            {
                Ok(ShareIssuance::Complete)
            }
            [_, ..] => Err(ValidationError::InvalidSentinelShareSet),
        }
    }
}

pub(super) enum RecordProtection {
    Device,
    Sentinel(ShareIssuance),
}

impl VaultKeyPolicy {
    pub(super) fn admit(
        self,
        records: &[StoredSecretRecord],
    ) -> ValidationResult<RecordProtection> {
        let inventory = KeyInventory::try_from(records)?;
        match self {
            Self::Simple => match inventory.shares.as_slice() {
                [] => Ok(RecordProtection::Device),
                [_, ..] => Err(ValidationError::SimpleVaultHasSentinelShares),
            },
            Self::Sentinel(policy) => policy.admit(&inventory).map(RecordProtection::Sentinel),
        }
    }
}
