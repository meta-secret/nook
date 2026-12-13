//! Vault access that flows from identity membership.
//!
//! An identity-approved installation opens a Simple vault with the DEK its
//! identity envelope carries and self-enrolls into that vault's log. Opening
//! a vault also brings it in line with the identity log: identity
//! revocations rotate the vault first, then the identity records the vault's
//! current key epoch for every active member.

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AuthProvidersSnapshot, EventId, EventLogLocation, IdentityControlState, IdentityNameStatus,
    IdentityVaultEpochAction, IdentityVaultEpochStatus, IdentityVaultReach,
    IdentityVaultRegistration, KeyEpoch, MultiDeviceError, OpenedVaultDek, ProjectionEpoch,
    ProviderRows, SecretTypeFilter, StorageConnection, StorageProvider, StoreId, SymmetricKey,
    VaultHolderRotation, VaultKeys, VaultOperation, VaultProjection, VaultRevocationDue,
    VaultRevokedHolders, VaultType,
};
use wasm_bindgen::prelude::wasm_bindgen;

use super::listed_vault::VaultOpeningDevice;
use crate::manager::NookExternalEventLogRecords;
use crate::manager::NookVaultManager;
use crate::manager::event_log::ExternalEventLogRecord;
use crate::manager::event_log::SecurityEpochRotationFailure;
use crate::manager::verified_access::VerifiedVaultAccessFlow;
use crate::{NookDatabase, NookError, NookSecretPage};

impl NookVaultManager {
    async fn identity_owns_open_vault(&self, store_id: &StoreId) -> Result<bool, NookError> {
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        Ok(NookDatabase::load_identity_directory()
            .await?
            .identities()
            .iter()
            .any(|record| record.identity_id == identity_id && record.owns_vault(store_id)))
    }

