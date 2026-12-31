//! The name of a keyring's vault this browser does not hold yet.
//!
//! A vault's name lives inside it, sealed with its secrets key. The keyring
//! grants this browser that key, so the name reads from the vault's events
//! at the provider that replicates it, without opening the vault: the vault
//! open in this session, and this browser's storage, stay as they are.

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AuthProvidersSnapshot, GrantedVaultEvents, GrantedVaultNameRead, KeyringVaultKeyOpening,
    KeyringVaultReach, LocalEventWrite, ProviderRowLookup, ProviderRows, StorageConnection,
    StoreId,
};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::NookRemoteSource;
use crate::manager::NookVaultManager;
use crate::manager::prepared_provider::{PreparedProvider, ProviderPreparation};
use crate::storage::opened_location::OpenedLocation;
use crate::{NookDatabase, NookError};

#[wasm_bindgen]
impl NookVaultManager {
    /// The name of one vault of the current keyring, read from the saved
    /// row that replicates it with the key the keyring granted this
    /// browser. A vault its own log never named has none; one no saved row
    /// replicates yet is said to be so.
    #[wasm_bindgen]
    pub async fn keyring_vault_name(
        &self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
        store_id: &str,
    ) -> Result<tsify::Ts<GrantedVaultNameRead>, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let store_id = StoreId::parse(store_id)?;
        let rows = ProviderRows {
            providers: &providers,
        };
        let ProviderRowLookup::Found(row) = rows.vault_row(&store_id) else {
            return Ok(GrantedVaultNameRead::NotReplicatedHereYet.encode()?);
        };
        let app_key = self.unlocked_app_key()?;
        let keys = NookDatabase::load_keyring_directory()
            .await?
            .open_vault_dek(KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: store_id.clone(),
            })
            .map_err(NookDatabase::map_domain_error)?;
        let events = match row.keyring_vault_reach() {
            KeyringVaultReach::Connection(connection) => {
                Self::vault_events_through(&connection, &store_id).await?
            }
            KeyringVaultReach::FolderRecords(handle_id) => {
                NookRemoteSource::LocalFolder { handle_id }
                    .open()
                    .await?
                    .listed_vault_events(&store_id)
                    .await?
            }
        };
        let name = GrantedVaultEvents { store_id, events }.name(&keys.secrets_key)?;
        Ok(GrantedVaultNameRead::Read { name }.encode()?)
    }
}

impl NookVaultManager {
    /// One vault's events through a row's connection, prepared on its own:
    /// the session's provider and its progress reports stay untouched.
    async fn vault_events_through(
        connection: &StorageConnection,
        store_id: &StoreId,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let (progress, _unread) = flume::unbounded();
        let prepared = PreparedProvider::prepare(ProviderPreparation {
            connection,
            status: &progress,
        })
        .await?;
        match &prepared {
            PreparedProvider::Remote(remote) => {
                OpenedLocation::from(remote)
                    .listed_vault_events(store_id)
                    .await
            }
            PreparedProvider::ThisBrowser => Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultNotAtProvider,
            )),
        }
    }
}
