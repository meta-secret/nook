//! Confirm an extra wake comparison only after a complete, successful vault pull.
//! Every ordinary read or publication refreshes the exact namespace's manifests.
use super::ProviderCacheRef;
use crate::manager::NookVaultManager;
use crate::storage::s3::{S3Discovery, S3EventStore, S3Storage};
use crate::{NookDatabase, NookError};
use nook_core::{EventLogLocation, PlacedNamespace, S3Connection};
use std::collections::BTreeMap;

#[derive(Default)]
pub(in crate::manager) struct S3Wakes {
    confirmed: BTreeMap<ProviderCacheRef, PlacedNamespace>,
    pub(in crate::manager) pending: S3Pull,
    logs: BTreeMap<EventLogLocation, BTreeMap<ProviderCacheRef, S3Discovery>>,
}
#[derive(Default)]
pub(in crate::manager) enum S3Pull {
    #[default]
    Ordinary,
    Observed {
        provider: ProviderCacheRef,
        placed: PlacedNamespace,
    },
}

impl S3Wakes {
    pub(in crate::manager) fn inventory(
        &mut self,
        provider: ProviderCacheRef,
        location: &EventLogLocation,
    ) -> &mut S3Discovery {
        if matches!(location, EventLogLocation::Vault(_)) {
            self.confirmed.remove(&provider);
            self.pending = S3Pull::Ordinary;
        }
        self.logs
            .entry(location.clone())
            .or_default()
            .entry(provider)
            .or_default()
    }

    /// A failed write or a read-only pull must never leave an approval for
    /// another operation. Keep only the scoped immutable discovery data.
    pub(in crate::manager) fn finish_operation(&self, location: &EventLogLocation) {
        if let Some(logs) = self.logs.get(location) {
            for discovery in logs.values() {
                discovery.discard_claim();
            }
        }
    }

    pub(in crate::manager) fn snapshot(
        &self,
        provider: &ProviderCacheRef,
        location: &EventLogLocation,
    ) -> Result<&S3Discovery, NookError> {
        self.logs
            .get(location)
            .and_then(|logs| logs.get(provider))
            .ok_or_else(|| NookError::Database("Missing S3 discovery snapshot.".to_owned()))
    }

    pub(super) fn prior_placement(
        &self,
        provider: &ProviderCacheRef,
        connection: &S3Connection,
    ) -> Option<&PlacedNamespace> {
        let placed = self.confirmed.get(provider)?;
        let inventory = self.logs.get(placed.location())?.get(provider)?;
        let store = S3EventStore {
            storage: S3Storage { connection },
            placed,
        };
        inventory.matches_scope(&store).then_some(placed)
    }
}
impl S3Pull {
    pub(in crate::manager) fn confirm(self, wakes: &mut S3Wakes) {
        if let Self::Observed { provider, placed } = self {
            wakes.confirmed.insert(provider, placed);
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
        let wakes = &self.event_log.inventories.s3;
        let Some(placed) = wakes.prior_placement(&provider, connection) else {
            return Ok(true);
        };
        if placed.location() != &EventLogLocation::try_from(&self.vault)?
            || !NookDatabase::load_outbox((&provider).into())
                .await?
                .is_empty()
        {
            return Ok(true);
        }
        let Some(inventory) = wakes
            .logs
            .get(placed.location())
            .and_then(|logs| logs.get(&provider))
        else {
            return Ok(true);
        };
        let store = S3EventStore {
            storage: S3Storage { connection },
            placed,
        };
        Ok(!inventory.unchanged(&store).await?)
    }
}
