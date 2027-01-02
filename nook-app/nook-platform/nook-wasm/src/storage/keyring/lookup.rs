//! Persisted local keyring protection selection.
use super::{
    AppId, KeyringDbLocalKeyEntryForAppIdFromStore, KeyringDirectory, KeyringSelection,
    LocalKeyProtection, LocalKeyStoreDbEntryForAppIdFromStore, LocalKeyStoreDbLoadForStore,
    NookDatabase, NookError, TransactionMode,
};
use crate::storage::keyring::{KeyringOperationError, KeyringStoreError};
use nook_core::{Keyring, LocalKeyStoreEntry};

enum ProjectionAppSelection {
    Persisted,
    Requested(AppId),
}

pub(crate) enum StoredKeyringProtection {
    Unprotected,
    Protected(Box<LocalKeyStoreEntry>),
}

impl From<LocalKeyStoreEntry> for StoredKeyringProtection {
    fn from(entry: LocalKeyStoreEntry) -> Self {
        Self::Protected(Box::new(entry))
    }
}

use nook_core::WrappedDeviceIdentity;

pub(crate) struct ProtectedLocalKeyring {
    pub(crate) app_id: AppId,
    pub(crate) wrapped_identity: WrappedDeviceIdentity,
}

pub(crate) enum ProtectedKeyringLookup {
    Unconfigured,
    Configured(Box<ProtectedLocalKeyring>),
}

impl From<ProtectedLocalKeyring> for ProtectedKeyringLookup {
    fn from(keyring: ProtectedLocalKeyring) -> Self {
        Self::Configured(Box::new(keyring))
    }
}

pub(crate) enum StoredKeyring {
    NotRegistered,
    Registered(Keyring),
}

pub(crate) enum SelectedKeyring {
    Unselected,
    Selected(Keyring),
}

pub(crate) struct LocalKeyringProjection {
    pub(crate) directory: KeyringDirectory,
    pub(crate) key_store: nook_core::LocalKeyStore,
    pub(crate) protected: ProtectedKeyringLookup,
}

impl NookDatabase {
    pub(crate) async fn load_local_keyring_projection(
        session_app_id: &str,
    ) -> Result<LocalKeyringProjection, NookError> {
        let requested_app_id = if session_app_id.is_empty() {
            ProjectionAppSelection::Persisted
        } else {
            ProjectionAppSelection::Requested(
                AppId::parse(session_app_id).map_err(KeyringOperationError::Validation)?,
            )
        };
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| KeyringStoreError::ProjectionStart(error.into()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| KeyringStoreError::ProjectionStore(error.into()))?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        let entry = match &requested_app_id {
            ProjectionAppSelection::Requested(app_id) => match key_store
                .entries()
                .iter()
                .find(|entry| entry.app_id() == app_id)
            {
                Some(entry) => LocalKeyProtection::Protected(entry),
                None => LocalKeyProtection::Unprotected,
            },
            ProjectionAppSelection::Persisted => match directory.selection() {
                KeyringSelection::Empty => LocalKeyProtection::Unprotected,
                KeyringSelection::Selected(keyring_id) => key_store.entry(keyring_id),
            },
        };
        let protected = match entry {
            LocalKeyProtection::Protected(entry) => {
                ProtectedKeyringLookup::from(ProtectedLocalKeyring {
                    app_id: entry.app_id().clone(),
                    wrapped_identity: entry.wrapped_app_key(),
                })
            }
            LocalKeyProtection::Unprotected => ProtectedKeyringLookup::Unconfigured,
        };
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| KeyringStoreError::ProjectionCompletion(error.into()))?;
        Ok(LocalKeyringProjection {
            directory,
            key_store,
            protected,
        })
    }
}

impl NookDatabase {
    pub(in crate::storage) async fn selected_local_key_entry_for_store(
        store: &rexie::Store,
    ) -> Result<StoredKeyringProtection, NookError> {
        NookDatabase::selected_entry_from_store(store).await
    }
}
impl NookDatabase {
    pub(in crate::storage) async fn local_key_entry_for_app_id_from_store(
        request: KeyringDbLocalKeyEntryForAppIdFromStore<'_>,
    ) -> Result<StoredKeyringProtection, NookError> {
        let KeyringDbLocalKeyEntryForAppIdFromStore { store, app_id } = request;
        NookDatabase::entry_for_app_id_from_store(LocalKeyStoreDbEntryForAppIdFromStore {
            store,
            app_id,
        })
        .await
    }
}

impl NookDatabase {
    pub(crate) async fn load_selected_keyring() -> Result<SelectedKeyring, NookError> {
        let directory = NookDatabase::load_keyring_directory().await?;
        match directory.selection() {
            KeyringSelection::Empty => Ok(SelectedKeyring::Unselected),
            KeyringSelection::Selected(_) => directory
                .selected()
                .cloned()
                .map(SelectedKeyring::Selected)
                .map_err(KeyringOperationError::Membership)
                .map_err(NookError::from),
        }
    }
}

impl NookDatabase {
    pub(crate) async fn load_keyring(
        keyring_id: &nook_core::KeyringId,
    ) -> Result<StoredKeyring, NookError> {
        Ok(NookDatabase::load_keyring_directory()
            .await?
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == *keyring_id)
            .map_or(StoredKeyring::NotRegistered, |record| {
                StoredKeyring::Registered(record.clone())
            }))
    }
}
