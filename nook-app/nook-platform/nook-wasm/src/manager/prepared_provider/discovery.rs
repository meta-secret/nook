//! Native feeds survive re-preparation, never authorization or a lock.
//! A fresh observation is required for every pull and publication.
mod restore;
use super::S3Pull;
use super::checkpoint::CheckpointAction;
use super::cloud::{NativeInventories, NativeScope};
use super::{PreparedGoogleDrive, PreparedRemote, ProviderCacheRef, RemoteProvider};
use crate::NookError;
use crate::storage::CheckpointDevice;
use crate::storage::checked_event_write::CheckedEventWrite;
use crate::storage::drive_events::{DriveDiscovery, DriveEventStore, DriveProbe, DrivePublication};
use crate::storage::event_store::{EventStore, RemoteEventStore};
use crate::storage::github_events::{
    GitHubDiscovery, GitHubDiscoveryRequest, GitHubListing, GitHubPublication, GitHubRepository,
};
use crate::storage::icloud::{
    ICloudDiscovery, ICloudDiscoveryRequest, ICloudListing, ICloudLocation, ICloudPublication,
};
use crate::storage::remote_event::RemoteEventRead;
use crate::storage::s3::{S3Discovery, S3EventStore, S3Storage, SegmentCache};
use nook_core::AppKey;
use nook_core::{
    EventId, EventLogLocation, PlacedNamespace, ProviderSecretText, Sha256Hex, VaultPlacement,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

#[derive(Default)]
pub(in crate::manager) struct ProviderInventories {
    pub(in crate::manager) s3: super::wake::S3Wakes,
    logs: BTreeMap<EventLogLocation, LogInventories>,
    native: NativeInventories,
}

impl ProviderInventories {
    pub(in crate::manager) fn invalidate(&mut self, location: &EventLogLocation) {
        self.logs.remove(location);
    }
}

#[derive(Default)]
struct LogInventories {
    sessions: BTreeMap<ProviderCacheRef, restore::LiveSession>,
    feeds: BTreeMap<ProviderCacheRef, AuthorizedScope>,
}

#[derive(Clone, PartialEq, Eq)]
struct InventoryGeneration(Sha256Hex);

impl From<&ProviderSecretText> for InventoryGeneration {
    fn from(token: &ProviderSecretText) -> Self {
        Self(Sha256Hex::from_bytes(token.expose().as_bytes()))
    }
}

impl TryFrom<&RemoteProvider> for InventoryGeneration {
    type Error = NookError;

    fn try_from(provider: &RemoteProvider) -> Result<Self, Self::Error> {
        match provider {
            RemoteProvider::Github(github) => Ok(Self::from(&github.token)),
            RemoteProvider::GoogleDrive(drive) => Ok(Self::from(&drive.token)),
            RemoteProvider::ICloud(icloud) => Ok(Self::from(&icloud.token)),
            RemoteProvider::S3(_) => Err(NookError::CloudInventoryConflict),
        }
    }
}

// Each provider key has one authenticated cursor. Replacing the credential
// discards that cursor. Reading or checkpointing never creates a fresh one.
struct AuthorizedScope {
    generation: InventoryGeneration,
    cursor: InventoryCursor,
}

enum InventoryCursor {
    Github(GitHubDiscovery),
    Drive(DriveDiscovery),
    ICloud(ICloudDiscovery),
}

impl TryFrom<&RemoteProvider> for InventoryCursor {
    type Error = NookError;

    fn try_from(provider: &RemoteProvider) -> Result<Self, Self::Error> {
        match provider {
            RemoteProvider::Github(_) => Ok(Self::Github(GitHubDiscovery::default())),
            RemoteProvider::GoogleDrive(_) => Ok(Self::Drive(DriveDiscovery::default())),
            RemoteProvider::ICloud(_) => Ok(Self::ICloud(ICloudDiscovery::default())),
            RemoteProvider::S3(_) => Err(NookError::CloudInventoryConflict),
        }
    }
}

impl LogInventories {
    fn scoped(&mut self, remote: &PreparedRemote) -> Result<&mut InventoryCursor, NookError> {
        let generation = InventoryGeneration::try_from(&remote.provider)?;
        let scope = match self.feeds.entry(remote.cache_ref()) {
            Entry::Occupied(entry) => {
                let scope = entry.into_mut();
                if scope.generation != generation {
                    *scope = AuthorizedScope {
                        generation,
                        cursor: InventoryCursor::try_from(&remote.provider)?,
                    };
                }
                scope
            }
            Entry::Vacant(entry) => entry.insert(AuthorizedScope {
                generation,
                cursor: InventoryCursor::try_from(&remote.provider)?,
            }),
        };
        Ok(&mut scope.cursor)
    }

    fn current(&self, remote: &PreparedRemote) -> Result<&InventoryCursor, NookError> {
        let generation = InventoryGeneration::try_from(&remote.provider)?;
        self.feeds
            .get(&remote.cache_ref())
            .filter(|entry| entry.generation == generation)
            .map(|entry| &entry.cursor)
            .ok_or(NookError::CloudInventoryConflict)
    }
}

pub(in crate::manager) struct PullDiscovery<'a> {
    pub(in crate::manager) device: CheckpointDevice,
    pub(in crate::manager) location: &'a EventLogLocation,
    pub(in crate::manager) inventories: &'a mut ProviderInventories,
}

