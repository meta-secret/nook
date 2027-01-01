#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    AuthProvidersSnapshot, ManagerStoreScopeRef, ProviderId, ProviderSyncCheckpoint,
    ProviderSyncRevision, ProviderSyncRevisionRef, ProviderSyncedVaultVersion, ProviderVaultScope,
    StorageProvider, StoreId, VaultFormatError, VaultSyncError, VaultSyncSnapshot, VaultVersion,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Retain the provider's published timestamp text, including historical values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct ProviderSyncTimestamp(String);

impl From<&str> for ProviderSyncTimestamp {
    fn from(timestamp: &str) -> Self {
        Self(timestamp.to_owned())
    }
}

pub struct ProviderSyncMetadata<'a> {
    pub provider_id: ProviderId,
    pub vault: VaultSyncSnapshot,
    pub revision: ProviderSyncRevisionRef<'a>,
    pub manager_store_id: ManagerStoreScopeRef<'a>,
    pub synced_at: ProviderSyncTimestamp,
}

impl AuthProvidersSnapshot {
    /// Advance only the matching provider after projection admission.
    pub fn update_sync_metadata(
        mut self,
        update: &ProviderSyncMetadata<'_>,
    ) -> Result<Self, VaultSyncError> {
        if let (VaultSyncSnapshot::Stored(blob), ManagerStoreScopeRef::Store(manager)) =
            (&update.vault, update.manager_store_id)
        {
            match manager.trim() {
                "" => {}
                id => {
                    let store = StoreId::try_from(id.to_owned()).map_err(VaultFormatError::from)?;
                    blob.require_store(&store)?;
                }
            }
        }
        self.providers = self
            .providers
            .into_iter()
            .map(|provider| match ProviderId::from(provider.id.clone()) {
                id if id == update.provider_id => provider.record_sync(update),
                _ => provider,
            })
            .collect();
        Ok(self)
    }
}

impl StorageProvider {
    #[must_use]
    fn record_sync(mut self, update: &ProviderSyncMetadata<'_>) -> Self {
        self.sync_checkpoint = self.sync_checkpoint.record(update);
        if let ManagerStoreScopeRef::Store(store_id) = update.manager_store_id {
            match store_id.trim() {
                "" => {}
                id => self.store_id = ProviderVaultScope::StoreId(id.to_owned()),
            }
        }
        self
    }
}

impl ProviderSyncCheckpoint {
    #[must_use]
    fn record(self, update: &ProviderSyncMetadata<'_>) -> Self {
        let version = match &update.vault {
            VaultSyncSnapshot::Empty => ProviderSyncedVaultVersion::Unknown,
            VaultSyncSnapshot::Stored(blob) => VaultVersion::from(blob).into(),
        };
        let version = match &self {
            Self::Synced {
                version: previous, ..
            } if version == ProviderSyncedVaultVersion::Unknown => *previous,
            Self::NeverSynced | Self::Synced { .. } => version,
        };
        let revision = match update.revision {
            ProviderSyncRevisionRef::Revision(value) if !value.trim().is_empty() => {
                ProviderSyncRevision::Revision(value.trim().to_owned())
            }
            ProviderSyncRevisionRef::Unreported | ProviderSyncRevisionRef::Revision(_) => {
                match self {
                    Self::Synced { revision, .. } => revision,
                    Self::NeverSynced => ProviderSyncRevision::Unknown,
                }
            }
        };
        Self::Synced {
            version,
            synced_at: update.synced_at.clone(),
            revision,
            common_content_hash: update.vault.content_hash().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StoredProvider, test_support::SampleVault};

    impl ProviderSyncMetadata<'static> {
        fn completed(vault: VaultSyncSnapshot) -> Self {
            Self {
                provider_id: ProviderId::from("github"),
                vault,
                revision: ProviderSyncRevisionRef::Unreported,
                manager_store_id: ManagerStoreScopeRef::Store(" store_AAAAAAAAAAA "),
                synced_at: ProviderSyncTimestamp::from("2026-07-17T12:00:00Z"),
            }
        }
    }

