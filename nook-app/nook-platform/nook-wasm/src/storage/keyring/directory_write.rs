//! One directory snapshot and its still-open write transaction.
use crate::{KeyringDbWriteKeyringDirectory, NookDatabase, NookError};
use nook_core::{Keyring, KeyringDirectory};
use rexie::{Store, Transaction, TransactionMode};

pub(super) struct OwnedKeyring {
    pub(super) directory: KeyringDirectory,
    pub(super) keyring: Keyring,
}

pub(super) struct DirectoryEdit {
    pub(super) directory: KeyringDirectory,
    pub(super) publication: DirectoryPublication,
}

pub(super) struct DirectoryPublication {
    _connection: NookDatabase,
    transaction: Transaction,
    store: Store,
}

impl DirectoryEdit {
    pub(super) async fn begin() -> Result<Self, NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Keyring update error: {error:?}")))?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Keyring update store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        Ok(Self {
            directory,
            publication: DirectoryPublication {
                _connection: rexie,
                transaction,
                store,
            },
        })
    }
}

impl DirectoryPublication {
    pub(super) async fn commit(self, directory: KeyringDirectory) -> Result<(), NookError> {
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &self.store,
            directory: &directory,
        })
        .await?;
        self.transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring update completion error: {error:?}"))
            })
    }
}
