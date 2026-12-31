//! Keyring-scoped provider mounts: which local provider rows replicate the
//! keyring control log and each owned vault, and at which remote namespace.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{KeyringId, StoreId};
use serde::Serialize;
use tsify::Tsify;

use super::draft::Setup;
use nook_event_log::{EventLogLocation, KeyringMountTarget, KeyringProviderMount, ProviderMountId};

use crate::{
    AuthProvidersSnapshot, EnginePrecondition, LocalFolderHandleId, ProviderRows,
    ProviderSaveOutcome, StorageConnection, StorageProvider, StoredProvider,
};

/// Whether a provider row can carry a keyring's control log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringMountCapability {
    /// The row replicates the keyring log and every vault at their
    /// namespaces.
    Mountable(KeyringMountTarget),
    /// This browser's store never leaves this installation.
    LocalOnly,
}

/// Whether another device can reach a provider row to join the keyring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceJoinReach {
    /// A cloud mount every app of the keyring can reach.
    OtherDevices,
    /// The row lives on this device only.
    ThisDeviceOnly,
}

/// The full snapshot a guided invite can persist and the one cloud row
/// the following sync can reach. The ID names a local provider row.
#[derive(Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct GuidedInviteSnapshot {
    pub(super) mount_id: String,
    pub(super) snapshot: AuthProvidersSnapshot,
}

impl ProviderSaveOutcome {
    /// Resolve the first row with the saved draft's duplicate key. A
    /// retained S3 mount can have a different signing key from the draft.
    /// The next sync addresses this row by ID, so no second mount,
    /// including a folder, may share it. Browser rows never replicate.
    pub fn into_invite(self) -> Result<GuidedInviteSnapshot, EnginePrecondition> {
        let Self::Saved { snapshot, draft } = self else {
            return Err(EnginePrecondition::ProviderRequired);
        };
        let Setup::Mount(mount) = Setup::from(*draft) else {
            return Err(EnginePrecondition::ProviderRequired);
        };
        let key = StoredProvider::from(mount).target_key();
        let selected = snapshot
            .providers
            .iter()
            .find(|row| row.target_key() == key)
            .ok_or(EnginePrecondition::ProviderRequired)?;
        let mount_id = match selected.device_join_reach() {
            DeviceJoinReach::OtherDevices if !selected.id.trim().is_empty() => selected.id.clone(),
            DeviceJoinReach::ThisDeviceOnly | DeviceJoinReach::OtherDevices => {
                return Err(EnginePrecondition::ProviderRequired);
            }
        };
        let mut destinations = snapshot.providers.iter().filter(|row| {
            row.id == mount_id
                && matches!(
                    row.keyring_mount_capability(),
                    KeyringMountCapability::Mountable(_)
                )
        });
        match destinations.nth(1) {
            Some(_) => Err(EnginePrecondition::ProviderRequired),
            None => Ok(GuidedInviteSnapshot { mount_id, snapshot }),
        }
    }
}

/// Where a row keeps one vault's events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderVaultPlacement {
    /// The vault's namespace on the row's mount.
    Mounted(EventLogLocation),
    /// This browser's own store holds the vault.
    ThisBrowser,
}

/// Where a vault the keyring granted is read when it opens through a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringVaultReach {
    /// The manager opens the vault through the row's connection.
    Connection(StorageConnection),
    /// A local folder is a copy of a browser's store, not a connection: a
    /// browser that holds none of the vault reads its records from the
    /// folder this handle reopens.
    FolderRecords(LocalFolderHandleId),
}

/// The first row that replicates a vault, if a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderRowLookup<'a> {
    Found(&'a StorageProvider),
    NotFound,
}

/// One provider row and the namespace one event log uses there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderReplicationTarget {
    pub provider: StorageProvider,
    pub location: EventLogLocation,
}

impl StorageProvider {
    /// Credential-free mount target of this row.
    #[must_use]
    pub fn keyring_mount_capability(&self) -> KeyringMountCapability {
        self.provider.keyring_mount_capability()
    }

    /// A joining app reads the keyring log through a mount it can reach, so
    /// only cloud mounts carry joins. A local folder is chosen per
    /// installation.
    #[must_use]
    pub fn device_join_reach(&self) -> DeviceJoinReach {
        match self.keyring_mount_capability() {
            KeyringMountCapability::Mountable(KeyringMountTarget::LocalFolder { .. })
            | KeyringMountCapability::LocalOnly => DeviceJoinReach::ThisDeviceOnly,
            KeyringMountCapability::Mountable(
                KeyringMountTarget::Github { .. }
                | KeyringMountTarget::GoogleDrive { .. }
                | KeyringMountTarget::ICloud { .. }
                | KeyringMountTarget::S3(_),
            ) => DeviceJoinReach::OtherDevices,
        }
    }

