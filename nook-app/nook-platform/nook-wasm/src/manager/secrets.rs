//! Secret CRUD + small utility methods (search, password / id generation).

use super::{NookVaultManager, PreparedProvider};
use crate::NookError;
use crate::TypedInput;
use crate::{NookSecretPage, NookSecretRecord, NookSecretTypeFilter, NookTotpCode};
use nook_core::{SecretId, SecretValue, StorageConnection, VaultOperation};
use wasm_bindgen::prelude::wasm_bindgen;

mod event_log;
pub use event_log::*;
mod passkey_details;
mod provider_vault_request;
mod resolution;
mod secret_history;
mod secret_import;

pub(super) use nook_core::{SecretAdditionInput, SecretReplacementInput};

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
            .can_create_secret_with_records(&self.stored_records_snapshot()?)
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            ));
        }
        let secrets_key = &self.vault.crypto.keys()?.secrets_key;
        let replacement = input.fingerprint(secrets_key)?;
        let operation = replacement.stage(&nook_core::ReplacementProjection {
            live: &self.vault.meta,
            crypto: self.vault.crypto.get()?,
        })?;
        self.append_vault_operations(vec![operation]).await?;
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
        Ok(NookSecretPage::try_from(self.query_secret_page(
            query,
            secret_type_filter.into(),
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
        Ok(NookSecretRecord::from(record))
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
            id: id.into(),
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
        drop(self.status.tx.send("ADD_SECRET_START".to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot()?)
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret creation.".to_owned(),
            ));
        }
        let addition = nook_core::AdmittedSecretAddition::try_from(input)?;
        let secrets_key = &self.vault.crypto.keys()?.secrets_key;
        let prepared = addition.fingerprint(secrets_key)?;
        let secret = prepared.seal(self.vault.crypto.get()?)?;
        drop(addition);
        let id = secret.id.clone();
        let secret_type = secret.secret_type;
        self.append_vault_operations(vec![VaultOperation::SecretCreated { secret }])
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
            new_id: new_id.into(),
            content: nook_core::SecretReplacementContent::Ordinary {
                old_id: old_id.into(),
                secret_type,
                data: data.into(),
            },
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
        let visit = ProviderVisit::from(&mut *self);
        visit
            .manager
            .prepare_storage_preserving_vault_metadata(&connection)
            .await?;
        visit.manager.sync_events_from_current_provider().await?;
        visit.restore().await?;
        Ok(self.pending_joins()?)
    }

    #[wasm_bindgen]
    pub async fn flush_event_outbox_for_provider(
        &mut self,
        connection: &tsify::Ts<crate::NookStorageConnection>,
    ) -> Result<(), crate::NookRejection> {
        let connection = connection.decode()?;
        let visit = ProviderVisit::from(self);
        let result = async {
            visit
                .manager
                .prepare_storage_preserving_vault_metadata(&connection)
                .await?;
            visit.manager.flush_event_outbox().await
        }
        .await;
        visit.finish_flush(result).await.map_err(Into::into)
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

enum PreviousStorage {
    ThisBrowser,
    Remote,
}

/// Keep the restoration decision tied to the manager that switched providers.
struct ProviderVisit<'a> {
    manager: &'a mut NookVaultManager,
    previous: PreviousStorage,
}

impl<'a> From<&'a mut NookVaultManager> for ProviderVisit<'a> {
    fn from(manager: &'a mut NookVaultManager) -> Self {
        let previous = match &manager.storage.provider {
            PreparedProvider::ThisBrowser => PreviousStorage::ThisBrowser,
            PreparedProvider::Remote(_) => PreviousStorage::Remote,
        };
        Self { manager, previous }
    }
}

impl ProviderVisit<'_> {
    async fn restore(self) -> Result<(), NookError> {
        match self.previous {
            PreviousStorage::ThisBrowser => {
                self.manager
                    .prepare_storage_preserving_vault_metadata(&StorageConnection::Local)
                    .await
            }
            PreviousStorage::Remote => Ok(()),
        }
    }

    async fn finish_flush(self, result: Result<(), NookError>) -> Result<(), NookError> {
        // Always restore after flushing. A write failure takes precedence.
        match (result, self.restore().await) {
            (Err(operation), Err(restore)) => Err(super::ManagerError::ProviderReturn {
                operation: Box::new(operation),
                restore: Box::new(restore),
            }
            .into()),
            (Ok(()), result) | (result, Ok(())) => result,
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod projection_tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, AuthenticatorSecret, LoginSecret, SecretPayloadYaml, SecretReplacementContent,
        SecretType, SecretValue,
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
        let identity = AppKey::generate();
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
        }))?;
        manager
            .add_secret_inner(SecretAdditionInput {
                id: original_id.clone().into(),
                secret_type: SecretType::Login,
                data: original_data,
            })
            .await?;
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
        }))?;
        manager
            .replace_secret_with_projection_verification(SecretReplacementInput {
                new_id: replacement_id.clone().into(),
                content: SecretReplacementContent::Ordinary {
                    old_id: original_id.clone().into(),
                    secret_type: SecretType::Login,
                    data: replacement_data,
                },
            })
            .await?;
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
        let identity = AppKey::generate();
        manager.protect_test_identity(&identity).await?;
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();

        let secret_id = WasmFixture::js(manager.generate_secret_id())?;
        let authenticator = AuthenticatorSecret::try_from(
            "otpauth://totp/Nook:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Nook",
        )?;
        manager
            .add_secret_inner(SecretAdditionInput {
                id: secret_id.clone().into(),
                secret_type: SecretType::Authenticator,
                data: SecretPayloadYaml::try_from(&SecretValue::Authenticator(authenticator))?,
            })
            .await?;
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
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn flush_event_outbox_propagates_github_403_and_restores_local_storage()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        let visit = ProviderVisit::from(&mut manager);
        visit.manager.storage.provider =
            PreparedProvider::github_fixture("TEST-ONLY-token", "owner/repo")?;
        use crate::storage::provider_request::ProviderRequestExt;
        let forbidden =
            nook_core::GitHubRequest::FileWrite.answered(reqwest::StatusCode::FORBIDDEN);

        let expected = nook_core::NookFailure::from(&forbidden);
        let Err(error) = visit.finish_flush(Err(forbidden)).await else {
            anyhow::bail!("a denied provider write must reject the flush");
        };
        assert_eq!(nook_core::NookFailure::from(&error), expected);
        assert!(matches!(
            manager.storage.provider,
            PreparedProvider::ThisBrowser
        ));
        Ok(())
    }
}