pub(in crate::manager) struct InventoryRead<'a> {
    pub(in crate::manager) inventories: &'a ProviderInventories,
    pub(in crate::manager) placed: &'a PlacedNamespace,
    pub(in crate::manager) id: &'a EventId,
}

impl PreparedGoogleDrive {
    async fn discover_at(
        &self,
        placement: &VaultPlacement,
        discovery: &mut DriveDiscovery,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let VaultPlacement::Filed(placed) = placement else {
            return Ok(BTreeSet::new());
        };
        let store = DriveEventStore {
            token: &self.token,
            parent: self.namespace_folder(placed).await?,
            location: placed.location(),
        };
        store
            .discover_with_probe(
                discovery,
                DriveProbe::Mounted {
                    root: &self.root,
                    placed,
                },
            )
            .await
    }
}

impl PreparedRemote {
    pub(in crate::manager) async fn read_observed(
        &self,
        request: InventoryRead<'_>,
    ) -> Result<RemoteEventRead, NookError> {
        let store = self.event_store(request.placed).await?;
        if let (RemoteProvider::Github(_), RemoteEventStore::Github(pinned)) =
            (&self.provider, &store)
        {
            let log = request
                .inventories
                .logs
                .get(request.placed.location())
                .ok_or(NookError::CloudInventoryConflict)?;
            let InventoryCursor::Github(cursor) = log.current(self)? else {
                return Err(NookError::CloudInventoryConflict);
            };
            return cursor.read(pinned, request.id).await;
        }
        store.read(request.id).await
    }

    pub(in crate::manager) fn forget_placement(&self, location: &EventLogLocation) {
        if let EventLogLocation::Vault(store_id) = location {
            self.placements.borrow_mut().remove(store_id);
        }
        if let RemoteProvider::GoogleDrive(drive) = &self.provider {
            drive
                .folders
                .borrow_mut()
                .retain(|placed, _| placed.location() != location);
        }
    }

