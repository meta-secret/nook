//! A GitHub repository as the provider vault listing reads it.
//!
//! GitHub reports how many event files a namespace holds, not when they were
//! made, so each vault is observed by its event count. A keyring's log is
//! named by its path. Nothing is decrypted.

use std::future::{self, Future};

use nook_core::{EventLogNamespaceKind, KeyringId, LocalEventWrite, PlacedNamespace};

use super::{
    GitHubDiscovery, GitHubDiscoveryRequest, GitHubEventStore, GitHubPublication, GitHubRepository,
};
use crate::NookError;
use crate::storage::cloud_floor::CloudFloor;
use crate::storage::event_store::EventStore;
use crate::storage::provider_vault_listing::DirectLog;
use crate::storage::provider_vault_listing::{
    CheckedKeyringWrite, CountedVaultNamespace, ListedVault, ObservedVault, ProviderLocation,
};
use std::slice;

impl GitHubRepository<'_> {
    fn floor(&self, placed: &PlacedNamespace) -> CloudFloor {
        CloudFloor::new(
            &format!("github:{}:", self.path().to_ascii_lowercase()),
            placed,
        )
    }
    /// The store of one namespace in the repository.
    pub(crate) fn store<'b>(&'b self, placed: &'b PlacedNamespace) -> GitHubEventStore<'b> {
        GitHubEventStore {
            token: self.token,
            repo: self.path(),
            placed,
        }
    }
}

impl ProviderLocation for GitHubRepository<'_> {
    type Namespace = PlacedNamespace;
    const PROVIDER: crate::storage::checked_event_write::EventWriteProvider =
        crate::storage::checked_event_write::EventWriteProvider::GitHub;

    async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        GitHubRepository::namespaces(self, kind).await
    }

    fn placed(namespace: &PlacedNamespace) -> &PlacedNamespace {
        namespace
    }

    /// A vault, by how many event files it holds.
    async fn observation(
        &self,
        vault: ListedVault<PlacedNamespace>,
    ) -> Result<ObservedVault<'_>, NookError> {
        let event_count = self.store(&vault.namespace).event_ids().await?.len();
        Ok(CountedVaultNamespace {
            keyring: vault.namespace.keyring().clone(),
            store_id: vault.store_id,
            event_count,
        }
        .observation(async move { self.events(&vault.namespace).await }))
    }

    async fn events(&self, placed: &PlacedNamespace) -> Result<Vec<LocalEventWrite>, NookError> {
        let mut discovery = GitHubDiscovery::default();
        let listing = self
            .discover(GitHubDiscoveryRequest {
                location: placed.location(),
                discovery: &mut discovery,
            })
            .await?;
        let floor = self.floor(placed);
        floor.check(&listing.ids).await?;
        if listing.ids.is_empty() {
            return Ok(Vec::new());
        }
        let events = discovery.read_all(&self.store(placed)).await?;
        let events = DirectLog::for_storage(placed, events)?;
        let ids = DirectLog {
            placed,
            events: &events,
        }
        .validate()?;
        if ids != listing.ids {
            return Err(NookError::CloudInventoryConflict);
        }
        floor.admit(&ids).await?;
        Ok(events)
    }

    /// The keyring's log, named by its path with no request.
    fn keyring_log(
        &self,
        keyring_id: &KeyringId,
    ) -> impl Future<Output = Result<PlacedNamespace, NookError>> {
        future::ready(Ok(PlacedNamespace::keyring_log(keyring_id.clone())))
    }

    async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError> {
        let mut discovery = GitHubDiscovery::default();
        let listing = self
            .discover(GitHubDiscoveryRequest {
                location: write.namespace().location(),
                discovery: &mut discovery,
            })
            .await?;
        let floor = self.floor(write.namespace());
        floor.check(&listing.ids).await?;
        let mut confirmed = write.approved().clone();
        confirmed.insert(write.event().event_id().clone());
        if &listing.ids != write.approved() && listing.ids != confirmed {
            return Err(NookError::CloudInventoryConflict);
        }
        self.store(write.namespace())
            .publish_events(GitHubPublication {
                events: slice::from_ref(write.event()),
                approved: &listing.ids,
                discovery: &mut discovery,
            })
            .await?
            .publish(&floor)
            .await
    }
}
