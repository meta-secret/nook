//! Native feeds survive re-preparation, never authorization or a lock.
//! A fresh observation is required for every pull and publication.
mod restore;
use super::S3Pull;
use super::checkpoint::CheckpointAction;
use super::cloud::{NativeInventories, NativeScope, ProviderFloorRef};
use super::{PreparedGoogleDrive, PreparedRemote, ProviderCacheRef, RemoteProvider};
use crate::NookError;
use crate::storage::ResumeEvidence;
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
use std::collections::{BTreeMap, BTreeSet};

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
    github: BTreeMap<ProviderCacheRef, AuthorizedScope<GitHubDiscovery>>,
    drive: BTreeMap<ProviderCacheRef, AuthorizedScope<DriveDiscovery>>,
    icloud: BTreeMap<ProviderCacheRef, AuthorizedScope<ICloudDiscovery>>,
}

struct AuthorizedScope<T> {
    generation: Sha256Hex,
    inventory: T,
}

struct InventoryRequest<'a, T> {
    inventories: &'a mut BTreeMap<ProviderCacheRef, AuthorizedScope<T>>,
    provider: ProviderCacheRef,
    token: &'a ProviderSecretText,
}

impl<'a, T: Default> InventoryRequest<'a, T> {
    fn scoped(self) -> &'a mut T {
        let generation = Sha256Hex::from_bytes(self.token.expose().as_bytes());
        let scope = self
            .inventories
            .entry(self.provider)
            .or_insert_with(|| AuthorizedScope {
                generation: generation.clone(),
                inventory: T::default(),
            });
        if scope.generation != generation {
            *scope = AuthorizedScope {
                generation,
                inventory: T::default(),
            };
        }
        &mut scope.inventory
    }
}

pub(in crate::manager) struct PullDiscovery<'a> {
    pub(in crate::manager) device: ResumeEvidence<AppKey>,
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
        if let (RemoteProvider::Github(github), RemoteEventStore::Github(pinned)) =
            (&self.provider, &store)
        {
            let generation = Sha256Hex::from_bytes(github.token.expose().as_bytes());
            let cursor = request
                .inventories
                .logs
                .get(request.placed.location())
                .and_then(|log| log.github.get(&ProviderCacheRef::from(self)))
                .filter(|entry| entry.generation == generation)
                .ok_or(NookError::CloudInventoryConflict)?;
            return cursor.inventory.read(pinned, request.id).await;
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
        let provider = ProviderCacheRef::from(self);
        let log = inventories.logs.entry(location.clone()).or_default();
        self.forget_placement(location);
        let (placement, ids) = match &self.provider {
            RemoteProvider::Github(github) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.github,
                    provider,
                    token: &github.token,
                }
                .scoped();
                let listing: GitHubListing =
                    GitHubRepository::prepared(&github.token, (&github.repository).into())
                        .discover(GitHubDiscoveryRequest {
                            location,
                            discovery,
                        })
                        .await?;
                (listing.placement, listing.ids)
            }
            RemoteProvider::ICloud(icloud) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.icloud,
                    provider,
                    token: &icloud.token,
                }
                .scoped();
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
            RemoteProvider::GoogleDrive(drive) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.drive,
                    provider,
                    token: &drive.token,
                }
                .scoped();
                let placement = self.placement(location).await?;
                let ids = drive.discover_at(&placement, discovery).await?;
                (placement, ids)
            }
            RemoteProvider::S3(s3) => {
                return self
                    .discover_s3(
                        &s3.connection,
                        PullDiscovery {
                            device: ResumeEvidence::Cold,
                            location,
                            inventories,
                        },
                    )
                    .await;
            }
        };
        let ProviderFloorRef { target } = ProviderFloorRef::try_from(self)?;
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
        let provider = ProviderCacheRef::from(self);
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
        let ProviderFloorRef { target } = ProviderFloorRef::try_from(remote)?;
        let action = match &device {
            ResumeEvidence::Cold => CheckpointAction::FloorOnly,
            ResumeEvidence::Available(device) => {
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
        let ProviderFloorRef { target } = ProviderFloorRef::try_from(remote)?;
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
        let provider = ProviderCacheRef::from(remote);
        match (&remote.provider, remote.event_store(placed).await?) {
            (RemoteProvider::Github(github), RemoteEventStore::Github(store)) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.github,
                    provider,
                    token: &github.token,
                }
                .scoped();
                store
                    .publish_events(GitHubPublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?;
            }
            (RemoteProvider::GoogleDrive(drive), RemoteEventStore::GoogleDrive(store)) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.drive,
                    provider,
                    token: &drive.token,
                }
                .scoped();
                store
                    .publish_events(DrivePublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?;
            }
            (RemoteProvider::ICloud(icloud), RemoteEventStore::ICloud(store)) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.icloud,
                    provider,
                    token: &icloud.token,
                }
                .scoped();
                store
                    .publish_events(ICloudPublication {
                        events,
                        approved,
                        discovery,
                    })
                    .await?;
            }
            _ => return Err(NookError::CloudInventoryConflict),
        }
        slot.published(
            next,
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
    pub(in crate::manager) device: ResumeEvidence<AppKey>,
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
        let mut inventories = BTreeMap::new();
        let token = ProviderSecretText::try_from("first-token".to_owned())?;
        let replacement = ProviderSecretText::try_from("second-token".to_owned())?;
        let first = ProviderCacheRef::from("first");
        let second = ProviderCacheRef::from("second");
        let state: &mut BTreeSet<ProviderCacheRef> = InventoryRequest {
            inventories: &mut inventories,
            provider: first.clone(),
            token: &token,
        }
        .scoped();
        state.insert(first.clone());
        assert!(
            InventoryRequest {
                inventories: &mut inventories,
                provider: second,
                token: &token
            }
            .scoped()
            .is_empty()
        );
        assert!(
            InventoryRequest {
                inventories: &mut inventories,
                provider: first.clone(),
                token: &token
            }
            .scoped()
            .contains(&first)
        );
        assert!(
            InventoryRequest {
                inventories: &mut inventories,
                provider: first,
                token: &replacement
            }
            .scoped()
            .is_empty()
        );
        Ok(())
    }
}
