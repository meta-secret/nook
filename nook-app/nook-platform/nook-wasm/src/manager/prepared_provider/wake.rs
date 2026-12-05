//! S3 publisher markers can suppress an extra wake, never an ordinary pull.
//! Only a completed authoritative listing can establish a comparison point.
use super::{PreparedRemote, ProviderCacheRef, RemoteProvider};
use crate::manager::{NookVaultManager, PreparedProvider};
use crate::storage::s3::{S3EventStore, S3HeadPublication, S3PublisherHeads, S3Storage};
use crate::{NookDatabase, NookError};
use nook_core::{EventId, PlacedNamespace, S3Connection, VaultPlacement};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(in crate::manager) struct S3Wakes {
    confirmed: BTreeMap<ProviderCacheRef, ObservedPublishers>,
    pub(in crate::manager) pending: S3Pull,
}
struct ObservedPublishers {
    placed: PlacedNamespace,
    markers: S3PublisherHeads,
}
#[derive(Default)]
pub(in crate::manager) enum S3Pull {
    #[default]
    Ordinary,
    Observed {
        provider: ProviderCacheRef,
        placed: PlacedNamespace,
        markers: S3PublisherHeads,
        announced: BTreeSet<EventId>,
    },
}

impl S3Wakes {
    pub(super) fn forget(&mut self, provider: &ProviderCacheRef) {
        self.confirmed.remove(provider);
    }
}
impl S3Pull {
    pub(in crate::manager) fn confirm(self, wakes: &mut S3Wakes) {
        if let Self::Observed {
            provider,
            placed,
            markers,
            ..
        } = self
        {
            wakes
                .confirmed
                .insert(provider, ObservedPublishers { placed, markers });
        }
    }

    pub(in crate::manager) fn announced(&self) -> BTreeSet<EventId> {
        match self {
            Self::Ordinary => BTreeSet::new(),
            Self::Observed { announced, .. } => announced.clone(),
        }
    }
}

impl PreparedRemote {
    pub(super) async fn observe_publishers(
        &self,
        store: S3EventStore<'_>,
        wakes: &mut S3Wakes,
    ) -> S3Pull {
        let provider = self.cache_ref();
        let previous = wakes.confirmed.remove(&provider);
        let Ok(markers) = store.publisher_heads().await else {
            tracing::warn!(
                scope = "wasm-sync",
                "S3 advisory marker listing unavailable"
            );
            return S3Pull::Ordinary;
        };
        if markers.is_empty() {
            return S3Pull::Ordinary;
        }
        let announced = match previous {
            Some(prior) if markers.same_scope(&prior.markers) && markers != prior.markers => {
                let Ok(heads) = store.read_changed(&markers, &prior.markers).await else {
                    tracing::warn!(scope = "wasm-sync", "S3 advisory markers unreadable");
                    return S3Pull::Ordinary;
                };
                heads
            }
            Some(_) | None => BTreeSet::new(),
        };
        S3Pull::Observed {
            provider,
            placed: store.placed.clone(),
            markers,
            announced,
        }
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn s3_wake_needed(
        &self,
        connection: &S3Connection,
    ) -> Result<bool, NookError> {
        if !self.event_log.enabled
            || !self.vault.crypto.is_unlocked()
            || self.vault.store_id.is_empty()
        {
            return Ok(true);
        }
        let provider = ProviderCacheRef(format!("s3:{}", connection.location_identity()));
        let Some(prior) = self.event_log.inventories.s3.confirmed.get(&provider) else {
            return Ok(true);
        };
        let store = S3EventStore {
            storage: S3Storage { connection },
            placed: &prior.placed,
        };
        if prior.placed.location() != &self.current_vault_location()?
            || !store.matches_scope(&prior.markers)
            || !NookDatabase::load_outbox(provider.as_str())
                .await?
                .is_empty()
        {
            return Ok(true);
        }
        Ok(store.publisher_heads().await? != prior.markers)
    }

    pub(in crate::manager) async fn publish_s3_heads(&self) -> Result<(), NookError> {
        let PreparedProvider::Remote(remote) = &self.storage.provider else {
            return Ok(());
        };
        let RemoteProvider::S3(s3) = &remote.provider else {
            return Ok(());
        };
        let location = self.current_vault_location()?;
        let VaultPlacement::Filed(placed) = remote.placement(&location).await? else {
            return Ok(());
        };
        let heads = self
            .event_log
            .heads
            .iter()
            .map(|id| EventId::parse(id))
            .collect::<Result<Vec<_>, _>>()?;
        let identity = self.device_identity()?;
        S3EventStore {
            storage: S3Storage {
                connection: &s3.connection,
            },
            placed: &placed,
        }
        .publish_head(S3HeadPublication {
            publisher: identity.device_id(),
            heads: &heads,
        })
        .await
    }
}
