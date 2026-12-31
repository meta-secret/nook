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

mod keyring_completion;

use super::event_log::LocalEventSnapshot;
use super::verified_access::VerifiedVaultAccessFlow;
use super::{NookVaultManager, SyncOutbox, VaultNameState};
use crate::KeyringDbEnsureLocalKeyringForAppKey;
use crate::NookDatabase;
use crate::TypedInput;
use crate::conversion::LoadedVault;
use crate::storage::keyring::SimpleGenesisProgress;

use crate::storage::keyring::{PendingSimpleGenesis, SimpleGenesisCompletion};

use crate::storage::keyring;
use crate::{NookError, NookStorageConnection};
use nook_core::{AssessConnectAccessRequest, NookFailure, VaultMetaState, VaultRecoveryErrorKind};
use nook_core::{ConnectAccessStatus, StorageConnection, StorageMode, VaultAccessStatus};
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
    use nook_core::ProviderSecretText;
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use nook_core::{EventId, MessageKey, StoreId};
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use nook_i18n::keys;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    async fn a_403_from_the_server_rejects_the_assessment_as_a_refused_key() -> anyhow::Result<()> {
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::test_fixtures::WasmFixture;
        use js_sys::Reflect;
        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", "127.0.0.1:8333", 403)])
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let connection = StorageConnection::S3 {
            connection: WasmFixture::s3_connection()?,
        };
        let mut manager = NookVaultManager::new();
        let identity = nook_core::AppKey::generate()?;
        manager.device.id = identity.app_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        let connection = connection.encode()?;
        let Err(failure) = manager.assess_vault_connect(&connection).await else {
            anyhow::bail!("a refused key fails the assessment");
        };

        let report =
            NookFailure::from(&failure).report(MessageKey::from(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::from(keys::ErrorsKey::S3KeyAccessDenied)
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
            provider: (&manager.storage.provider).into(),
            connection: StorageConnection::GoogleDrive {
                token: ProviderSecretText::try_from("rejected-token".to_owned())?,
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
        let identity = nook_core::AppKey::generate()?;
        manager.device.id = identity.app_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();

        assert_eq!(
            manager
                .assess_vault_connect(&tsify::Tsify::into_ts(&StorageConnection::Local)?)
                .await
                .expect("local assessment succeeds"),
            VaultAccessStatus::NewVault
        );
        manager.restore_local_after_provider_assessment().await?;
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::Local);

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
        let identity = nook_core::AppKey::generate()?;
        let mut simple = NookVaultManager::new();
        simple.initialize_genesis_vault(&identity)?;
        assert!(simple.vault.crypto.keys().is_ok());
        assert!(
            simple
                .stored_records_snapshot()
                .iter()
                .any(|record| matches!(
                    nook_core::VaultMetaRecord::try_from(record),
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
        assert!(sentinel.vault.crypto.keys().is_ok());
        assert!(
            !sentinel
                .stored_records_snapshot()
                .iter()
                .any(|record| matches!(
                    nook_core::VaultMetaRecord::try_from(record),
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
        let identity = nook_core::AppKey::generate()?;
        manager.protect_test_identity(&identity).await?;
        let local = tsify::Tsify::into_ts(&StorageConnection::Local)?;

        manager.connect_fresh(&local).await?;
        assert!(manager.vault.meta.secrets.is_empty());
        assert!(!manager.vault.store_id.is_empty());
        assert!(manager.event_log.enabled);

        let mut resumed = NookVaultManager::new();
        resumed.device.id = identity.app_id().as_str().to_owned();
        resumed.device.identity_private_key = identity.secret_string().into_inner().into();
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
    async fn connect_existing_local_content_rejects_content_without_event_log()
    -> Result<(), crate::NookRejection> {
        let mut manager = NookVaultManager::new();
        manager.delete_local_browser_data().await?;
        let identity = nook_core::AppKey::generate()?;
        manager.device.id = identity.app_id().as_str().to_owned();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        manager.prepare_storage(&StorageConnection::Local).await?;

        assert!(matches!(
            manager.connect_current_event_log(&identity).await,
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
        let identity = nook_core::AppKey::generate()?;
        owner.protect_test_identity(&identity).await?;
        owner.initialize_genesis_vault(&identity)?;
        owner.initialize_empty().await?;

        let mut manager = NookVaultManager::new();
        manager.vault.store_id.clone_from(&owner.vault.store_id);
        manager.persist_projection_cache().await?;
        manager.set_test_app_key(&nook_core::AppKey::generate()?);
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
    async fn locked_assessment_rejects_cached_membership_without_events()
    -> Result<(), crate::NookRejection> {
        let mut owner = NookVaultManager::new();
        owner.delete_local_browser_data().await?;
        let identity = nook_core::AppKey::generate()?;
        owner.initialize_genesis_vault(&identity)?;
        let store = StoreId::generate()?;
        owner.vault.store_id = store.to_string();
        owner.persist_projection_cache().await?;

        let mut manager = NookVaultManager::new();
        manager.set_test_app_key(&identity);
        assert!(matches!(
            manager
                .assess_vault_connect_inner(&StorageConnection::Local)
                .await,
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired
            ))
        ));
        let event = EventId::from_sha256_hex(&"ab".repeat(32))?;
        NookDatabase::install_corrupt_event_fixture(crate::EventDbSaveEventBytes {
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
        let identity = nook_core::AppKey::generate()?;
        manager.protect_test_identity(&identity).await?;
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
        let identity = self.unlocked_app_key()?;
        if StorageMode::from(&self.storage) != StorageMode::Local {
            self.sync_events_from_current_provider().await?;
            if !self.vault.store_id.is_empty() && self.event_log_has_events().await? {
                let status = VaultAccessStatus::from(VaultMetaState::assess_connect_access(
                    AssessConnectAccessRequest {
                        records: &self.stored_records_snapshot(),
                        identity: &identity,
                    },
                )?);
                drop(self.status.tx.send(format!(
                    "ASSESS_{}_{}",
                    StorageMode::from(&self.storage),
                    status
                )));
                return Ok(status);
            }
            return Ok(VaultAccessStatus::RemoteMissing);
        }
        let content = self.fetch_local_vault_content().await?;

        if content.trim().is_empty() {
            self.vault.last_synced_content.clear();
            return Ok(VaultAccessStatus::NewVault);
        }

        // First boot for this session — adopt the remote vault metadata.
        self.capture_vault_metadata(&content)?;
        self.vault.last_synced_content = content.clone();
        // Only the durable event graph can establish current membership.
        let status = match self.local_event_snapshot().await? {
            LocalEventSnapshot::Empty => {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::VaultEventLogRequired,
                ));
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
        drop(self.status.tx.send(format!(
            "ASSESS_{}_{}",
            StorageMode::from(&self.storage),
            status
        )));
        tracing::info!(
            scope = "wasm-connect",
            status = %status,
            storage = %StorageMode::from(connection),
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
            storage = %StorageMode::from(connection),
            force_genesis = matches!(genesis_intent, nook_core::VaultGenesisIntent::ForceFresh),
            "connect started"
        );
        self.prepare_storage(connection).await?;
        let identity = self.unlocked_app_key()?;

        let has_content = if StorageMode::from(&self.storage) == StorageMode::Local {
            let content = self.fetch_local_vault_content().await?;
            if content.trim().is_empty() {
                false
            } else {
                self.capture_vault_metadata(&content)?;
                true
            }
        } else {
            self.sync_events_from_current_provider().await?;
            false
        };

        let use_genesis = matches!(genesis_intent, nook_core::VaultGenesisIntent::ForceFresh)
            || (!has_content && !self.event_log_has_events().await?);
        let completed_genesis = if use_genesis {
            SimpleGenesisProgress::from(self.bootstrap_genesis_connect(&identity).await?)
        } else {
            self.connect_current_event_log(&identity).await?;
            SimpleGenesisProgress::NotPending
        };

        if use_genesis {
            self.flush_event_outbox().await?;
            drop(self.status.tx.send("GITHUB_INIT_SUCCESS".to_owned()));
        }

        if let Err(error) = self.resume_pending_security_epoch_rotation(&identity).await {
            self.reset_vault_session();
            return Err(error);
        }
        VerifiedVaultAccessFlow::Connect
            .complete(Ok(()), identity.app_id(), &self.vault.store_id)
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
            .complete_connected_keyring(&identity, pending_cleanup)
            .await
        {
            self.reset_vault_session();
            return Err(error);
        }
        drop(self.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-connect",
            storage = %StorageMode::from(connection),
            genesis = use_genesis,
            secrets = self.vault.meta.secrets.len(),
            "connect complete"
        );
        Ok(())
    }

    async fn bootstrap_genesis_connect(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<keyring::PendingSimpleGenesis, NookError> {
        let pending = self.initialize_genesis_vault_with_keyring(identity).await?;
        if let Err(error) = self.bootstrap_simple_event_log_genesis(&pending).await {
            self.reset_vault_session();
            return Err(error);
        }
        self.apply_event_projection_to_session().await?;
        self.event_log.enabled = true;
        self.persist_projection_cache().await?;
        Ok(pending)
    }

    async fn connect_current_event_log(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<(), NookError> {
        let LocalEventSnapshot::Recorded(store) = self.local_event_snapshot().await? else {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultEventLogRequired,
            ));
        };
        let graph = store.load_graph(&self.vault.store_id)?;
        self.apply_event_membership(&graph)?;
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
                self.apply_vault_keys(nook_core::VaultKeys {
                    secrets_key,
                    members_key,
                })?;
                self.vault.meta = meta;
                self.event_log.enabled = true;
                self.apply_loaded_event_projection(&graph)?;
                self.persist_projection_cache().await?;
                drop(self.status.tx.send("DECRYPT_SUCCESS".to_owned()));
                Ok(())
            }
            Err(err)
                if VaultRecoveryErrorKind::from(&NookFailure::from(&err))
                    == VaultRecoveryErrorKind::SentinelCeremonyRequired =>
            {
                self.prepare_sentinel_ceremony_session(&projection)?;
                Err(err)
            }
            Err(err) => Err(err),
        }
    }
}