    /// How a vault the keyring granted opens through this row.
    #[must_use]
    pub fn keyring_vault_reach(&self) -> KeyringVaultReach {
        match &self.provider {
            StoredProvider::LocalFolder(folder) => {
                KeyringVaultReach::FolderRecords(folder.handle_id.clone())
            }
            StoredProvider::Local {}
            | StoredProvider::Github(_)
            | StoredProvider::OauthFile(_)
            | StoredProvider::S3(_) => KeyringVaultReach::Connection(self.storage_connection()),
        }
    }

    /// Where this row stores one vault's events.
    #[must_use]
    pub fn vault_placement(&self, store_id: &StoreId) -> ProviderVaultPlacement {
        match self.keyring_mount_capability() {
            KeyringMountCapability::Mountable(_) => {
                ProviderVaultPlacement::Mounted(EventLogLocation::Vault(store_id.clone()))
            }
            KeyringMountCapability::LocalOnly => ProviderVaultPlacement::ThisBrowser,
        }
    }
}

impl ProviderRows<'_> {
    /// Rows that replicate one vault, each with the namespace it uses there.
    #[must_use]
    pub fn vault_replication(&self, store_id: &StoreId) -> Vec<ProviderReplicationTarget> {
        self.providers
            .iter()
            .filter_map(|provider| match provider.vault_placement(store_id) {
                ProviderVaultPlacement::Mounted(location) => Some(ProviderReplicationTarget {
                    provider: provider.clone(),
                    location,
                }),
                ProviderVaultPlacement::ThisBrowser => None,
            })
            .collect()
    }

    /// Rows that replicate the keyring control log: every remote mount.
    #[must_use]
    pub fn keyring_replication(&self, keyring_id: &KeyringId) -> Vec<ProviderReplicationTarget> {
        self.providers
            .iter()
            .filter(|provider| {
                matches!(
                    provider.keyring_mount_capability(),
                    KeyringMountCapability::Mountable(_)
                )
            })
            .map(|provider| ProviderReplicationTarget {
                provider: provider.clone(),
                location: EventLogLocation::Keyring(keyring_id.clone()),
            })
            .collect()
    }

    /// Mount records for rows the keyring log does not list yet. A row maps
    /// to an existing mount when their credential-free targets are equal.
    pub fn unrecorded_mounts(
        &self,
        recorded: &[KeyringProviderMount],
    ) -> nook_event_log::EventResult<Vec<KeyringProviderMount>> {
        let mut mounts: Vec<KeyringProviderMount> = Vec::new();
        for provider in self.providers {
            let KeyringMountCapability::Mountable(target) = provider.keyring_mount_capability()
            else {
                continue;
            };
            let known = recorded
                .iter()
                .chain(mounts.iter())
                .any(|mount| mount.target == target);
            if known {
                continue;
            }
            mounts.push(KeyringProviderMount {
                mount_id: ProviderMountId::generate()?,
                label: provider.label.clone(),
                target,
            });
        }
        Ok(mounts)
    }

    /// The first row that replicates one vault.
    #[must_use]
    pub fn vault_row(&self, store_id: &StoreId) -> ProviderRowLookup<'_> {
        match self.providers.iter().find(|provider| {
            matches!(
                provider.vault_placement(store_id),
                ProviderVaultPlacement::Mounted(_)
            )
        }) {
            Some(provider) => ProviderRowLookup::Found(provider),
            None => ProviderRowLookup::NotFound,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use nook_auth2::{KeyringId, StoreId};
    use nook_event_log::{EventLogLocation, KeyringMountTarget, S3MountTarget};

    use super::{
        DeviceJoinReach, KeyringMountCapability, KeyringVaultReach, ProviderRowLookup,
        ProviderVaultPlacement,
    };
    use crate::{
        LocalFolderHandleId, ProviderRows, ProviderVaultScope, S3Connection, S3ConnectionDraft,
        S3KeyPrefix, StorageConnection, StorageProvider, StoredProvider,
    };

    fn local(id: &str, store_id: &StoreId) -> StorageProvider {
        StorageProvider {
            store_id: ProviderVaultScope::StoreId(store_id.as_str().to_owned()),
            ..StorageProvider::fixture(id, StoredProvider::Local {})
        }
    }

    fn s3(id: &str, access_key_id: &str, region: &str) -> anyhow::Result<StorageProvider> {
        let mut draft = S3ConnectionDraft::fixture();
        draft.access_key_id = access_key_id.to_owned();
        draft.region = region.to_owned();
        Ok(StorageProvider::fixture(
            id,
            StoredProvider::S3(S3Connection::try_from(draft)?),
        ))
    }

    fn ids(targets: &[super::ProviderReplicationTarget]) -> Vec<(&str, EventLogLocation)> {
        targets
            .iter()
            .map(|target| (target.provider.id.as_str(), target.location.clone()))
            .collect()
    }

    #[test]
    fn only_cloud_mounts_let_another_device_join() -> anyhow::Result<()> {
        let store_id = StoreId::generate()?;
        assert_eq!(
            local("local", &store_id).device_join_reach(),
            DeviceJoinReach::ThisDeviceOnly
        );
        let folder = StorageProvider::fixture("folder", StoredProvider::local_folder_fixture()?);
        assert_eq!(folder.device_join_reach(), DeviceJoinReach::ThisDeviceOnly);
        for provider in [
            StoredProvider::github_fixture()?,
            StoredProvider::google_drive_fixture()?,
            StoredProvider::icloud_fixture()?,
            StoredProvider::s3_fixture()?,
        ] {
            assert_eq!(
                StorageProvider::fixture("cloud", provider).device_join_reach(),
                DeviceJoinReach::OtherDevices
            );
        }
        Ok(())
    }

    #[test]
    fn a_granted_vault_opens_from_a_local_folder_s_own_records() -> anyhow::Result<()> {
        let folder = StorageProvider::fixture("folder", StoredProvider::local_folder_fixture()?);
        assert_eq!(
            folder.keyring_vault_reach(),
            KeyringVaultReach::FolderRecords(LocalFolderHandleId::try_from("handle-1".to_owned())?)
        );
        let store_id = StoreId::generate()?;
        assert_eq!(
            local("local", &store_id).keyring_vault_reach(),
            KeyringVaultReach::Connection(StorageConnection::Local)
        );
        for provider in [
            StoredProvider::github_fixture()?,
            StoredProvider::google_drive_fixture()?,
            StoredProvider::icloud_fixture()?,
            StoredProvider::s3_fixture()?,
        ] {
            let row = StorageProvider::fixture("cloud", provider);
            assert_eq!(
                row.keyring_vault_reach(),
                KeyringVaultReach::Connection(row.storage_connection())
            );
        }
        Ok(())
    }

    #[test]
    fn every_remote_mount_replicates_the_keyring_and_each_vault_in_its_namespace()
    -> anyhow::Result<()> {
        let store_id = StoreId::generate()?;
        let keyring = KeyringId::generate()?;
        let this_browser = local("local", &store_id);
        let github = StorageProvider::fixture("github", StoredProvider::github_fixture()?);
        let providers = vec![this_browser.clone(), github.clone()];
        let rows = ProviderRows {
            providers: &providers,
        };
        assert_eq!(
            ids(&rows.vault_replication(&store_id)),
            vec![("github", EventLogLocation::Vault(store_id.clone()))]
        );
        assert_eq!(
            ids(&rows.keyring_replication(&keyring)),
            vec![("github", EventLogLocation::Keyring(keyring.clone()))]
        );
        assert_eq!(
            this_browser.vault_placement(&store_id),
            ProviderVaultPlacement::ThisBrowser
        );
        assert_eq!(rows.vault_row(&store_id), ProviderRowLookup::Found(&github));
        let only_local = vec![this_browser];
        assert_eq!(
            ProviderRows {
                providers: &only_local
            }
            .vault_row(&store_id),
            ProviderRowLookup::NotFound
        );
        Ok(())
    }

    #[test]
    fn an_s3_row_is_one_mount_whatever_key_or_region_reaches_it() -> anyhow::Result<()> {
        let device_a = s3("s3-a", "device-a", "us-east-1")?;
        assert_eq!(
            device_a.keyring_mount_capability(),
            KeyringMountCapability::Mountable(KeyringMountTarget::S3(S3MountTarget {
                endpoint: "http://127.0.0.1:8333".to_owned(),
                bucket: "nook-dev".to_owned(),
                key_prefix: S3KeyPrefix::parse("e2e/run-1")?,
            }))
        );
        let recorded = ProviderRows {
            providers: slice::from_ref(&device_a),
        }
        .unrecorded_mounts(&[])?;
        assert_eq!(recorded.len(), 1);
        let device_b = vec![s3("s3-b", "device-b", "eu-central-1")?];
        assert!(
            ProviderRows {
                providers: &device_b
            }
            .unrecorded_mounts(&recorded)?
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn remote_rows_become_mount_records_once() -> anyhow::Result<()> {
        let github = StorageProvider::fixture("first", StoredProvider::github_fixture()?);
        let providers = vec![
            local("local", &StoreId::generate()?),
            github.clone(),
            StorageProvider {
                id: "again".to_owned(),
                ..github
            },
            StorageProvider::fixture("drive", StoredProvider::google_drive_fixture()?),
        ];
        let rows = ProviderRows {
            providers: &providers,
        };
        let recorded = rows.unrecorded_mounts(&[])?;
        assert_eq!(
            recorded
                .iter()
                .map(|mount| &mount.target)
                .collect::<Vec<_>>(),
            vec![
                &KeyringMountTarget::Github {
                    repository: "team-vault".to_owned()
                },
                &KeyringMountTarget::GoogleDrive {
                    folder_id: "folder-1".to_owned()
                },
            ]
        );
        assert_eq!(
            recorded.first().map(|mount| mount.label.as_str()),
            Some("GitHub · team-vault")
        );
        assert!(rows.unrecorded_mounts(&recorded)?.is_empty());
        Ok(())
    }
}
