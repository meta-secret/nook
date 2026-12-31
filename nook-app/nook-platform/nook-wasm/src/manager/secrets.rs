//! Secret CRUD + small utility methods (search, password / id generation).

use super::NookVaultManager;
use crate::NookError;
use crate::TypedInput;
use crate::{NookSecretPage, NookSecretRecord, NookSecretTypeFilter, NookTotpCode};
use nook_core::{SecretId, SecretValue, StorageConnection, StorageMode, VaultOperation};
use wasm_bindgen::prelude::wasm_bindgen;

mod event_log;
pub use event_log::*;
mod passkey_details;
mod provider_vault_request;
mod resolution;
mod secret_history;
mod secret_import;

pub(super) struct SecretAdditionInput {
    pub(super) id: String,
    pub(super) secret_type: nook_core::SecretType,
    pub(super) data: nook_core::SecretPayloadYaml,
}

pub(super) struct SecretReplacementInput {
    pub old_id: String,
    pub new_id: String,
    pub secret_type: nook_core::SecretType,
    pub data: nook_core::SecretPayloadYaml,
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
    ) -> Result<(), NookError> {
        drop(self.status.tx.send("REPLACE_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            ));
        }
        let secrets_key = &self.vault.crypto.keys()?.secrets_key;
        let mut typed_value = SecretValue::from_yaml_str(input.secret_type, input.data.as_str())?;
        let identity_fingerprint = typed_value.identity_fingerprint(secrets_key)?;
        let fingerprint = typed_value.fingerprint(secrets_key)?;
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
            data_yaml: input.data.as_str(),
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
        drop(input.data);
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
    pub fn filter_secrets(
        &self,
        query: &str,
    ) -> Result<Vec<NookSecretRecord>, crate::NookRejection> {
        let mut records = self.get_records()?;
        records.retain(|record| record.matches_search(query));
        Ok(records)
    }

    #[wasm_bindgen]
    pub async fn prepare_secret_search_js(&mut self) -> Result<(), crate::NookRejection> {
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
    ) -> Result<NookSecretPage, crate::NookRejection> {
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
    ) -> Result<NookSecretPage, crate::NookRejection> {
        Ok(NookSecretPage::from_core(self.query_secret_page(
            query,
            secret_type_filter.to_core(),
            offset,
            limit,
        )?)?)
    }

    /// Decrypt one full record only after an explicit reveal or secret-value copy.
    #[wasm_bindgen]
    pub fn decrypt_secret_js(&self, id: &str) -> Result<NookSecretRecord, crate::NookRejection> {
        let crypto = self.vault.crypto.get()?;
        let id = SecretId::parse(id)?;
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
    ) -> Result<NookTotpCode, crate::NookRejection> {
        let crypto = self.vault.crypto.get()?;
        let id = SecretId::parse(id)?;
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
    pub fn generate_secret_id(&self) -> Result<String, crate::NookRejection> {
        Ok(nook_core::SecretId::generate()?.to_string())
    }

    /// Compact random token (11 chars, base64url) without a type prefix.
    pub fn generate_id(&self) -> Result<String, crate::NookRejection> {
        Ok(nook_core::CompactToken::generate()?.to_string())
    }

    /// Check whether this device can decrypt the vault before attempting connect.
    // Add a secret
    pub async fn add_secret(
        &mut self,
        id: String,
        secret_type: nook_core::SecretType,
        data: String,
    ) -> Result<(), crate::NookRejection> {
        self.add_secret_inner(SecretAdditionInput {
            id,
            secret_type,
            data: data.into(),
        })
        .await
        .map_err(Into::into)
    }
}

impl NookVaultManager {
    pub(super) async fn add_secret_inner(
        &mut self,
        input: SecretAdditionInput,
    ) -> Result<(), NookError> {
        let SecretAdditionInput {
            id,
            secret_type,
            data,
        } = input;
        drop(self.status.tx.send("ADD_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            ));
        }
        let id = nook_core::SecretId::parse(&id)?;
        SecretValue::validate_secret_data(data.as_str())?;
        let secrets_key = &self.vault.crypto.keys()?.secrets_key;
        let mut typed_value = SecretValue::from_yaml_str(secret_type, data.as_str())?;
        let identity_fingerprint = typed_value.identity_fingerprint(secrets_key)?;
        let fingerprint = typed_value.fingerprint(secrets_key)?;
        typed_value.zeroize_plaintext();

        let armored = self.vault.crypto.get()?.encrypt_value(data.as_str())?;
        drop(data);
        self.append_vault_operations(vec![VaultOperation::SecretCreated {
            secret: nook_core::EncryptedSecretPayload::from_armored(
                &id,
                secret_type,
                armored.as_str(),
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
}

#[wasm_bindgen]
impl NookVaultManager {
    // Replace a secret (new id + payload, single save)
    pub async fn replace_secret(
        &mut self,
        old_id: String,
        new_id: String,
        secret_type: nook_core::SecretType,
        data: String,
    ) -> Result<(), crate::NookRejection> {
        self.replace_secret_with_projection_verification(SecretReplacementInput {
            old_id,
            new_id,
            secret_type,
            data: data.into(),
            verification: SecretProjectionVerification::None,
        })
        .await
        .map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn merge_remote_joins_from_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<Vec<crate::NookJoinRequest>, crate::NookRejection> {
        let connection = connection.decode()?;
        let restore_local = StorageMode::from(&self.storage) == StorageMode::Local;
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
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        let restore_local = StorageMode::from(&self.storage) == StorageMode::Local;
        let flush_result = async {
            self.prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            self.flush_event_outbox().await
        }
        .await;
        self.finish_event_outbox_provider_flush(flush_result, restore_local)
            .await
            .map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn sync_event_log_for_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        self.prepare_storage_preserving_vault_metadata(&connection)
            .await?;
        self.pull_for_publication().await?;
        self.flush_event_outbox().await?;
        Ok(())
    }

    #[wasm_bindgen]
    pub async fn sync_local_folder_provider_js(
        &mut self,
        handle_id: &str,
    ) -> Result<String, crate::NookRejection> {
        self.sync_local_folder_provider(handle_id)
            .await
            .map_err(Into::into)
    }

    /// Sync one saved local-folder row.
    #[wasm_bindgen]
    pub async fn sync_local_folder_provider_row_js(
        &mut self,
        provider: &tsify::Ts<nook_core::StorageProvider>,
    ) -> Result<String, crate::NookRejection> {
        let provider = provider.decode()?;
        let nook_core::StoredProvider::LocalFolder(folder) = &provider.provider else {
            return Err(NookError::invariant("The provider is not a local folder.").into());
        };
        self.sync_local_folder_provider(folder.handle_id.as_str())
            .await
            .map_err(Into::into)
    }

    // Delete a secret
    pub async fn delete_secret(&mut self, id: String) -> Result<(), crate::NookRejection> {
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
}

impl NookVaultManager {
    async fn finish_event_outbox_provider_flush(
        &mut self,
        flush_result: Result<(), NookError>,
        restore_local: bool,
    ) -> Result<(), NookError> {
        let restore_result = if restore_local {
            self.prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                .await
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
        AgeArmoredCiphertext, EventPublicationDestination, LocalEventBytes, SecretPayloadYaml,
        VaultKeys,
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
            let ciphertext = crypto.encrypt_value(SecretPayloadYaml::try_from(&value)?.as_str())?;
            match session.append_operations(nook_core::VaultEventAppend {
                operations: vec![VaultOperation::SecretCreated {
                    secret: EncryptedSecretPayload::from_armored(
                        &SecretId::parse(secret_id)?,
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
        let (signing, _) = SigningIdentity::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;

        let mut device_a = VaultEventSession::new(store_id.to_string(), signing.clone());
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

        let mut device_b = VaultEventSession::new(store_id.to_string(), signing);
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
            let SecretValue::Login(mut login) = value else {
                panic!("expected login");
            };
            passwords.insert(std::mem::take(&mut login.password));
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
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, AuthenticatorSecret, LoginSecret, SecretPayloadYaml, SecretType, SecretValue,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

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
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let identity = AppKey::generate()?;
        manager.protect_test_identity(&identity).await?;
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();

        let original_id = WasmFixture::js(manager.generate_secret_id())?;
        let original_data = SecretPayloadYaml::try_from(&SecretValue::Login(LoginSecret {
            website_url: "https://example.com/login".to_owned(),
            username: "alice".to_owned(),
            password: "first-password".to_owned(),
            notes: "coverage fixture".to_owned(),
        }))?
        .into_inner();
        WasmFixture::js(
            manager
                .add_secret(original_id.clone(), SecretType::Login, original_data)
                .await,
        )?;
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

        let filtered = WasmFixture::js(manager.filter_secrets("alice"))?;
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].username(), "alice");
        let decrypted = WasmFixture::js(manager.decrypt_secret_js(&original_id))?;
        assert_eq!(decrypted.password(), "first-password");
        assert_eq!(decrypted.notes(), "coverage fixture");
        assert!(
            manager
                .current_authenticator_code(&original_id, 1_750_000_000)
                .is_err()
        );

        let mut page =
            WasmFixture::js(manager.query_secret_page_js("", NookSecretTypeFilter::Login, 0, 10))?;
        assert_eq!(page.total(), 1);
        assert_eq!(page.offset(), 0);
        assert_eq!(page.limit(), 10);
        let items = page.take_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id(), original_id);

        let replacement_id = WasmFixture::js(manager.generate_secret_id())?;
        let replacement_data = SecretPayloadYaml::try_from(&SecretValue::Login(LoginSecret {
            website_url: "https://example.com/replaced".to_owned(),
            username: "alice".to_owned(),
            password: "second-password".to_owned(),
            notes: String::new(),
        }))?
        .into_inner();
        WasmFixture::js(
            manager
                .replace_secret(
                    original_id.clone(),
                    replacement_id.clone(),
                    SecretType::Login,
                    replacement_data,
                )
                .await,
        )?;
        assert!(manager.decrypt_secret_js(&original_id).is_err());
        assert_eq!(
            WasmFixture::js(manager.decrypt_secret_js(&replacement_id))?.password(),
            "second-password"
        );
        WasmFixture::js(manager.delete_secret(replacement_id.clone()).await)?;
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
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn authenticator_projection_search_and_totp_paths_round_trip() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let identity = AppKey::generate()?;
        manager.protect_test_identity(&identity).await?;
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();

        let secret_id = WasmFixture::js(manager.generate_secret_id())?;
        let authenticator = AuthenticatorSecret::try_from(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        let data =
            SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))?.into_inner();
        WasmFixture::js(
            manager
                .add_secret(secret_id.clone(), SecretType::Authenticator, data)
                .await,
        )?;
        assert!(
            manager
                .vault
                .meta
                .secrets
                .keys()
                .any(|id| id.to_string() == secret_id)
        );

        let code = WasmFixture::js(manager.current_authenticator_code(&secret_id, 1_750_000_000))?;
        assert_eq!(code.code().len(), 6);
        assert_eq!(code.period(), 30);
        assert!(code.seconds_remaining() <= code.period());
        assert!(code.expires_at_unix_seconds() > 1_750_000_000.0);

        let mut prepared = WasmFixture::js(
            manager
                .query_prepared_secret_page_js(
                    "alice@example.com",
                    NookSecretTypeFilter::Authenticator,
                    0,
                    1,
                )
                .await,
        )?;
        assert_eq!(prepared.total(), 1);
        assert_eq!(prepared.offset(), 0);
        assert_eq!(prepared.limit(), 1);
        assert_eq!(prepared.take_items().len(), 1);

        let mut filtered = WasmFixture::js(manager.query_secret_page_js(
            "missing",
            NookSecretTypeFilter::All,
            0,
            10,
        ))?;
        assert_eq!(filtered.total(), 0);
        assert!(filtered.take_items().is_empty());

        WasmFixture::js(manager.delete_local_browser_data().await)?;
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
        use crate::storage::provider_request::ProviderRequestExt;
        let forbidden =
            nook_core::GitHubRequest::FileWrite.answered(reqwest::StatusCode::FORBIDDEN);

        let result = manager
            .finish_event_outbox_provider_flush(Err(forbidden), true)
            .await;

        assert!(result.is_err());
        assert_eq!(StorageMode::from(&manager.storage), StorageMode::Local);
        Ok(())
    }
}
