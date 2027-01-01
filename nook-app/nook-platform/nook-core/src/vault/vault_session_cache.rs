//! Restore vault encryption keys from the projection-cache YAML.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::vault_format::{DeviceRecords, ProjectionRead};
use crate::{AppKey, StoreId, VaultFormatDocument, VaultKeys, VaultResult};

/// The vault a session reads, which decides the projection caches that may
/// unlock it.
#[derive(Debug, Clone, Copy)]
pub enum ProjectionCacheScope<'a> {
    /// The session reads this vault: only its own cache unlocks it, never
    /// the cache of another vault this browser holds.
    Vault(&'a StoreId),
    /// The session has no vault yet: the cache brings the vault it opens.
    Unselected,
}

/// Borrowed projection-cache YAML awaiting a key hydration action.
#[derive(derive_more::From)]
pub struct VaultProjectionCache<'a> {
    document: VaultFormatDocument<'a>,
}

impl<'a> From<&'a str> for VaultProjectionCache<'a> {
    fn from(yaml: &'a str) -> Self {
        Self {
            document: yaml.into(),
        }
    }
}

/// Cache scope and device eligibility were checked on these exact records.
pub struct BoundProjectionCache(DeviceRecords);

impl VaultProjectionCache<'_> {
    /// Reject empty, unrelated and Sentinel caches before accepting a key.
    pub fn bind(self, scope: ProjectionCacheScope<'_>) -> VaultResult<BoundProjectionCache> {
        let purpose = match scope {
            ProjectionCacheScope::Vault(_) => ProjectionRead::StoreId,
            ProjectionCacheScope::Unselected => ProjectionRead::Architecture,
        };
        let projection = self.document.inspect(purpose)?;
        projection.bind_cache(scope).map(BoundProjectionCache)
    }
}

impl BoundProjectionCache {
    pub fn unlock(self, identity: &AppKey) -> VaultResult<VaultKeys> {
        Ok(self.0.open(identity)?.into())
    }
}

#[cfg(test)]
mod tests {
    use crate::{CreateSentinelRootShareRecordsRequest, SentinelShareEnvelope};
    use crate::{
        MultiDeviceError, VaultError, VaultNameRef, VaultStoreIdentityRef, VaultVersionWrite,
    };

    use super::*;
    use crate::test_support;
    use crate::{SessionError, VaultStoreIdentity};

    /// A session that reads one vault takes keys only from that vault's
    /// cache. Another vault's cache, though this device can open it, fails
    /// closed; a session with no vault yet takes the cache's own vault.
    #[test]
    fn a_cache_unlocks_only_the_vault_it_belongs_to() -> anyhow::Result<()> {
        let (keys, identity, yaml) = test_support::simple_genesis_projection()?;
        let cached = match VaultFormatDocument::from(&yaml).store_id()? {
            VaultStoreIdentity::Assigned(store_id) => StoreId::parse(&store_id)?,
            VaultStoreIdentity::Unassigned => anyhow::bail!("the fixture names its vault"),
        };
        let own = VaultProjectionCache::from(&yaml)
            .bind(ProjectionCacheScope::Vault(&cached))?
            .unlock(&identity)?;
        let matching = own == keys;
        assert!(matching);

        let other = StoreId::generate()?;
        let refused = VaultProjectionCache::from(&yaml)
            .bind(ProjectionCacheScope::Vault(&other))
            .err()
            .ok_or_else(|| anyhow::anyhow!("another vault's cache must not unlock this one"))?;
        assert!(matches!(
            refused,
            VaultError::Session(SessionError::ProjectionCacheOfAnotherVault)
        ));

        let unselected = VaultProjectionCache::from(&yaml)
            .bind(ProjectionCacheScope::Unselected)?
            .unlock(&identity)?;
        assert!(matches!(
            VaultProjectionCache::from("").bind(ProjectionCacheScope::Unselected),
            Err(VaultError::Session(SessionError::EmptyProjectionCache))
        ));
        let same_keys = unselected == own;
        assert!(same_keys);
        assert!(matches!(
            VaultProjectionCache::from(" ").bind(ProjectionCacheScope::Vault(&other)),
            Err(VaultError::Session(SessionError::EmptyProjectionCache))
        ));
        Ok(())
    }

    #[test]
    fn hydrate_fails_closed_for_sentinel_projection_yaml() -> anyhow::Result<()> {
        use crate::{
            DeviceMode, SentinelPolicy, StoreId, VaultArchitecture, VaultRecordSet, VaultType,
        };

        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let (_, shares) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
                participants: &[first.clone(), second.clone()],
                threshold: 2.into(),
            },
        )?;
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );
        assert_eq!(architecture.vault_type, VaultType::Sentinel);
        let store_id = StoreId::generate()?;
        let yaml = VaultRecordSet::serialize_yaml_with_name_architecture(
            &shares,
            VaultStoreIdentityRef::Assigned(store_id.as_str()),
            VaultNameRef::Unnamed,
            VaultVersionWrite::Initial,
            &architecture,
        )?;

        let err = VaultProjectionCache::from(&yaml)
            .bind(ProjectionCacheScope::Unselected)
            .err()
            .ok_or_else(|| {
                anyhow::anyhow!("vault session cache test should reject invalid input")
            })?;
        assert!(
            matches!(
                err,
                VaultError::MultiDevice(MultiDeviceError::SentinelCeremonyRequired)
            ),
            "expected SentinelCeremonyRequired, got {err:?}"
        );
        Ok(())
    }
}
