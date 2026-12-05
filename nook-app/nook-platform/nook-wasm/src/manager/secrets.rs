//! Secret CRUD + small utility methods (search, password / id generation,
//! status-channel poll).

use super::NookVaultManager;
use crate::NookError;
use crate::TypedInput;
use crate::{NookSecretPage, NookSecretRecord, NookSecretTypeFilter, NookTotpCode};
use nook_core::{
    SecretId, SecretValue, StorageConnection, StorageMode, StoredRecordPayload, SymmetricKey,
    VaultOperation,
};
use wasm_bindgen::JsError;
use wasm_bindgen::prelude::wasm_bindgen;

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod causal_tests;
mod event_log;
pub use event_log::*;
mod passkey_details;
mod provider_vault_request;
mod secret_history;
mod secret_import;

pub(super) struct SecretReplacementInput {
    pub old_id: String,
    pub new_id: String,
    pub secret_type: nook_core::SecretType,
    pub data: String,
    pub verification: SecretProjectionVerification,
}

pub(super) enum SecretProjectionVerification {
    None,
    AuthenticatorBackupCodes {
        intended: zeroize::Zeroizing<Vec<String>>,
        reviewed: zeroize::Zeroizing<Vec<String>>,
        mode: nook_core::BackupCodeAttachMode,
    },
}

