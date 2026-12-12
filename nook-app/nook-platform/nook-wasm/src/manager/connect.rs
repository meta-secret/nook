//! Vault connect / assess / genesis paths.
//!
//! - `assess_vault_connect` — pre-flight check the web layer runs before
//!   asking the user to confirm an unlock attempt.
//! - `connect` / `connect_fresh` / `connect_internal` — device-key unlock.
//! - `initialize_empty` / `initialize_genesis_vault` — bootstrap a new
//!   vault file with this device as the genesis member.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod identity_completion;

use super::event_log::LocalEventSnapshot;
use super::verified_access::VerifiedVaultAccessFlow;
use super::{NookVaultManager, SyncOutbox, VaultNameState};
use crate::IdentityDbEnsureLocalIdentityForAppKey;
use crate::NookDatabase;
use crate::TypedInput;
use crate::VaultSnapshotLookup;
use crate::conversion::LoadedVault;
use crate::storage::identity_record::SimpleGenesisProgress;
use crate::storage::identity_record::VerifiedPreviousEpoch;

use crate::storage::identity_record::{PendingSimpleGenesis, SimpleGenesisCompletion};

use crate::storage::identity_record;
use crate::{NookError, NookStorageConnection};
use nook_core::{AssessConnectAccessRequest, VaultMetaState};
use nook_core::{
    ConnectAccessStatus, EventGraphAuthorizationProjection, EventId, IdentityVaultDekEpoch,
    IdentityVaultEventId, StorageConnection, StorageMode, StoreId, VaultAccessStatus,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use crate::NookError;
    #[cfg(feature = "browser-wasm-tests")]
    use crate::TypedOutput;
    use crate::manager::VaultNameState;
    use crate::manager::{OutboxTarget, PreparedProvider};
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    async fn a_403_from_the_server_rejects_the_assessment_as_a_refused_key() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use js_sys::Reflect;
        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", "127.0.0.1:8333", 403)])
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let connection = StorageConnection::S3 {
            connection: WasmFixture::s3_connection()?,
        };
        let mut manager = NookVaultManager::new();
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.device.id = identity.device_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner();
        let connection = connection.encode()?;
        let Err(failure) = manager.assess_vault_connect(&connection).await else {
            anyhow::bail!("a refused key fails the assessment");
        };

        let report = failure.failure().report(nook_core::MessageKey::of(
            nook_i18n::keys::AuthStorageKey::SyncFailed,
        ));
        assert_eq!(
            report.message_key,
            nook_core::MessageKey::of(nook_i18n::keys::ErrorsKey::S3KeyAccessDenied)
        );

        assert!(
            Reflect::get(&failure, &"code".into())
                .map_err(|error| anyhow::anyhow!("{error:?}"))?
                .is_undefined()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn rejected_provider_assessment_restores_local_storage_and_clears_outbox()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.storage.provider =
            PreparedProvider::drive_fixture("rejected-token", "rejected-folder")?;
        manager.sync_outbox = SyncOutbox::Bound(OutboxTarget {
            provider: manager.storage.provider.cache_ref(),
            connection: StorageConnection::GoogleDrive {
                token: WasmFixture::secret("rejected-token")?,
                folder_id: nook_core::GoogleDriveFolderId::parse("rejected-folder")?,
            },
        });
        manager.vault.vault_name = VaultNameState::Named("Local vault".to_owned());

        manager
            .restore_local_after_provider_assessment()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;

        assert!(matches!(
            manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        assert!(matches!(manager.sync_outbox, SyncOutbox::Unbound));
        assert!(matches!(
            &manager.vault.vault_name,
            VaultNameState::Named(name) if name == "Local vault"
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn local_assessment_reports_new_vault_and_stays_local() -> Result<(), crate::NookRejection>
    {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.device.id = identity.device_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner();

        assert_eq!(
            manager
                .assess_vault_connect(&tsify::Tsify::into_ts(&StorageConnection::Local)?)
                .await
                .expect("local assessment succeeds"),
            VaultAccessStatus::NewVault
        );
        manager.restore_local_after_provider_assessment().await?;
        assert_eq!(manager.storage.mode(), StorageMode::Local);

        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn genesis_key_helpers_cover_simple_and_sentinel_architectures() -> Result<(), NookError> {
        let identity = nook_core::DeviceIdentity::generate()?;
        let mut simple = NookVaultManager::new();
        simple.initialize_genesis_vault(&identity)?;
        assert!(!simple.vault.secrets_key.is_empty());
        assert!(!simple.vault.members_key.is_empty());
        assert!(
            simple
                .stored_records_snapshot()
                .iter()
                .any(|record| matches!(
                    (record).classify(),
                    Ok(nook_core::VaultMetaRecord::Auth(..))
                ))
        );
        assert!(
            simple
                .stored_records_snapshot()
                .iter()
                .any(|record| record.key.as_str().starts_with("member:"))
        );

        let mut sentinel = NookVaultManager::new();
        sentinel.vault.architecture = nook_core::VaultArchitecture::sentinel_personal(
            nook_core::DeviceMode::Standard,
            nook_core::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 3.into(),
                ready_participants: 0.into(),
            },
        );
        sentinel.initialize_genesis_vault(&identity)?;
        assert!(!sentinel.vault.secrets_key.is_empty());
        assert!(!sentinel.vault.members_key.is_empty());
        assert!(
            !sentinel
                .stored_records_snapshot()
                .iter()
                .any(|record| matches!(
                    (record).classify(),
                    Ok(nook_core::VaultMetaRecord::Auth(..))
                ))
        );
        assert!(
            sentinel
                .stored_records_snapshot()
                .iter()
                .any(|record| record.key.as_str().starts_with("member:"))
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn connect_fresh_local_bootstraps_genesis_and_can_be_assessed()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.device.id = identity.device_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner();
        let local = tsify::Tsify::into_ts(&StorageConnection::Local)?;

        manager.connect_fresh(&local).await?;
        assert!(manager.vault.meta.secrets.is_empty());
        assert!(!manager.vault.store_id.is_empty());
        assert!(manager.event_log.enabled);

        let mut resumed = NookVaultManager::new();
        resumed.device.id = identity.device_id().as_str().to_owned();
        resumed.device.identity_private_key = identity.secret_string().into_inner();
        let status = resumed
            .assess_vault_connect(&local)
            .await
            .expect("resumed local assessment succeeds");
        assert_ne!(status, VaultAccessStatus::NewVault);

        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn connect_existing_local_content_rejects_legacy_without_event_log()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.device.id = identity.device_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.prepare_storage(&StorageConnection::Local).await?;

        assert!(matches!(
            manager
                .connect_existing_content(&identity, "legacy vault content")
                .await,
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired
            ))
        ));
        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn locked_assessment_uses_event_membership_despite_a_thin_cache()
    -> Result<(), crate::NookRejection> {
        let mut owner = NookVaultManager::new();
        owner.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        owner.set_test_device_identity(&identity);
        owner.initialize_genesis_vault(&identity)?;
        owner.initialize_empty().await?;

        let mut manager = NookVaultManager::new();
        manager.vault.store_id.clone_from(&owner.vault.store_id);
        manager.persist_projection_cache().await?;
        manager.set_test_device_identity(&nook_core::DeviceIdentity::generate()?);
        let local = tsify::Tsify::into_ts(&StorageConnection::Local)?;
        assert_eq!(
            manager.assess_vault_connect(&local).await?,
            VaultAccessStatus::NeedsEnrollment
        );
        assert!(manager.vault.meta.auth.contains_key(&identity.auth_id()));
        assert!(matches!(
            manager.vault.crypto,
            crate::manager::VaultCryptoState::Locked
        ));
        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn locked_assessment_accepts_cached_membership_only_without_events()
    -> Result<(), crate::NookRejection> {
        let mut owner = NookVaultManager::new();
        owner.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        owner.initialize_genesis_vault(&identity)?;
        let store = StoreId::generate()?;
        owner.vault.store_id = store.to_string();
        owner.persist_projection_cache().await?;

        let mut manager = NookVaultManager::new();
        manager.set_test_device_identity(&identity);
        assert_eq!(
            manager
                .assess_vault_connect_inner(&StorageConnection::Local)
                .await?,
            VaultAccessStatus::Ready
        );
        let event = EventId::from_sha256_hex(&"ab".repeat(32))?;
        NookDatabase::save_event_bytes(crate::EventDbSaveEventBytes {
            store_id: store.as_str(),
            event_id: event.as_str(),
            bytes: b"invalid event",
        })
        .await?;
        assert!(matches!(
            manager
                .assess_vault_connect_inner(&StorageConnection::Local)
                .await,
            Err(NookError::Event(nook_core::EventError::ParseStoredEvent(_)))
        ));
        assert!(matches!(
            manager.vault.crypto,
            crate::manager::VaultCryptoState::Locked
        ));
        manager.delete_local_browser_data().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn initialize_empty_local_session_persists_a_ready_event_log()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::DeviceIdentity::generate()?;
        manager.device.id = identity.device_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.initialize_genesis_vault(&identity)?;

        manager.initialize_empty().await?;
        assert!(manager.vault.meta.secrets.is_empty());
        assert!(!manager.vault.store_id.is_empty());
        assert!(manager.event_log.enabled);
        assert!(!manager.vault.last_synced_content.is_empty());

        manager.delete_local_browser_data().await?;
        Ok(())
    }
}

impl NookVaultManager {
    /// Return a session to local storage after a provider assessment is
    /// rejected. The rejected provider must not remain the destination for
    /// later local event-log outbox entries.
    async fn restore_local_after_provider_assessment(&mut self) -> Result<(), NookError> {
        self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
            .await?;
        self.sync_outbox = SyncOutbox::Unbound;
        Ok(())
    }

    async fn assess_vault_connect_inner(
        &mut self,
        connection: &StorageConnection,
    ) -> Result<VaultAccessStatus, NookError> {
        self.prepare_storage(connection).await?;
        let identity = self.ensure_device_identity()?;
        if self.storage.mode() != StorageMode::Local {
            self.sync_events_from_current_provider().await?;
            if !self.vault.store_id.is_empty() && self.event_log_has_events().await? {
                let status = VaultAccessStatus::from(VaultMetaState::assess_connect_access(
                    AssessConnectAccessRequest {
                        records: &self.stored_records_snapshot(),
                        identity: &identity,
                    },
                )?);
                drop(
                    self.status
                        .tx
                        .send(format!("ASSESS_{}_{}", self.storage.mode(), status)),
                );
                return Ok(status);
            }
            return Ok(VaultAccessStatus::RemoteMissing);
        }
        let mut remote_content_missing = false;
        let content = self
            .fetch_vault_content(&mut remote_content_missing)
            .await?;

        if content.trim().is_empty() {
            self.vault.last_synced_content.clear();
            return Ok(VaultAccessStatus::NewVault);
        }

        // First boot for this session — adopt the remote vault metadata.
        self.capture_vault_metadata(&content)?;
        self.vault.last_synced_content = content.clone();
        // Prefer event-log membership when the local vault has events. A locked
        // import can leave a thin projection cache that would otherwise look like
        // a brand-new vault and skip NeedsEnrollment.
        let status = match self.local_event_snapshot().await? {
            LocalEventSnapshot::Empty => {
                nook_core::VaultContent::new(&content).access_status(&identity)?
            }
            LocalEventSnapshot::Recorded(store) => {
                let graph = store.load_graph(&self.vault.store_id)?;
                self.apply_event_membership(&graph)?;
                VaultAccessStatus::from(VaultMetaState::assess_connect_access(
                    AssessConnectAccessRequest {
                        records: &self.stored_records_snapshot(),
                        identity: &identity,
                    },
                )?)
            }
        };
        drop(
            self.status
                .tx
                .send(format!("ASSESS_{}_{}", self.storage.mode(), status)),
        );
        tracing::info!(
            scope = "wasm-connect",
            status = %status,
            storage = %connection.mode(),
            "assess_vault_connect"
        );
        Ok(status)
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Return the typed, core-owned connect status for the selected provider.
    /// A provider whose vault folder holds another vault's events stops being
    /// this session's storage, so later local events never queue for it.
    pub async fn assess_vault_connect(
        &mut self,
        connection: &tsify::Ts<NookStorageConnection>,
    ) -> Result<nook_core::VaultAccessStatus, crate::NookRejection> {
        let connection = connection.decode()?;
        let assessed = self.assess_vault_connect_inner(&connection).await;
        if let Err(NookError::Refusal(nook_core::Refusal::VaultFolderHoldsAnotherVault)) = &assessed
        {
            self.restore_local_after_provider_assessment().await?;
        }
        assessed.map_err(Into::into)
    }

    // Connects to storage (loads, decrypts, and updates session state).
    // Secrets are read afterwards through paged queries, so opening never
    // decrypts every record.
    pub async fn connect(
        &mut self,
        connection: &tsify::Ts<NookStorageConnection>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        self.connect_internal(&connection, nook_core::VaultGenesisIntent::DetectExisting)
            .await
            .map_err(Into::into)
    }

    /// Replace storage with a fresh genesis vault for this device.
    pub async fn connect_fresh(
        &mut self,
        connection: &tsify::Ts<NookStorageConnection>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        self.connect_internal(&connection, nook_core::VaultGenesisIntent::ForceFresh)
            .await
            .map_err(Into::into)
    }

    async fn connect_internal(
        &mut self,
        connection: &StorageConnection,
        genesis_intent: nook_core::VaultGenesisIntent,
    ) -> Result<(), NookError> {
        drop(self.status.tx.send("CONNECT_START".to_owned()));
        tracing::info!(
            scope = "wasm-connect",
            storage = %connection.mode(),
            force_genesis = matches!(genesis_intent, nook_core::VaultGenesisIntent::ForceFresh),
            "connect started"
        );
        self.prepare_storage(connection).await?;
        let identity = self.ensure_device_identity()?;

        let (content, remote_content_missing) = self.load_connect_content().await?;

        // First boot for this session — adopt the remote unlock mode so
        // the mode-aware branches below see the right variant.
        if !content.trim().is_empty() {
            self.capture_vault_metadata(&content)?;
        }

        let event_log_only_remote = self
            .discover_event_log_only_remote(genesis_intent, &content)
            .await?;

        let use_genesis = if event_log_only_remote {
            false
        } else {
            nook_core::VaultContent::new(&content).requires_genesis(genesis_intent)?
        };

        let completed_genesis = if use_genesis {
            SimpleGenesisProgress::pending(self.bootstrap_genesis_connect(&identity).await?)
        } else if event_log_only_remote {
            self.connect_event_log_only_remote(&identity).await?;
            SimpleGenesisProgress::NotPending
        } else if !content.trim().is_empty() {
            self.connect_existing_content(&identity, &content).await?;
            SimpleGenesisProgress::NotPending
        } else {
            SimpleGenesisProgress::NotPending
        };

        if use_genesis || remote_content_missing {
            self.flush_event_outbox().await?;
            drop(self.status.tx.send("GITHUB_INIT_SUCCESS".to_owned()));
        }

        self.purge_legacy_plaintext_search_catalog().await?;
        if let Err(error) = self.resume_pending_security_epoch_rotation(&identity).await {
            self.reset_vault_session();
            return Err(error);
        }
        VerifiedVaultAccessFlow::Connect
            .complete(Ok(()), identity.device_id(), &self.vault.store_id)
            .await?;
        let pending_cleanup = match match completed_genesis {
            SimpleGenesisProgress::Pending(completed) => {
                Ok(SimpleGenesisProgress::Pending(completed))
            }
            SimpleGenesisProgress::NotPending => {
                PendingSimpleGenesis::load_for_store(&self.vault.store_id).await
            }
        } {
            Ok(pending) => pending,
            Err(error) => {
                self.reset_vault_session();
                return Err(error);
            }
        };
        if let Err(error) = self
            .complete_connected_identity(&identity, pending_cleanup)
            .await
        {
            self.reset_vault_session();
            return Err(error);
        }
        drop(self.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-connect",
            storage = %connection.mode(),
            genesis = use_genesis,
            secrets = self.vault.meta.secrets.len(),
            "connect complete"
        );
        Ok(())
    }

    async fn connect_existing_content(
        &mut self,
        identity: &nook_core::DeviceIdentity,
        content: &str,
    ) -> Result<(), NookError> {
        if self.event_log_has_events().await? || self.ensure_event_log_mode().await? {
            self.event_log.enabled = true;
            let cache = match NookDatabase::load_from_indexed_db().await? {
                VaultSnapshotLookup::Stored(cache) if !cache.trim().is_empty() => cache,
                VaultSnapshotLookup::Stored(_) | VaultSnapshotLookup::NotStored => {
                    content.to_owned()
                }
            };
            match self.load_stored_vault_or_sentinel_ceremony(&cache, identity) {
                Ok(LoadedVault {
                    meta,
                    secrets_key,
                    members_key,
                    ..
                }) => {
                    self.apply_vault_keys(secrets_key.as_str(), members_key.as_str())?;
                    self.vault.meta = meta;
                    self.capture_vault_metadata(&cache)?;
                    self.sync_events_from_current_provider().await?;
                    self.apply_event_projection_to_session().await?;
                    Ok(())
                }
                Err(err)
                    if nook_core::NookFailure::from(&err).recovery_kind()
                        == nook_core::VaultRecoveryErrorKind::SentinelCeremonyRequired =>
                {
                    self.prepare_sentinel_ceremony_session(&cache)?;
                    Err(err)
                }
                Err(err) => Err(err),
            }
        } else {
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ))
        }
    }

    async fn load_connect_content(&mut self) -> Result<(String, bool), NookError> {
        if self.storage.mode() != StorageMode::Local {
            self.sync_events_from_current_provider().await?;
            return Ok((String::new(), false));
        }

        let mut remote_content_missing = false;
        let content = self
            .fetch_vault_content(&mut remote_content_missing)
            .await?;
        Ok((content, remote_content_missing))
    }

    async fn bootstrap_genesis_connect(
        &mut self,
        identity: &nook_core::DeviceIdentity,
    ) -> Result<identity_record::PendingSimpleGenesis, NookError> {
        let pending = self
            .initialize_genesis_vault_with_identity(identity)
            .await?;
        if let Err(error) = self.bootstrap_simple_event_log_genesis(&pending).await {
            self.reset_vault_session();
            return Err(error);
        }
        self.maybe_sync_self_into_roster(identity)?;
        self.event_log.enabled = true;
        self.persist_projection_cache().await?;
        Ok(pending)
    }

    async fn discover_event_log_only_remote(
        &mut self,
        genesis_intent: nook_core::VaultGenesisIntent,
        content: &str,
    ) -> Result<bool, NookError> {
        if matches!(genesis_intent, nook_core::VaultGenesisIntent::ForceFresh)
            || !content.trim().is_empty()
            || self.storage.mode() == StorageMode::Local
        {
            return Ok(false);
        }
        self.sync_events_from_current_provider().await?;
        Ok(!self.vault.store_id.is_empty() && self.event_log_has_events().await?)
    }

    async fn connect_event_log_only_remote(
        &mut self,
        identity: &nook_core::DeviceIdentity,
    ) -> Result<(), NookError> {
        let records = self.stored_records_snapshot();
        match VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
            records: &records,
            identity,
        })? {
            ConnectAccessStatus::Ready => {}
            ConnectAccessStatus::JoinPending => {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::EnrollmentPending,
                ));
            }
            ConnectAccessStatus::NeedsEnrollment => {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::EnrollmentRequired,
                ));
            }
        }
        let projection = self.serialize_current_projection_yaml()?;
        match self.load_stored_vault_or_sentinel_ceremony(&projection, identity) {
            Ok(loaded) => {
                let LoadedVault {
                    meta,
                    secrets_key,
                    members_key,
                } = loaded;
                self.apply_vault_keys(secrets_key.as_str(), members_key.as_str())?;
                self.vault.meta = meta;
                self.event_log.enabled = true;
                self.apply_event_projection_to_session().await?;
                self.persist_projection_cache().await?;
                drop(self.status.tx.send("DECRYPT_SUCCESS".to_owned()));
                Ok(())
            }
            Err(err)
                if nook_core::NookFailure::from(&err).recovery_kind()
                    == nook_core::VaultRecoveryErrorKind::SentinelCeremonyRequired =>
            {
                self.prepare_sentinel_ceremony_session(&projection)?;
                Err(err)
            }
            Err(err) => Err(err),
        }
    }
}
