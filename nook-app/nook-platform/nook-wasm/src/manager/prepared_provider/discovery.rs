//! Pull inventories survive provider re-preparation, never authorization or a lock.
//! Write and repair paths keep using the provider's authoritative listing.
use super::S3Pull;
use super::{PreparedRemote, ProviderCacheRef, RemoteProvider};
use crate::NookError;
use crate::storage::drive_events::{DriveDiscovery, DriveEventStore};
use crate::storage::github_events::{
    GitHubDiscovery, GitHubDiscoveryRequest, GitHubListing, GitHubRepository,
};
use crate::storage::icloud::{
    ICloudDiscovery, ICloudDiscoveryRequest, ICloudListing, ICloudLocation,
};
use crate::storage::s3::{S3Discovery, S3EventStore, S3Storage, SegmentCache};
use nook_core::{EventId, EventLogLocation, ProviderSecretText, Sha256Hex, VaultPlacement};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(in crate::manager) struct ProviderInventories {
    pub(in crate::manager) s3: super::wake::S3Wakes,
    logs: BTreeMap<EventLogLocation, LogInventories>,
}

impl ProviderInventories {
    pub(in crate::manager) fn invalidate(&mut self, location: &EventLogLocation) {
        self.logs.remove(location);
    }
}

#[derive(Default)]
struct LogInventories {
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
    pub(in crate::manager) location: &'a EventLogLocation,
    pub(in crate::manager) inventories: &'a mut ProviderInventories,
}

impl PreparedRemote {
    pub(in crate::manager) async fn discover_event_ids(
        &self,
        request: PullDiscovery<'_>,
    ) -> Result<BTreeSet<EventId>, NookError> {
        let PullDiscovery {
            location,
            inventories,
        } = request;
        let provider = self.cache_ref();
        let log = inventories.logs.entry(location.clone()).or_default();
        // Drop any older placement before looking up this vault. A missing or
        // moved namespace must not leave subsequent reads aimed at the old one.
        if let EventLogLocation::Vault(store_id) = location {
            self.placements.borrow_mut().remove(store_id);
        }
        let (placement, ids) = match &self.provider {
            RemoteProvider::Github(github) => {
                let discovery = InventoryRequest {
                    inventories: &mut log.github,
                    provider,
                    token: &github.token,
                }
                .scoped();
                let listing: GitHubListing =
                    GitHubRepository::prepared(&github.token, github.repository.as_str())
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
                let VaultPlacement::Filed(placed) = self.placement(location).await? else {
                    return Ok(BTreeSet::new());
                };
                drive.folders.borrow_mut().remove(&placed);
                let store = DriveEventStore {
                    token: &drive.token,
                    parent: drive.namespace_folder(&placed).await?,
                    location: placed.location(),
                };
                let discovery = InventoryRequest {
                    inventories: &mut log.drive,
                    provider,
                    token: &drive.token,
                }
                .scoped();
                return store.discover_event_ids(discovery).await;
            }
            RemoteProvider::S3(s3) => {
                let inventory = inventories.s3.inventory(provider.clone(), location);
                let storage = S3Storage {
                    connection: &s3.connection,
                };
                // The authenticated claim may be consumed once by this operation's
                // publication. Never carry it forward to a subsequent discovery.
                let placement = match location {
                    EventLogLocation::Identity(_) => self.placement(location).await?,
                    EventLogLocation::Vault(id) => {
                        S3Discovery::vault_placement(inventory, &storage, id).await?
                    }
                };
                let VaultPlacement::Filed(placed) = placement else {
                    if let EventLogLocation::Vault(id) = location {
                        SegmentCache::require_unfiled(&s3.connection, id).await?;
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
                return Ok(ids);
            }
        };
        match placement {
            VaultPlacement::Filed(placed) => self.remember(&placed),
            VaultPlacement::Unfiled => return Ok(BTreeSet::new()),
        }
        Ok(ids)
    }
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
        let first = ProviderCacheRef::fixture("first");
        let second = ProviderCacheRef::fixture("second");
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
