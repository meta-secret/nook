//! The projection has already passed structural and record admission. Only the
//! device branch can open envelopes. Only the Sentinel branch can use shares.
use super::{Projection, VaultFormatError, VaultName, VaultStoreIdentity};
use crate::{
    AppKey, MultiDeviceError, OpenedSentinelShare, ProjectionCacheScope, SentinelKeyReconstruction,
    SessionError, StoreId, StoredSecretRecord, VaultContentMetadata, VaultKeys, VaultMetaState,
    VaultRecordView, VaultResult, VaultType,
};
use nook_auth2::SentinelThresholdError;

impl TryFrom<Projection> for VaultContentMetadata {
    type Error = VaultFormatError;

    fn try_from(projection: Projection) -> Result<Self, Self::Error> {
        let Projection::Stored(vault) = projection else {
            return Err(VaultFormatError::YamlMissingSections);
        };
        let VaultStoreIdentity::Assigned(store_id) = vault.store_id else {
            return Err(VaultFormatError::YamlMissingSections);
        };
        let vault_name = match vault.name {
            VaultName::Named(name) => name,
            VaultName::Unnamed => VaultStoreIdentity::default_name_for_store_id(&store_id),
        };
        Ok(Self {
            store_id,
            vault_name,
            version: vault.vault_version,
            architecture: vault.architecture,
        })
    }
}

pub(in crate::vault) struct DeviceRecords {
    records: Vec<StoredSecretRecord>,
}

pub(in crate::vault) struct SentinelRecords {
    records: Vec<StoredSecretRecord>,
}

impl TryFrom<Projection> for DeviceRecords {
    type Error = MultiDeviceError;

    fn try_from(projection: Projection) -> Result<Self, Self::Error> {
        match projection {
            // The empty-vault path reports the device's missing auth envelope.
            Projection::Empty => Ok(Self {
                records: Vec::new(),
            }),
            Projection::Stored(vault) => match vault.architecture.vault_type {
                VaultType::Simple => Ok(Self {
                    records: vault.records,
                }),
                VaultType::Sentinel => Err(MultiDeviceError::SentinelCeremonyRequired),
            },
        }
    }
}

impl Projection {
    pub(in crate::vault) fn bind_cache(
        self,
        scope: ProjectionCacheScope<'_>,
    ) -> VaultResult<DeviceRecords> {
        let Self::Stored(vault) = &self else {
            return Err(SessionError::EmptyProjectionCache.into());
        };
        match (scope, &vault.store_id) {
            (ProjectionCacheScope::Unselected, _) => {}
            (ProjectionCacheScope::Vault(expected), VaultStoreIdentity::Assigned(cached))
                if StoreId::parse(cached)? == *expected => {}
            (ProjectionCacheScope::Vault(_), _) => {
                return Err(SessionError::ProjectionCacheOfAnotherVault.into());
            }
        }
        Ok(DeviceRecords::try_from(self)?)
    }
}

impl TryFrom<Projection> for SentinelRecords {
    type Error = MultiDeviceError;

    fn try_from(projection: Projection) -> Result<Self, Self::Error> {
        match projection {
            Projection::Empty => Err(MultiDeviceError::InvalidSentinelThreshold(
                SentinelThresholdError::Policy,
            )),
            Projection::Stored(vault) => match vault.architecture.vault_type {
                VaultType::Simple => Err(MultiDeviceError::InvalidSentinelThreshold(
                    SentinelThresholdError::Policy,
                )),
                VaultType::Sentinel => Ok(Self {
                    records: vault.records,
                }),
            },
        }
    }
}

/// Bound keys and the exact records from which they were resolved.
pub(in crate::vault) struct ResolvedRecords {
    records: Vec<StoredSecretRecord>,
    keys: VaultKeys,
}

impl DeviceRecords {
    pub(in crate::vault) fn open(self, identity: &AppKey) -> VaultResult<ResolvedRecords> {
        let envelopes = VaultRecordView::from(self.records.as_slice()).auth_envelopes(identity)?;
        let keys = VaultKeys {
            secrets_key: identity.decrypt_envelope(&envelopes.secrets_key)?,
            members_key: identity.decrypt_envelope(&envelopes.members_key)?,
        };
        Ok(ResolvedRecords {
            records: self.records,
            keys,
        })
    }
}

impl SentinelRecords {
    pub(in crate::vault) fn reconstruct(
        self,
        identities: &[AppKey],
    ) -> VaultResult<ResolvedRecords> {
        let keys =
            SentinelKeyReconstruction::from_identities(&self.records, identities).reconstruct()?;
        Ok(ResolvedRecords {
            records: self.records,
            keys,
        })
    }

    pub(in crate::vault) fn combine(
        self,
        shares: &[OpenedSentinelShare],
    ) -> VaultResult<ResolvedRecords> {
        let keys = SentinelKeyReconstruction::from_opened(&self.records, shares).reconstruct()?;
        Ok(ResolvedRecords {
            records: self.records,
            keys,
        })
    }
}

impl From<ResolvedRecords> for VaultKeys {
    fn from(resolved: ResolvedRecords) -> Self {
        resolved.keys
    }
}

impl ResolvedRecords {
    pub(in crate::vault) fn meta(&self) -> VaultResult<VaultMetaState> {
        Ok(VaultMetaState::try_from(self.records.as_slice())?)
    }
}