impl NookVaultManager {
    pub(super) async fn replace_secret_with_projection_verification(
        &mut self,
        input: SecretReplacementInput,
    ) -> Result<(), JsError> {
        drop(self.status.tx.send("REPLACE_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            )
            .into());
        }
        let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
        let mut typed_value = SecretValue::from_yaml_str(input.secret_type, &input.data)?;
        let identity_fingerprint = typed_value.identity_fingerprint(&secrets_key)?;
        let fingerprint = typed_value.fingerprint(&secrets_key)?;
        typed_value.zeroize_plaintext();
        let crypto = self.vault.crypto.get()?;
        // Admission can still fail if another tab writes first. Keep the live
        // projection intact until the durable append succeeds.
        let validated_new = SecretId::parse(&input.new_id)?;
        let validated_old = SecretId::parse(&input.old_id)?;
        let mut staged = nook_core::VaultMetaState::default();
        for id in [&validated_old, &validated_new] {
            if let Some(row) = self.vault.meta.secrets.get(id) {
                staged.secrets.insert(id.clone(), row.clone());
            }
        }
        let replacement = nook_core::ReplaceSecretInput {
            old_id: &input.old_id,
            new_id: &input.new_id,
            secret_type: input.secret_type,
            data_yaml: &input.data,
        };
        match input.verification {
            SecretProjectionVerification::None => {
                nook_core::EncryptedSecretSession {
                    state: &mut staged,
                    crypto,
                }
                .prepare(&replacement)?
                .commit();
            }
            SecretProjectionVerification::AuthenticatorBackupCodes {
                intended,
                reviewed,
                mode,
            } => {
                nook_core::EncryptedSecretSession {
                    state: &mut staged,
                    crypto,
                }
                .prepare_verified(&nook_core::VerifiedAuthenticatorReplacementInput {
                    replacement,
                    intended_backup_codes: intended.as_slice(),
                    reviewed_backup_codes: reviewed.as_slice(),
                    mode,
                })?
                .commit();
            }
        }
        let ciphertext = staged
            .secrets
            .get(&validated_new)
            .map(|(_, payload)| payload.as_str().to_owned())
            .ok_or_else(|| {
                NookError::Database("Replacement ciphertext was not prepared.".to_owned())
            })?;
        self.append_vault_operations(vec![VaultOperation::SecretReplaced {
            old_id: validated_old,
            new_secret: nook_core::EncryptedSecretPayload::from_armored(
                &validated_new,
                input.secret_type,
                &ciphertext,
                identity_fingerprint,
                fingerprint,
            ),
        }])
        .await?;
        drop(self.status.tx.send("READY".to_owned()));
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    pub fn filter_secrets(&self, query: &str) -> Result<Vec<NookSecretRecord>, JsError> {
        let mut records = self.get_records()?;
        records.retain(|record| record.matches_search(query));
        Ok(records)
    }

    #[wasm_bindgen]
    pub async fn prepare_secret_search_js(&mut self) -> Result<(), JsError> {
        self.prepare_secret_search_catalog()
            .await
            .map_err(Into::into)
    }

    #[allow(clippy::needless_pass_by_value)]
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects `query_prepared_secret_page_js` paging values through JavaScript Number scalars"
        )
    )]
    pub async fn query_prepared_secret_page_js(
        &mut self,
        query: &str,
        secret_type_filter: NookSecretTypeFilter,
        offset: u32,
        limit: u32,
    ) -> Result<NookSecretPage, JsError> {
        // The default vault view uses an empty query, but it still decrypts
        // records below. Restore the session key before either the default or
        // search path reads the page after a provider/session transition.
        self.ensure_vault_crypto_from_cache().await?;
        if !query.trim().is_empty() {
            self.prepare_secret_search_catalog().await?;
        }
        self.query_secret_page_js(query, secret_type_filter, offset, limit)
    }

    #[allow(clippy::needless_pass_by_value)]
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects `query_secret_page_js` paging values through JavaScript Number scalars"
        )
    )]
    pub fn query_secret_page_js(
        &self,
        query: &str,
        secret_type_filter: NookSecretTypeFilter,
        offset: u32,
        limit: u32,
    ) -> Result<NookSecretPage, JsError> {
        Ok(NookSecretPage::from_core(self.query_secret_page(
            query,
            secret_type_filter.to_core(),
            offset,
            limit,
        )?)?)
    }

    /// Decrypt one full record only after an explicit reveal or secret-value copy.
    #[wasm_bindgen]
    pub fn decrypt_secret_js(&self, id: &str) -> Result<NookSecretRecord, JsError> {
        let crypto = self.vault.crypto.get()?;
        let id = SecretId::from_vault_record(id);
        let record =
            nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).decrypt(&id)?;
        tracing::info!(
            scope = "wasm-secrets",
            action = "decrypt-secret",
            secret_id = %id,
            "secret plaintext exposed on demand"
        );
        Ok(NookSecretRecord::from_record(record))
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `current_authenticator_code` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn current_authenticator_code(
        &self,
        id: &str,
        unix_seconds: u32,
    ) -> Result<NookTotpCode, JsError> {
        let crypto = self.vault.crypto.get()?;
        let id = SecretId::from_vault_record(id);
        let mut record =
            nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).decrypt(&id)?;
        let code = if let SecretValue::Authenticator(value) = &record.data {
            value.current_code(u64::from(unix_seconds).into())?
        } else {
            record.zeroize_plaintext();
            return Err(NookError::Database(
                "Requested secret is not an authenticator item.".to_owned(),
            )
            .into());
        };
        record.zeroize_plaintext();
        Ok(NookTotpCode::from_core(code, u64::from(unix_seconds)))
    }

    /// Prefixed secret item id (`secret_{token}`).
    pub fn generate_secret_id(&self) -> Result<String, JsError> {
        Ok(nook_core::SecretId::generate()?.to_string())
    }

    /// Compact random token (11 chars, base64url) without a type prefix.
    pub fn generate_id(&self) -> Result<String, JsError> {
        Ok(nook_core::CompactToken::generate()?.to_string())
    }

    // Expose status channel stream to Svelte client
    pub async fn next_status(&self) -> Result<String, JsError> {
        let msg = self
            .status
            .rx
            .recv_async()
            .await
            .map_err(|e| NookError::Channel(format!("Receive error: {}", e)))?;
        Ok(msg)
    }

    /// Drain all queued status messages without blocking.
    ///
    /// Unlike `next_status`, this never awaits, so it does not hold the
    /// wasm-bindgen borrow across a pending future (which would block every
    /// `&mut self` call like `connect` / `sync_vault_from_storage`).
    #[wasm_bindgen]
    pub fn drain_status_log(&self) -> Vec<String> {
        let mut messages = Vec::new();
        while let Ok(message) = self.status.rx.try_recv() {
            messages.push(message);
        }
        messages
    }

    /// Check whether this device can decrypt the vault before attempting connect.
    // Add a secret
    pub async fn add_secret(
        &mut self,
        id: String,
        secret_type: nook_core::SecretType,
        data: String,
    ) -> Result<(), JsError> {
        drop(self.status.tx.send("ADD_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            )
            .into());
        }
        let id = nook_core::SecretId::parse(&id)?;
        SecretValue::validate_secret_data(&data)?;
        let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
        let mut typed_value = SecretValue::from_yaml_str(secret_type, &data)?;
        let identity_fingerprint = typed_value.identity_fingerprint(&secrets_key)?;
        let fingerprint = typed_value.fingerprint(&secrets_key)?;
        typed_value.zeroize_plaintext();

        let armored = self.vault.crypto.get()?.encrypt_value(&data)?;
        let ciphertext = armored.as_str().to_owned();
        self.vault.meta.secrets.insert(
            id.clone(),
            (
                secret_type,
                StoredRecordPayload::from_trusted(ciphertext.clone()),
            ),
        );
        self.vault.mark_search_catalog_dirty();

        self.append_vault_operations(vec![VaultOperation::SecretCreated {
            secret: nook_core::EncryptedSecretPayload::from_armored(
                &id,
                secret_type,
                &ciphertext,
                identity_fingerprint,
                fingerprint,
            ),
        }])
        .await?;
        drop(self.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-secrets",
            action = "add",
            id = %id,
            secret_type = ?secret_type,
            count = self.vault.meta.secrets.len(),
            "secret added"
        );
        Ok(())
    }

    // Replace a secret (new id + payload, single save)
    pub async fn replace_secret(
        &mut self,
        old_id: String,
        new_id: String,
        secret_type: nook_core::SecretType,
        data: String,
    ) -> Result<(), JsError> {
        self.replace_secret_with_projection_verification(SecretReplacementInput {
            old_id,
            new_id,
            secret_type,
            data,
            verification: SecretProjectionVerification::None,
        })
        .await
    }

    #[wasm_bindgen]
    pub async fn merge_remote_joins_from_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<Vec<crate::NookJoinRequest>, JsError> {
        let connection = connection.decode()?;
        let restore_local = self.storage.mode() == StorageMode::Local;
        self.prepare_storage_preserving_vault_metadata(&connection)
            .await?;
        self.sync_events_from_current_provider().await?;
        if restore_local {
            self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                .await?;
        }
        Ok(self.pending_joins()?)
    }

    #[wasm_bindgen]
    pub async fn flush_event_outbox_for_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<(), JsError> {
        let connection = connection.decode()?;
        let restore_local = self.storage.mode() == StorageMode::Local;
        let flush_result = async {
            self.prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            self.flush_event_outbox().await
        }
        .await;
        self.finish_event_outbox_provider_flush(flush_result, restore_local)
            .await
    }

    #[wasm_bindgen]
    pub async fn sync_event_log_for_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<(), JsError> {
        let connection = connection.decode()?;
        self.prepare_storage_preserving_vault_metadata(&connection)
            .await?;
        self.sync_events_from_current_provider().await?;
        self.flush_event_outbox().await?;
        Ok(())
    }

    #[wasm_bindgen]
    pub async fn sync_local_folder_provider_js(
        &mut self,
        handle_id: &str,
    ) -> Result<String, JsError> {
        self.sync_local_folder_provider(handle_id)
            .await
            .map_err(Into::into)
    }

    /// Sync one saved local-folder row.
    #[wasm_bindgen]
    pub async fn sync_local_folder_provider_row_js(
        &mut self,
        provider: &tsify::Ts<nook_core::StorageProvider>,
    ) -> Result<String, JsError> {
        let provider = provider.decode()?;
        let nook_core::StoredProvider::LocalFolder(folder) = &provider.provider else {
            return Err(JsError::new("The provider is not a local folder."));
        };
        self.sync_local_folder_provider(folder.handle_id.as_str())
            .await
            .map_err(Into::into)
    }

    // Delete a secret
    pub async fn delete_secret(&mut self, id: String) -> Result<(), JsError> {
        drop(self.status.tx.send("DELETE_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        let id = nook_core::SecretId::parse(&id)?;
        self.append_vault_operations(vec![VaultOperation::SecretDeleted {
            secret_id: id.clone(),
        }])
        .await?;
        drop(self.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-secrets",
            action = "delete",
            id = %id,
            count = self.vault.meta.secrets.len(),
            "secret deleted"
        );
        Ok(())
    }

    #[wasm_bindgen]
    pub async fn resolve_projection_conflict(
        &mut self,
        observed: crate::NookReplacementConflict,
        chosen_secret_id: String,
    ) -> Result<(), JsError> {
        let chosen_id = SecretId::parse(&chosen_secret_id)?;
        // The opaque snapshot binds the exact event-to-secret map and the heads
        // observed by the user. Never infer rejection of a newly arrived branch.
        self.vault.crypto.get()?;
        if !self.event_log.observes(observed.heads())
            || !self.list_projection_conflicts().await?.contains(&observed)
        {
            return Err(NookError::Database(
                "Vault changed before the event could commit.".to_owned(),
            )
            .into());
        }
        let old_id = SecretId::parse(&observed.old_secret_id())?;
        let candidates = observed.candidate_secret_ids();
        if !candidates
            .iter()
            .any(|candidate| candidate == chosen_id.as_str())
        {
            return Err(NookError::Database(
                "Chosen secret is not part of this replacement conflict.".to_owned(),
            )
            .into());
        }
        let rejected_secret_ids = candidates
            .into_iter()
            .filter(|candidate| candidate != chosen_id.as_str())
            .map(|id| SecretId::parse(&id))
            .collect::<Result<Vec<_>, _>>()?;
        let resolution = VaultOperation::SecretConflictResolved {
            old_id,
            chosen_secret_id: chosen_id,
            rejected_secret_ids,
        };
        self.activate_event_log_mode().await?;
        self.append_observed_operations(vec![resolution], observed.into_heads())
            .await?;
        Ok(())
    }
}

impl NookVaultManager {
    async fn finish_event_outbox_provider_flush(
        &mut self,
        flush_result: Result<(), NookError>,
        restore_local: bool,
    ) -> Result<(), JsError> {
        let flush_result = flush_result.map_err(|error| JsError::new(&error.to_string()));
        let restore_result = if restore_local {
            self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                .await
                .map_err(|error| JsError::new(&error.to_string()))
        } else {
            Ok(())
        };
        match (flush_result, restore_result) {
            (Err(flush_error), _) => Err(flush_error),
            (Ok(()), Err(restore_error)) => Err(restore_error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use nook_core::{
        AgeArmoredCiphertext, EventPublicationDestination, LocalEventBytes, VaultKeys,
    };
    use wasm_bindgen_test::*;

    /// WASM-side contract for file-sync reconnect after offline concurrent creates
    /// of the same login identity: both records survive; passwords are not merged.
    /// Full multi-provider scenario coverage lives in
    /// `nook-core/tests/event_log_file_sync_replication.rs`.
    #[wasm_bindgen_test]
    fn concurrent_same_identity_logins_both_survive_after_event_union() -> anyhow::Result<()> {
        use nook_core::{
            EncryptedSecretPayload, LoginSecret, SecretId, SecretType, SecretValue,
            SigningIdentity, StoreId, VaultCrypto, VaultEventSession, VaultOperation,
        };
        use std::collections::BTreeSet;

        const TS: &str = "2026-06-28T00:00:00Z";

        fn append_login(
            mut session: VaultEventSession,
            crypto: &VaultCrypto,
            secrets_key: &nook_core::SymmetricKey,
            secret_id: &str,
            password: &str,
        ) -> anyhow::Result<VaultEventSession> {
            let value = SecretValue::Login(LoginSecret {
                website_url: "https://login-a-1.example.com".to_owned(),
                username: "alice".to_owned(),
                password: password.to_owned(),
                notes: String::new(),
            });
            let identity = value.identity_fingerprint(secrets_key)?;
            let version = value.fingerprint(secrets_key)?;
            let ciphertext = crypto.encrypt_value(value.to_yaml()?.as_str())?;
            match session.append_operations(nook_core::VaultEventAppend {
                operations: vec![VaultOperation::SecretCreated {
                    secret: EncryptedSecretPayload::from_armored(
                        &SecretId::from_vault_record(secret_id),
                        SecretType::Login,
                        ciphertext.as_str(),
                        identity,
                        version,
                    ),
                }],
                created_at: TS,
                destination: EventPublicationDestination::Provider("local-folder"),
            }) {
                Ok(outcome) => {
                    session = outcome.session;
                    Ok(outcome.event_id)
                }
                Err(rejected) => {
                    session = rejected.session;
                    Err(rejected.cause)
                }
            }?;
            Ok(session)
        }

        let keys = VaultKeys::generate()?;
        let store_id = StoreId::generate()?;
        let (signing, signing_seed) = SigningIdentity::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;

        let mut device_a = VaultEventSession::new(
            store_id.to_string(),
            signing.clone(),
            signing_seed.clone().into_inner(),
        );
        match device_a.append_operations(nook_core::VaultEventAppend {
            operations: vec![VaultOperation::VaultImported {
                source_content_hash: nook_auth2::Sha256Hex::from_trusted("0".repeat(64)),
                secrets: Vec::new(),
            }],
            created_at: TS,
            destination: EventPublicationDestination::Provider("local-folder"),
        }) {
            Ok(outcome) => {
                device_a = outcome.session;
                Ok(outcome.event_id)
            }
            Err(rejected) => {
                device_a = rejected.session;
                Err(rejected.cause)
            }
        }?;

        let mut device_b =
            VaultEventSession::new(store_id.to_string(), signing, signing_seed.into_inner());
        let genesis_events: Vec<_> = device_a
            .store
            .event_ids()
            .into_iter()
            .filter_map(|id| match device_a.store.get_bytes(&id) {
                LocalEventBytes::Stored(bytes) => Some((id, bytes.into())),
                LocalEventBytes::UnknownEvent => None,
            })
            .collect();
        match device_b.union_remote(&genesis_events) {
            Ok(outcome) => {
                device_b = outcome;
                Ok(())
            }
            Err(rejected) => {
                device_b = rejected.session;
                Err(rejected.cause)
            }
        }?;

        let shared_head = device_a.heads[0].clone();
        // Disconnect: each device appends offline from the same head.
        device_a.heads = vec![shared_head.clone()];
        device_a = append_login(
            device_a,
            &crypto,
            &keys.secrets_key,
            "secret_logina1aaaa",
            "password-from-device-a",
        )?;
        device_b.heads = vec![shared_head];
        device_b = append_login(
            device_b,
            &crypto,
            &keys.secrets_key,
            "secret_logina1bbbb",
            "password-from-device-b",
        )?;

        // Reconnect via file-sync style set-union.
        let a_events: Vec<_> = device_a
            .store
            .event_ids()
            .into_iter()
            .filter_map(|id| match device_a.store.get_bytes(&id) {
                LocalEventBytes::Stored(bytes) => Some((id, bytes.into())),
                LocalEventBytes::UnknownEvent => None,
            })
            .collect();
        let b_events: Vec<_> = device_b
            .store
            .event_ids()
            .into_iter()
            .filter_map(|id| match device_b.store.get_bytes(&id) {
                LocalEventBytes::Stored(bytes) => Some((id, bytes.into())),
                LocalEventBytes::UnknownEvent => None,
            })
            .collect();
        match device_a.union_remote(&b_events) {
            Ok(outcome) => {
                device_a = outcome;
                Ok(())
            }
            Err(rejected) => {
                device_a = rejected.session;
                Err(rejected.cause)
            }
        }?;
        device_b
            .union_remote(&a_events)
            .map_err(|rejected| rejected.cause)?;

        let graph = device_a.store.load_graph(device_a.store_id.as_str())?;
        let projection = device_a.project()?;
        let live = projection.live_secrets(&graph);
        assert_eq!(live.len(), 2);
        assert!(!projection.has_blocking_conflicts());

        let mut passwords = BTreeSet::new();
        for record in live.values() {
            let plaintext =
                crypto.decrypt_value(&AgeArmoredCiphertext::parse(record.value.as_str())?)?;
            let value = SecretValue::from_yaml_str(SecretType::Login, plaintext.as_str())?;
            let SecretValue::Login(login) = value else {
                panic!("expected login");
            };
            passwords.insert(login.password);
        }
        assert_eq!(
            passwords,
            BTreeSet::from([
                "password-from-device-a".to_owned(),
                "password-from-device-b".to_owned(),
            ])
        );

        let identities: BTreeSet<_> = projection
            .secrets
            .values()
            .filter(|secret| secret.is_live(&graph))
            .map(|secret| secret.identity_fingerprint.as_str().to_owned())
            .collect();
        assert_eq!(identities.len(), 1, "same login identity on both records");
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod projection_tests {
    use super::*;
    use nook_core::{AuthenticatorSecret, DeviceIdentity, LoginSecret, SecretType, SecretValue};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn js<T>(result: Result<T, JsError>) -> anyhow::Result<T> {
        result.map_err(|error| anyhow::anyhow!("{error:?}"))
    }

    #[wasm_bindgen_test]
    fn empty_secret_session_exposes_safe_helpers() {
        let manager = NookVaultManager::new();
        assert!(manager.filter_secrets("fixture").is_err());
        assert!(manager.decrypt_secret_js("secret_missing").is_err());
        assert!(
            manager
                .current_authenticator_code("secret_missing", 1_750_000_000)
                .is_err()
        );
        assert!(
            manager
                .generate_secret_id()
                .is_ok_and(|secret_id| secret_id.starts_with("secret_"))
        );
        assert!(
            manager
                .generate_id()
                .is_ok_and(|generated_id| generated_id.len() == 11)
        );
        assert!(manager.status.tx.send("FIRST".to_owned()).is_ok());
        assert!(manager.status.tx.send("SECOND".to_owned()).is_ok());
        assert_eq!(
            manager.drain_status_log(),
            vec!["FIRST".to_owned(), "SECOND".to_owned()]
        );
        assert!(manager.drain_status_log().is_empty());
    }

    #[wasm_bindgen_test]
    async fn secret_crud_projection_and_status_paths_round_trip() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        js(manager.delete_local_browser_data().await)?;
        let identity = DeviceIdentity::generate()?;
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();

        let original_id = js(manager.generate_secret_id())?;
        let original_data = SecretValue::Login(LoginSecret {
            website_url: "https://example.com/login".to_owned(),
            username: "alice".to_owned(),
            password: "first-password".to_owned(),
            notes: "coverage fixture".to_owned(),
        })
        .to_yaml()?
        .into_inner();
        js(manager
            .add_secret(original_id.clone(), SecretType::Login, original_data)
            .await)?;
        assert!(
            manager
                .vault
                .meta
                .secrets
                .keys()
                .any(|id| id.to_string() == original_id)
        );
        assert_eq!(
            manager.drain_status_log(),
            vec!["ADD_SECRET_START".to_owned(), "READY".to_owned()]
        );

        let filtered = js(manager.filter_secrets("alice"))?;
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].username(), "alice");
        let decrypted = js(manager.decrypt_secret_js(&original_id))?;
        assert_eq!(decrypted.password(), "first-password");
        assert_eq!(decrypted.notes(), "coverage fixture");
        assert!(
            manager
                .current_authenticator_code(&original_id, 1_750_000_000)
                .is_err()
        );

        let mut page = js(manager.query_secret_page_js("", NookSecretTypeFilter::Login, 0, 10))?;
        assert_eq!(page.total(), 1);
        assert_eq!(page.offset(), 0);
        assert_eq!(page.limit(), 10);
        let items = page.take_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id(), original_id);

        let replacement_id = js(manager.generate_secret_id())?;
        let replacement_data = SecretValue::Login(LoginSecret {
            website_url: "https://example.com/replaced".to_owned(),
            username: "alice".to_owned(),
            password: "second-password".to_owned(),
            notes: String::new(),
        })
        .to_yaml()?
        .into_inner();
        js(manager
            .replace_secret(
                original_id.clone(),
                replacement_id.clone(),
                SecretType::Login,
                replacement_data,
            )
            .await)?;
        assert!(manager.decrypt_secret_js(&original_id).is_err());
        assert_eq!(
            js(manager.decrypt_secret_js(&replacement_id))?.password(),
            "second-password"
        );
        js(manager.delete_secret(replacement_id.clone()).await)?;
        assert!(manager.decrypt_secret_js(&replacement_id).is_err());
        assert_eq!(
            manager.drain_status_log(),
            vec![
                "REPLACE_SECRET_START".to_owned(),
                "READY".to_owned(),
                "DELETE_SECRET_START".to_owned(),
                "READY".to_owned(),
            ]
        );
        js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn authenticator_projection_search_and_totp_paths_round_trip() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        js(manager.delete_local_browser_data().await)?;
        let identity = DeviceIdentity::generate()?;
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();

        let secret_id = js(manager.generate_secret_id())?;
        let authenticator = AuthenticatorSecret::from_otpauth_uri(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        let data = SecretValue::Authenticator(authenticator)
            .to_yaml()?
            .into_inner();
        js(manager
            .add_secret(secret_id.clone(), SecretType::Authenticator, data)
            .await)?;
        assert!(
            manager
                .vault
                .meta
                .secrets
                .keys()
                .any(|id| id.to_string() == secret_id)
        );

        let code = js(manager.current_authenticator_code(&secret_id, 1_750_000_000))?;
        assert_eq!(code.code().len(), 6);
        assert_eq!(code.period(), 30);
        assert!(code.seconds_remaining() <= code.period());
        assert!(code.expires_at_unix_seconds() > 1_750_000_000.0);

        let mut prepared = js(manager
            .query_prepared_secret_page_js(
                "alice@example.com",
                NookSecretTypeFilter::Authenticator,
                0,
                1,
            )
            .await)?;
        assert_eq!(prepared.total(), 1);
        assert_eq!(prepared.offset(), 0);
        assert_eq!(prepared.limit(), 1);
        assert_eq!(prepared.take_items().len(), 1);

        let mut filtered =
            js(manager.query_secret_page_js("missing", NookSecretTypeFilter::All, 0, 10))?;
        assert_eq!(filtered.total(), 0);
        assert!(filtered.take_items().is_empty());

        js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod outbox_browser_tests {
    use super::*;
    use crate::manager::PreparedProvider;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn flush_event_outbox_propagates_github_403_and_restores_local_storage()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.storage.provider =
            PreparedProvider::github_fixture("TEST-ONLY-token", "owner/repo")?;
        let forbidden = crate::GitHubStorageClient::github_api_failure(
            reqwest::StatusCode::FORBIDDEN,
            "GitHub event write failed with status 403 Forbidden".to_owned(),
        );
        assert!(matches!(
            &forbidden,
            NookError::GitHub(message) if message.contains("403 Forbidden")
        ));

        let result = manager
            .finish_event_outbox_provider_flush(Err(forbidden), true)
            .await;

        assert!(result.is_err());
        assert_eq!(manager.storage.mode(), StorageMode::Local);
        Ok(())
    }
}
