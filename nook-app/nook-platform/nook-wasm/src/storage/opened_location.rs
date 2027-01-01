//! One provider location opened for reading, whichever way it was reached:
//! the current provider of a session or a location the page names.
//!
//! `ProviderLocation` has async methods and a per-location namespace type,
//! so it is not object-safe; each consumer operation delegates here once.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_core::{
    AppliedKeyringWrite, EventStorageBytes, KeyringId, LocalEventWrite, ProviderVaultListing,
    StoreId,
};

use super::github_events::GitHubRepository;
use super::icloud::ICloudLocation;
use super::local_folder::LocalFolderLocation;
use super::provider_vault_listing::{
    DriveVaultListing, KeyringEventPut, ProviderLocation, SourceContents,
};
use super::s3::S3VaultListing;
use crate::NookError;

/// One provider location opened for reading.
pub(crate) enum OpenedLocation<'a> {
    Github(GitHubRepository<'a>),
    GoogleDrive(DriveVaultListing<'a>),
    ICloud(ICloudLocation<'a>),
    S3(S3VaultListing<'a>),
    LocalFolder(LocalFolderLocation),
}

impl<'a> From<&'a AppliedKeyringWrite> for KeyringEventPut<'a> {
    fn from(write: &'a AppliedKeyringWrite) -> Self {
        Self {
            keyring_id: write.keyring_id(),
            publisher: write.publisher(),
            approved: write.approved(),
            event_id: write.event_id(),
            bytes: write.bytes(),
        }
    }
}

impl OpenedLocation<'_> {
    /// Consume one verified join without accepting a separate target or inventory.
    pub(crate) async fn publish_join(&self, write: AppliedKeyringWrite) -> Result<(), NookError> {
        self.put_keyring_event((&write).into()).await
    }

    /// Every keyring log and vault the location holds, read without any key.
    pub(crate) async fn contents(&self) -> Result<SourceContents, NookError> {
        match self {
            Self::Github(location) => location.contents().await,
            Self::GoogleDrive(location) => location.contents().await,
            Self::ICloud(location) => location.contents().await,
            Self::S3(location) => location.contents().await,
            Self::LocalFolder(location) => location.contents().await,
        }
    }

    /// One vault's events, read without its keys.
    pub(crate) async fn listed_vault_events(
        &self,
        store_id: &StoreId,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        match self {
            Self::Github(location) => location.listed_vault_events(store_id).await,
            Self::GoogleDrive(location) => location.listed_vault_events(store_id).await,
            Self::ICloud(location) => location.listed_vault_events(store_id).await,
            Self::S3(location) => location.listed_vault_events(store_id).await,
            Self::LocalFolder(location) => location.listed_vault_events(store_id).await,
        }
    }

    /// What the location holds, related to this browser's keys.
    pub(crate) async fn listing(
        &self,
        session_app_id: &str,
    ) -> Result<ProviderVaultListing, NookError> {
        match self {
            Self::Github(location) => location.listing(session_app_id).await,
            Self::GoogleDrive(location) => location.listing(session_app_id).await,
            Self::ICloud(location) => location.listing(session_app_id).await,
            Self::S3(location) => location.listing(session_app_id).await,
            Self::LocalFolder(location) => location.listing(session_app_id).await,
        }
    }

    /// One keyring's control log events, read and not yet verified.
    pub(crate) async fn keyring_events(
        &self,
        keyring_id: &KeyringId,
    ) -> Result<Vec<EventStorageBytes>, NookError> {
        match self {
            Self::Github(location) => location.keyring_events(keyring_id).await,
            Self::GoogleDrive(location) => location.keyring_events(keyring_id).await,
            Self::ICloud(location) => location.keyring_events(keyring_id).await,
            Self::S3(location) => location.keyring_events(keyring_id).await,
            Self::LocalFolder(location) => location.keyring_events(keyring_id).await,
        }
    }

    /// Write one event into a keyring's log at the location.
    pub(crate) async fn put_keyring_event(
        &self,
        put: KeyringEventPut<'_>,
    ) -> Result<(), NookError> {
        match self {
            Self::Github(location) => location.put_keyring_event(put).await,
            Self::GoogleDrive(location) => location.put_keyring_event(put).await,
            Self::ICloud(location) => location.put_keyring_event(put).await,
            Self::S3(location) => location.put_keyring_event(put).await,
            Self::LocalFolder(location) => location.put_keyring_event(put).await,
        }
    }
}
