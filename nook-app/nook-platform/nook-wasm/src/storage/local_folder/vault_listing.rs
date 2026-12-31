//! A local folder as the provider vault listing reads it.
//!
//! A folder reports how many event files a namespace holds, so each vault is
//! observed by its event count. A keyring's log is named by its path; a
//! log the folder does not hold reads as empty. Nothing is decrypted.

use std::future::{self, Future};

use nook_core::{EventId, EventLogNamespaceKind, KeyringId, LocalEventWrite, PlacedNamespace};

use super::{LocalFolderEventWrite, OpenedLocalFolder};
use crate::NookError;
use crate::storage::provider_vault_listing::{
    CheckedKeyringWrite, CountedVaultNamespace, ListedVault, ObservedVault, ProviderLocation,
};

/// The namespaces in one local folder the user picked.
pub(crate) struct LocalFolderLocation {
    pub(crate) folder: OpenedLocalFolder,
}

impl ProviderLocation for LocalFolderLocation {
    type Namespace = PlacedNamespace;
    const PROVIDER: crate::storage::checked_event_write::EventWriteProvider =
        crate::storage::checked_event_write::EventWriteProvider::Folder;

    async fn namespaces(
        &self,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        self.folder.list_namespaces(kind).await
    }

    fn placed(namespace: &PlacedNamespace) -> &PlacedNamespace {
        namespace
    }

    /// A vault, by how many event files it holds.
    async fn observation(
        &self,
        vault: ListedVault<PlacedNamespace>,
    ) -> Result<ObservedVault<'_>, NookError> {
        let event_count = self.folder.count_events(&vault.namespace).await?;
        Ok(CountedVaultNamespace {
            keyring: vault.namespace.keyring().clone(),
            store_id: vault.store_id,
            event_count,
        }
        .observation(async move { self.events(&vault.namespace).await }))
    }

    async fn events(&self, placed: &PlacedNamespace) -> Result<Vec<LocalEventWrite>, NookError> {
        self.folder
            .read_events(placed)
            .await?
            .into_iter()
            .map(|file| {
                Ok(LocalEventWrite {
                    event_id: EventId::parse(&file.event_id)?,
                    bytes: file.content.into_bytes().into(),
                }
                .normalize_provider_copy(placed.location())?)
            })
            .collect()
    }

    /// The keyring's log, named by its path with no request.
    fn keyring_log(
        &self,
        keyring_id: &KeyringId,
    ) -> impl Future<Output = Result<PlacedNamespace, NookError>> {
        future::ready(Ok(PlacedNamespace::keyring_log(keyring_id.clone())))
    }

    async fn put_event(&self, write: CheckedKeyringWrite<'_>) -> Result<(), NookError> {
        let mut record = LocalFolderEventWrite {
            event_id: write.event.event_id().to_string(),
            content: String::new(),
        };
        nook_core::EventStorageText::try_from(write.event.storage())
            .map_err(|error| NookError::Serialization(error.to_string()))?
            .write_document(&mut record.content);
        self.folder.write_events(write.namespace, &[record]).await
    }
}