    /// A current device grant takes precedence. Only an installation with no
    /// prior vault membership can enroll from a signed identity grant.
    async fn open_identity_vault(
        &mut self,
        store_id: &StoreId,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        if self.vault.store_id != store_id.as_str() {
            self.reset_vault_session();
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultRecordMismatch,
            )
            .into());
        }
        self.ensure_event_log_ready().await?;
        let device = VaultOpeningDevice {
            app_key: &app_key,
            signing_key: self.ensure_signing_identity().await?.public_key(),
        };
        let graph = NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .load_graph(store_id.as_str())?;
        let projection = VaultProjection::from_graph(&graph, store_id.as_str())?;
        let (keys, self_enroll) = match device.device_grant(&graph)? {
            Some(keys) => (keys, false),
            None => {
                let id = Self::current_identity_id(&app_key).await?;
                let log = NookDatabase::load_identity_log(&id).await?;
                let state = IdentityControlState::project(&log)?;
                let (epoch, keys) = device.signed_identity_grant(&state, store_id)?;
                if !matches!(&projection.epoch, ProjectionEpoch::Current(KeyEpoch(current)) if *current == epoch)
                {
                    return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
                }
                (keys, true)
            }
        };
        self.application
            .validate_session_access(VaultType::Simple)?;
        self.apply_vault_keys(keys.secrets_key.as_str(), keys.members_key.as_str())?;
        if let Err(error) = self.apply_loaded_event_projection(&graph) {
            self.reset_vault_session();
            return Err(error.into());
        }
        if self.vault.architecture.vault_type == VaultType::Sentinel {
            self.reset_vault_session();
            return Err(MultiDeviceError::SentinelCeremonyRequired.into());
        }
        if self_enroll && self.vault.meta.joins.contains_key(app_key.app_id()) {
            self.reset_vault_session();
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        if let Err(error) = self.persist_projected_key_epoch(&projection).await {
            self.reset_vault_session();
            return Err(error.into());
        }
        if self_enroll {
            let records = self.vault.meta.to_stored_records();
            if let Err(error) = self
                .persist_self_enrolled_membership(&records, &app_key, &keys)
                .await
            {
                self.reset_vault_session();
                return Err(error.into());
            }
        }
        if let Err(error) = self.ensure_identity_after_connect(&app_key).await {
            self.reset_vault_session();
            return Err(error.into());
        }
        let yaml = self.destination_projection_yaml().await?;
        NookDatabase::save_to_indexed_db(yaml.as_str()).await?;
        self.label_local_vault_with_projected_name().await?;
        self.reconcile_open_vault_with_identity_log().await?;
        let page = VerifiedVaultAccessFlow::Connect
            .complete(
                self.query_secret_page("", SecretTypeFilter::All, 0, page_limit),
                app_key.app_id(),
                &self.vault.store_id,
            )
            .await?;
        drop(self.status.tx.send("READY".to_owned()));
        NookSecretPage::from_core(page).map_err(Into::into)
    }

    fn open_vault_keys(&self) -> Result<VaultKeys, NookError> {
        Ok(VaultKeys {
            secrets_key: SymmetricKey::parse(&self.vault.secrets_key)?,
            members_key: SymmetricKey::parse(&self.vault.members_key)?,
        })
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// The saved row that replicates one identity vault.
    #[wasm_bindgen]
    pub fn identity_vault_provider(
        &self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
        store_id: &str,
    ) -> Result<tsify::Ts<StorageProvider>, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let store_id = StoreId::parse(store_id)?;
        let rows = ProviderRows {
            providers: &providers,
        };
        let nook_core::ProviderRowLookup::Found(row) = rows.vault_row(&store_id) else {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::VaultNotAtProvider).into(),
            );
        };
        Ok(row.encode()?)
    }

    /// Open a vault of the current identity from one of its mounts with the
    /// DEK the identity granted this installation, then self-enroll. The
    /// vault replaces any vault open in this session: its events are read
    /// with its own keys, never the previous vault's.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects `connect_identity_vault` paging values through JavaScript Number scalars"
        )
    )]
    pub async fn connect_identity_vault(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
        store_id: String,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        let connection = connection.decode()?;
        self.open_identity_vault_through(&connection, &store_id, page_limit)
            .await
    }

    /// Open a vault of the current identity through the saved row that
    /// replicates it, as [`Self::connect_identity_vault`] does. A local
    /// folder is no connection: its records are read from the folder, as
    /// [`Self::connect_identity_vault_from_records`] reads handed-over ones.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects `connect_identity_vault_by_row` paging values through JavaScript Number scalars"
        )
    )]
    pub async fn connect_identity_vault_by_row(
        &mut self,
        provider: &tsify::Ts<StorageProvider>,
        store_id: String,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        match provider.decode()?.identity_vault_reach() {
            IdentityVaultReach::Connection(connection) => {
                self.open_identity_vault_through(&connection, &store_id, page_limit)
                    .await
            }
            IdentityVaultReach::FolderRecords(handle_id) => {
                let location = EventLogLocation::Vault(StoreId::parse(&store_id)?);
                let records =
                    Self::read_external_local_folder_records(handle_id.as_str(), &location).await?;
                self.open_identity_vault_from_records(&store_id, records, page_limit)
                    .await
            }
        }
    }

    async fn open_identity_vault_through(
        &mut self,
        connection: &StorageConnection,
        store_id: &str,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        drop(self.status.tx.send("CONNECT_START".to_owned()));
        let store_id = StoreId::parse(store_id)?;
        self.reset_vault_session();
        self.prepare_storage(connection).await?;
        if !self.identity_owns_open_vault(&store_id).await? {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        self.vault.store_id = store_id.to_string();
        self.sync_identity_vault_provider().await?;
        self.open_identity_vault(&store_id, page_limit).await
    }

    /// Open a vault of the current identity from the event records the web
    /// app handed over, with no provider: the browser extension opens each
    /// vault of the keyring it was added to this way, with the DEK the
    /// keyring granted it, then self-enrolls. Like a mount's vault, it
    /// replaces any vault open in this session.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects `connect_identity_vault_from_records` paging values through JavaScript Number scalars"
        )
    )]
    pub async fn connect_identity_vault_from_records(
        &mut self,
        store_id: String,
        records: NookExternalEventLogRecords,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        self.open_identity_vault_from_records(&store_id, records.0, page_limit)
            .await
    }

    async fn open_identity_vault_from_records(
        &mut self,
        store_id: &str,
        records: Vec<ExternalEventLogRecord>,
        page_limit: u32,
    ) -> Result<NookSecretPage, crate::NookRejection> {
        drop(self.status.tx.send("CONNECT_START".to_owned()));
        let store_id = StoreId::parse(store_id)?;
        self.reset_vault_session();
        self.prepare_storage(&nook_core::StorageConnection::Local)
            .await?;
        if !self.identity_owns_open_vault(&store_id).await? {
            return Err(MultiDeviceError::IdentityEnrollmentRequired.into());
        }
        self.sync_identity_vault_records(&store_id, records).await?;
        self.open_identity_vault(&store_id, page_limit).await
    }

    /// Bring the open vault in line with the identity log. Returns whether the
    /// identity log changed and must be pushed to its mounts.
    #[wasm_bindgen]
    pub async fn reconcile_open_vault_with_identity_log(
        &mut self,
    ) -> Result<bool, crate::NookRejection> {
        if self.vault.architecture.vault_type == VaultType::Sentinel
            || !self.vault.crypto.is_unlocked()
        {
            return Ok(false);
        }
        let Ok(store_id) = StoreId::parse(self.vault.store_id.trim()) else {
            return Ok(false);
        };
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        if log.is_empty() || !self.identity_owns_open_vault(&store_id).await? {
            return Ok(false);
        }
        let state = IdentityControlState::project(&log)?;
        // Only an active member signs identity operations for the vault.
        if state.member(app_key.app_id()).is_none() {
            return Ok(false);
        }
        let graph = NookDatabase::load_local_event_store(store_id.as_str())
            .await?
            .load_graph(store_id.as_str())?;
        let roster = graph.authorized_roster()?;
        let due = VaultRevocationDue {
            state: &state,
            vault_roster: &roster,
        }
        .auth_ids()?;
        for auth_id in due {
            self.revoke_vault_member(auth_id.as_str().to_owned())
                .await?;
        }
        let key_epoch = EventId::parse(&self.ensure_key_epoch().await?)?;
        // A revoked member on no vault roster, as a recovery passphrase is,
        // can still hold this epoch's DEK: rotate it away before any write.
        let key_epoch = match (VaultRevokedHolders {
            state: &state,
            store_id: &store_id,
            key_epoch: &key_epoch,
        })
        .rotation()
        {
            VaultHolderRotation::NotDue => key_epoch,
            VaultHolderRotation::Due { app_id } => {
                self.rotate_security_epoch_classified(VaultOperation::DeviceRevoked {
                    device_id: app_id,
                })
                .await
                .map_err(|failure| match failure {
                    SecurityEpochRotationFailure::BeforeCommit(error)
                    | SecurityEpochRotationFailure::AfterCommit(error) => error,
                })?;
                EventId::parse(&self.ensure_key_epoch().await?)?
            }
        };
        let keys = self.open_vault_keys()?;
        let dek = OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &key_epoch,
            keys: &keys,
        };
        let mut operations = match (IdentityVaultEpochStatus {
            state: &state,
            store_id: &store_id,
            key_epoch: &key_epoch,
        })
        .action()
        {
            IdentityVaultEpochAction::Current => Vec::new(),
            IdentityVaultEpochAction::Register => {
                vec![state.vault_registration_operation(IdentityVaultRegistration { dek })?]
            }
            IdentityVaultEpochAction::Rewrap => vec![state.vault_rewrap_operation(&dek)?],
        };
        // Every member keeps the identity's name sealed to its own key.
        let directory = NookDatabase::load_identity_directory().await?;
        let name = directory
            .identities()
            .iter()
            .find(|record| record.identity_id == identity_id)
            .map_or("", |record| record.label.as_str());
        if let Some(naming) = (IdentityNameStatus {
            state: &state,
            app_key: &app_key,
            name,
        })
        .naming()?
        {
            operations.push(naming);
        }
        if operations.is_empty() {
            return Ok(false);
        }
        self.append_identity_operations(operations).await?;
        Ok(true)
    }
}
