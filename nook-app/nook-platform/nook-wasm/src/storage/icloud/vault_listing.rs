//! A `CloudKit` share as the provider vault listing reads it.
//!
//! `CloudKit` reports how many event records a namespace holds here, so each
//! vault is observed by its event count. A keyring's log is named by its
//! namespace. Nothing is decrypted.

use std::borrow::Cow;
use std::future::{self, Future};
use std::slice;

use nook_core::{
    EventLogNamespaceKind, ICloudSharedTarget, KeyringId, LocalEventWrite, PlacedNamespace,
    ProviderSecretText,
};

use super::{
    ICloudDiscovery, ICloudDiscoveryRequest, ICloudEventStore, ICloudFloorRef, ICloudPublication,
};
use crate::NookError;
use crate::storage::checked_event_write::EventWriteProvider;
use crate::storage::cloud_floor::CloudFloor;
use crate::storage::event_store::EventStore;
use crate::storage::provider_vault_listing::{
    CheckedKeyringWrite, CountedVaultNamespace, DirectLog, ListedVault, ObservedVault,
    ProviderLocation,
};
use crate::storage::remote_event::RemoteEventRead;
use futures_util::{StreamExt, TryStreamExt, stream};

/// The namespaces in one `CloudKit` share.
pub(crate) struct ICloudLocation<'a> {
    pub(crate) token: &'a ProviderSecretText,
    pub(crate) share: Cow<'a, ICloudSharedTarget>,
}

impl ICloudLocation<'_> {
    /// The store of one namespace in the share.
    pub(crate) fn store<'b>(&'b self, placed: &'b PlacedNamespace) -> ICloudEventStore<'b> {
        ICloudEventStore {
            web_auth_token: self.token,
            target: &self.share,
            placed,
        }
    }
}

impl ProviderLocation for ICloudLocation<'_> {
    type Namespace = PlacedNamespace;
    const PROVIDER: EventWriteProvider = EventWriteProvider::CloudKit;

    async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        ICloudEventStore::list_icloud_namespaces(self.token, &self.share, kind).await
    }

    fn placed(namespace: &PlacedNamespace) -> &PlacedNamespace {
        namespace
    }

    /// A vault, by how many event records it holds.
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
        let current = self
            .discover(ICloudDiscoveryRequest {
                location: placed.location(),
                discovery: &mut ICloudDiscovery::transient(),
            })
            .await?;
        if matches!(current.placement, nook_core::VaultPlacement::Filed(ref found) if found != placed)
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let ICloudFloorRef { target } = ICloudFloorRef::try_from(self)?;
        let floor = CloudFloor::new(&target, placed);
        floor.check(&current.ids).await?;
        if current.ids.is_empty() {
            return Ok(Vec::new());
        }
        let store = self.store(placed);
        let events: Vec<_> = stream::iter(current.ids)
            .map(|event_id| async {
                let RemoteEventRead::Retrieved(bytes) = store.read(&event_id).await? else {
                    return Err(NookError::CloudInventoryConflict);
                };
                Ok(LocalEventWrite { event_id, bytes })
            })
            .buffered(ICloudEventStore::READ_CONCURRENCY)
            .try_collect()
            .await?;
        let events = DirectLog::for_storage(placed, events)?;
        let verified = DirectLog {
            placed,
            events: &events,
        }
        .validate()?;
        floor.admit(&verified).await?;
        Ok(events)
    }

    /// The keyring's log, named by its namespace with no request.
    fn keyring_log(
        &self,
        keyring_id: &KeyringId,
    ) -> impl Future<Output = Result<PlacedNamespace, NookError>> {
        future::ready(Ok(PlacedNamespace::from(keyring_id.clone())))
    }

    async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError> {
        let ICloudFloorRef { target } = ICloudFloorRef::try_from(self)?;
        let floor = CloudFloor::new(&target, write.namespace());
        floor.check(write.approved()).await?;
        self.store(write.namespace())
            .publish_events(ICloudPublication {
                events: slice::from_ref(write.event()),
                approved: write.approved(),
                discovery: &mut ICloudDiscovery::transient(),
            })
            .await?
            .publish(&floor)
            .await
    }
}
