//! Only the cache owner supplies the provider portion of an outbox key.

use super::ProviderCacheRef;
use crate::manager::event_log::QueuedVaultEvent;
use crate::{EventDbQueueOutboxEntry, EventDbRemoveOutboxEntry, NookDatabase, NookError};
use nook_core::{EventId, LocalEventWrite};

impl ProviderCacheRef {
    pub(in crate::manager) async fn load_outbox(&self) -> Result<Vec<LocalEventWrite>, NookError> {
        let Self(provider_id) = self;
        Ok(NookDatabase::load_outbox(provider_id)
            .await?
            .into_iter()
            .map(|(event_id, bytes)| LocalEventWrite { event_id, bytes })
            .collect())
    }

    pub(in crate::manager) async fn queue(
        &self,
        event: QueuedVaultEvent<'_>,
    ) -> Result<(), NookError> {
        let Self(provider_id) = self;
        NookDatabase::queue_outbox_entry(EventDbQueueOutboxEntry {
            provider_id,
            event_id: event.event_id,
            bytes: event.bytes,
        })
        .await
    }

    pub(in crate::manager) async fn acknowledge(
        &self,
        event_id: &EventId,
    ) -> Result<(), NookError> {
        let Self(provider_id) = self;
        NookDatabase::remove_outbox_entry(EventDbRemoveOutboxEntry {
            provider_id,
            event_id,
        })
        .await
    }

    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    pub(in crate::manager) async fn install_corrupt_outbox_fixture(
        &self,
        event: QueuedVaultEvent<'_>,
    ) -> Result<(), NookError> {
        let Self(provider_id) = self;
        NookDatabase::install_corrupt_outbox_fixture(EventDbQueueOutboxEntry {
            provider_id,
            event_id: event.event_id,
            bytes: event.bytes,
        })
        .await
    }
}