    pub(in crate::manager) async fn discover_event_ids(
        &self,
        mut request: PullDiscovery<'_>,
    ) -> Result<BTreeSet<EventId>, NookError> {
        self.begin_discovery(&mut request).await?;
        let location = request.location;
        let inventories = request.inventories;
        self.forget_placement(location);
        if let RemoteProvider::S3(s3) = &self.provider {
            return self
                .discover_s3(
                    &s3.connection,
                    PullDiscovery {
                        device: CheckpointDevice::Unavailable,
                        location,
                        inventories,
                    },
                )
                .await;
        }
        let log = inventories.logs.entry(location.clone()).or_default();
        let (placement, ids) = match (&self.provider, log.scoped(self)?) {
            (RemoteProvider::Github(github), InventoryCursor::Github(discovery)) => {
                let listing: GitHubListing =
                    GitHubRepository::prepared(&github.token, github.repository.as_str())
                        .discover(GitHubDiscoveryRequest {
                            location,
                            discovery,
                        })
                        .await?;
                (listing.placement, listing.ids)
            }
            (RemoteProvider::ICloud(icloud), InventoryCursor::ICloud(discovery)) => {
                let listing: ICloudListing = ICloudLocation {
                    token: &icloud.token,
                    share: Cow::Borrowed(&icloud.share),
                }
                .discover(ICloudDiscoveryRequest {
                    location,
                    discovery,
                })
                .await?;
                (listing.placement, listing.ids)
            }
            (RemoteProvider::GoogleDrive(drive), InventoryCursor::Drive(discovery)) => {
                let placement = self.placement(location).await?;
                let ids = drive.discover_at(&placement, discovery).await?;
                (placement, ids)
            }
            _ => return Err(NookError::CloudInventoryConflict),
        };
        let target = self.floor_ref()?;
        let state = inventories.native.log(&target, location);
        match placement {
            VaultPlacement::Filed(placed) => {
                self.remember(&placed);
                state
                    .observe(
                        NativeScope {
                            target: &target,
                            placed: &placed,
                        },
                        &ids,
                    )
                    .await
            }
            VaultPlacement::Unfiled => {
                state.unfiled(&target, location).await?;
                Ok(BTreeSet::new())
            }
        }
    }

    async fn discover_s3(
        &self,
        connection: &nook_core::S3Connection,
        request: PullDiscovery<'_>,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let location = request.location;
        let inventories = request.inventories;
        let provider = self.cache_ref();
        let inventory = inventories.s3.inventory(provider.clone(), location);
        let storage = S3Storage { connection };
        // The authenticated claim may be consumed once by this operation's
        // publication. Never carry it forward to a subsequent discovery.
        let placement = match location {
            EventLogLocation::Keyring(_) => self.placement(location).await?,
            EventLogLocation::Vault(id) => {
                S3Discovery::vault_placement(inventory, &storage, id).await?
            }
        };
        let VaultPlacement::Filed(placed) = placement else {
            if let EventLogLocation::Vault(id) = location {
                SegmentCache::require_unfiled(connection, id).await?;
            }
            return Ok(BTreeSet::new());
        };
        self.remember(&placed);
        let store = S3EventStore {
            storage,
            placed: &placed,
        };
        let ids = store.discover_event_ids(inventory).await?;
        if matches!(location, EventLogLocation::Vault(_)) {
            inventories.s3.pending = S3Pull::Observed { provider, placed };
        }
        Ok(ids)
    }
}

pub(in crate::manager) struct CloudPublication<'a> {
    pub(in crate::manager) device: &'a AppKey,
    pub(in crate::manager) placed: &'a PlacedNamespace,
    pub(in crate::manager) events: &'a [CheckedEventWrite<'a>],
    pub(in crate::manager) approved: &'a BTreeSet<EventId>,
    pub(in crate::manager) remote: &'a PreparedRemote,
}

impl ProviderInventories {
    pub(in crate::manager) async fn admit_native(
        &mut self,
        request: NativeAdmission<'_>,
    ) -> Result<(), NookError> {
        let NativeAdmission {
            remote,
            device,
            placed,
            ids,
        } = request;
        let target = remote.floor_ref()?;
        let action = match &device {
            CheckpointDevice::Unavailable => CheckpointAction::FloorOnly,
            CheckpointDevice::Unlocked(device) => {
                let log = self
                    .logs
                    .get(placed.location())
                    .ok_or(NookError::CloudInventoryConflict)?;
                CheckpointAction::Record {
                    device,
                    feed: log.feed(remote)?,
                }
            }
        };
        self.native
            .log(&target, placed.location())
            .admit(
                NativeScope {
                    target: &target,
                    placed,
                },
                ids,
                action,
            )
            .await
    }