    #[test]
    fn manager_must_match_an_assigned_projection_before_rebinding() -> anyhow::Result<()> {
        let snapshot = AuthProvidersSnapshot {
            providers: vec![StorageProvider::fixture(
                "github",
                StoredProvider::github_fixture()?,
            )],
            ..AuthProvidersSnapshot::default()
        };
        let mut update =
            ProviderSyncMetadata::completed(SampleVault::OtherStore.snapshot(7.into())?);
        assert!(matches!(
            snapshot.clone().update_sync_metadata(&update),
            Err(VaultSyncError::StoreIdMismatch { local_store, remote_store })
                if local_store == StoreId::parse("store_AAAAAAAAAAA")?
                    && remote_store == StoreId::parse("store_BBBBBBBBBBB")?
        ));
        update.manager_store_id = ManagerStoreScopeRef::Store("invalid");
        assert!(matches!(
            snapshot.clone().update_sync_metadata(&update),
            Err(VaultSyncError::VaultFormat(VaultFormatError::Validation(_)))
        ));
        for scope in [
            ManagerStoreScopeRef::Unscoped,
            ManagerStoreScopeRef::Store("   "),
        ] {
            update.manager_store_id = scope;
            let updated = snapshot.clone().update_sync_metadata(&update)?;
            let [provider] = updated.providers.as_slice() else {
                anyhow::bail!("expected one provider row");
            };
            assert_eq!(provider.store_id, ProviderVaultScope::Unscoped);
        }
        update.manager_store_id = ManagerStoreScopeRef::Store(" store_BBBBBBBBBBB ");
        let updated = snapshot.update_sync_metadata(&update)?;
        let [provider] = updated.providers.as_slice() else {
            anyhow::bail!("expected one provider row");
        };
        assert_eq!(
            provider.store_id,
            ProviderVaultScope::StoreId("store_BBBBBBBBBBB".to_owned())
        );
        Ok(())
    }

    #[test]
    fn absence_preserves_the_reported_version_and_revision() -> anyhow::Result<()> {
        let mut provider = StorageProvider::fixture("github", StoredProvider::github_fixture()?);
        provider.sync_checkpoint = ProviderSyncCheckpoint::Synced {
            version: ProviderSyncedVaultVersion::Version(9.into()),
            synced_at: ProviderSyncTimestamp::from("2026-07-16T12:00:00Z"),
            revision: ProviderSyncRevision::Revision("old-revision".to_owned()),
            common_content_hash: SampleVault::Local.snapshot(9.into())?.content_hash().into(),
        };
        let untouched = StorageProvider::fixture("other", StoredProvider::github_fixture()?);
        let snapshot = AuthProvidersSnapshot {
            providers: vec![provider, untouched.clone()],
            ..AuthProvidersSnapshot::default()
        };
        let update = ProviderSyncMetadata::completed(VaultSyncSnapshot::Empty);
        let updated = snapshot.update_sync_metadata(&update)?;
        let [provider, other] = updated.providers.as_slice() else {
            anyhow::bail!("expected both provider rows")
        };
        assert_eq!(
            provider.sync_checkpoint,
            ProviderSyncCheckpoint::Synced {
                version: ProviderSyncedVaultVersion::Version(9.into()),
                synced_at: ProviderSyncTimestamp::from("2026-07-17T12:00:00Z"),
                revision: ProviderSyncRevision::Revision("old-revision".to_owned()),
                common_content_hash: VaultSyncSnapshot::Empty.content_hash().into(),
            }
        );
        assert_eq!(
            provider.store_id,
            ProviderVaultScope::StoreId("store_AAAAAAAAAAA".to_owned())
        );
        assert_eq!(other, &untouched);
        Ok(())
    }

    #[test]
    fn absence_does_not_invent_a_first_version_or_revision() {
        let update = ProviderSyncMetadata::completed(VaultSyncSnapshot::Empty);
        let checkpoint = ProviderSyncCheckpoint::NeverSynced.record(&update);
        assert_eq!(
            checkpoint,
            ProviderSyncCheckpoint::Synced {
                version: ProviderSyncedVaultVersion::Unknown,
                synced_at: update.synced_at,
                revision: ProviderSyncRevision::Unknown,
                common_content_hash: update.vault.content_hash().into(),
            }
        );
    }

    #[test]
    fn admitted_snapshot_updates_the_version_and_published_checkpoint() -> anyhow::Result<()> {
        let blob = SampleVault::Local.snapshot(7.into())?;
        let mut update = ProviderSyncMetadata::completed(blob);
        update.revision = ProviderSyncRevisionRef::Revision(" rev-2 ");
        let checkpoint = ProviderSyncCheckpoint::NeverSynced.record(&update);
        assert_eq!(
            checkpoint,
            ProviderSyncCheckpoint::Synced {
                version: ProviderSyncedVaultVersion::Version(7.into()),
                synced_at: update.synced_at,
                revision: ProviderSyncRevision::Revision("rev-2".to_owned()),
                common_content_hash: update.vault.content_hash().into(),
            }
        );
        assert_eq!(
            serde_json::from_slice::<ProviderSyncCheckpoint>(&serde_json::to_vec(&checkpoint)?)?,
            checkpoint
        );
        Ok(())
    }
}