    pub(in crate::manager) fn retire(&mut self, target: String, location: &EventLogLocation) {
        self.native.retire(target, location);
        self.invalidate(location);
    }

    pub(in crate::manager) async fn publish_native(
        &mut self,
        request: CloudPublication<'_>,
    ) -> Result<(), NookError> {
        let CloudPublication {
            device,
            remote,
            placed,
            approved,
            events,
        } = request;
        let target = remote.floor_ref()?;
        let slot = self.native.log(&target, placed.location());
        let batch = events
            .iter()
            .map(|event| event.event_id().clone())
            .collect::<BTreeSet<_>>();
        let next = slot
            .prepare(
                NativeScope {
                    target: &target,
                    placed,
                },
                approved,
                &batch,
            )
            .await?;
        let log = self
            .logs
            .get_mut(placed.location())
            .ok_or(NookError::CloudInventoryConflict)?;
        let store = remote.event_store(placed).await?;
        let confirmed = match (log.scoped(remote)?, store) {
            (InventoryCursor::Github(discovery), RemoteEventStore::Github(store)) => {
                store
                    .publish_events(GitHubPublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?
            }
            (InventoryCursor::Drive(discovery), RemoteEventStore::GoogleDrive(store)) => {
                store
                    .publish_events(DrivePublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?
            }
            (InventoryCursor::ICloud(discovery), RemoteEventStore::ICloud(store)) => {
                store
                    .publish_events(ICloudPublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?
            }
            _ => return Err(NookError::CloudInventoryConflict),
        };
        slot.published(
            confirmed.reconcile(next)?,
            CheckpointAction::Record {
                device,
                feed: log.feed(remote)?,
            },
        )
        .await
    }
}
pub(in crate::manager) struct NativeAdmission<'a> {
    pub(in crate::manager) remote: &'a PreparedRemote,
    pub(in crate::manager) device: CheckpointDevice,
    pub(in crate::manager) placed: &'a PlacedNamespace,
    pub(in crate::manager) ids: &'a BTreeSet<EventId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn alternating_targets_retain_inventories_until_the_credential_changes() -> anyhow::Result<()> {
        use super::super::PreparedProvider;
        let PreparedProvider::Remote(first) =
            PreparedProvider::github_fixture("first-token", "owner/repo")?
        else {
            anyhow::bail!("GitHub is remote");
        };
        let PreparedProvider::Remote(second) =
            PreparedProvider::drive_fixture("drive-token", "folder")?
        else {
            anyhow::bail!("Drive is remote");
        };
        let PreparedProvider::Remote(replacement) =
            PreparedProvider::github_fixture("second-token", "owner/repo")?
        else {
            anyhow::bail!("GitHub is remote");
        };
        let mut inventories = LogInventories::default();
        assert!(matches!(
            inventories.scoped(&first)?,
            InventoryCursor::Github(GitHubDiscovery::Cold)
        ));
        assert!(matches!(
            inventories.scoped(&second)?,
            InventoryCursor::Drive(_)
        ));
        assert!(matches!(
            inventories.feed(&first)?,
            super::super::checkpoint::Feed::Github(..)
        ));
        assert!(matches!(
            inventories.feed(&replacement),
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(matches!(
            inventories.scoped(&replacement)?,
            InventoryCursor::Github(GitHubDiscovery::Cold)
        ));
        assert!(matches!(
            inventories.current(&first),
            Err(NookError::CloudInventoryConflict)
        ));
        assert!(matches!(
            inventories.current(&second)?,
            InventoryCursor::Drive(_)
        ));
        Ok(())
    }
}
