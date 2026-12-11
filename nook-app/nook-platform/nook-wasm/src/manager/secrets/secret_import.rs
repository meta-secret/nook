#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
use super::NookVaultManager;
use crate::manager::search_catalog::extension_hint::{
    ImportedSearchCatalogHintSource, NookEncryptedSearchCatalogHint,
};
use crate::{NookError, NookImportResult};
use nook_core::BitwardenExportAccess;
use nook_core::{
    ApplePasswordsExportInput, DashlaneExport, GoogleAuthenticatorMigrationInput,
    OnePasswordExport, PasswordManagerExport, PasswordManagerSource, ProtonPassImportInput,
};
use nook_core::{ChromePasswordsCsvInput, LastPassCsvInput};
use nook_core::{SecretImportUnsupportedRecordCount, SymmetricKey, VaultOperation, VaultType};
#[cfg(all(test, feature = "browser-wasm-tests"))]
use nook_i18n::keys;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

mod preparation;
mod proton_crypto;
use preparation::{
    CoalescedSecretImport, ImportPreparation, ImportSearchCatalog, PreparedSecretImport,
};
use proton_crypto::ProtonPassCrypto;

#[derive(Clone, Copy)]
pub(super) enum SecretImportSource {
    ApplePasswords,
    Bitwarden,
    ChromePasswords,
    Dashlane,
    GoogleAuthenticator,
    KeePassXc,
    Keeper,
    LastPass,
    OnePassword,
    ProtonPass,
}

impl SecretImportSource {
    const fn status(self) -> &'static str {
        match self {
            Self::ApplePasswords => "IMPORT_APPLE_PASSWORDS_START",
            Self::Bitwarden => "IMPORT_BITWARDEN_START",
            Self::ChromePasswords => "IMPORT_CHROME_PASSWORDS_START",
            Self::Dashlane => "IMPORT_DASHLANE_START",
            Self::GoogleAuthenticator => "IMPORT_GOOGLE_AUTHENTICATOR_START",
            Self::KeePassXc => "IMPORT_KEEPASSXC_START",
            Self::Keeper => "IMPORT_KEEPER_START",
            Self::LastPass => "IMPORT_LASTPASS_START",
            Self::OnePassword => "IMPORT_ONEPASSWORD_START",
            Self::ProtonPass => "IMPORT_PROTON_PASS_START",
        }
    }

    const fn action(self) -> &'static str {
        match self {
            Self::ApplePasswords => "import-apple-passwords",
            Self::Bitwarden => "import-bitwarden",
            Self::ChromePasswords => "import-chrome-passwords",
            Self::Dashlane => "import-dashlane",
            Self::GoogleAuthenticator => "import-google-authenticator",
            Self::KeePassXc => "import-keepassxc",
            Self::Keeper => "import-keeper",
            Self::LastPass => "import-lastpass",
            Self::OnePassword => "import-onepassword",
            Self::ProtonPass => "import-proton-pass",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::ApplePasswords => "Safari / Apple Passwords",
            Self::Bitwarden => "Bitwarden",
            Self::ChromePasswords => "Chrome passwords",
            Self::Dashlane => "Dashlane",
            Self::GoogleAuthenticator => "Google Authenticator",
            Self::KeePassXc => "KeePassXC",
            Self::Keeper => "Keeper",
            Self::LastPass => "LastPass",
            Self::OnePassword => "1Password",
            Self::ProtonPass => "Proton Pass",
        }
    }
}

impl NookVaultManager {
    // An integer WASM parameter would wrap File.size at 4 GiB before Rust
    // could reject the file. Decode a safe integer without truncation.
    fn checked_export_length(size: f64) -> Result<usize, serde_wasm_bindgen::Error> {
        serde_wasm_bindgen::from_value(size.into())
    }

    async fn import_csv_or_kdbx(
        &mut self,
        source: PasswordManagerSource,
        export: Zeroizing<Vec<u8>>,
        password: Zeroizing<String>,
    ) -> Result<NookImportResult, NookError> {
        let plan = PasswordManagerExport {
            source,
            bytes: export.as_slice(),
            password: password.as_str(),
        }
        .plan()?;
        drop(password);
        drop(export);
        let source = match source {
            PasswordManagerSource::KeePassXc => SecretImportSource::KeePassXc,
            PasswordManagerSource::Keeper => SecretImportSource::Keeper,
        };
        self.commit_secret_import(plan.items, plan.skipped_unsupported, source)
            .await
    }

    pub(super) async fn commit_secret_import(
        &mut self,
        items: Vec<nook_core::SecretValue>,
        skipped_unsupported: SecretImportUnsupportedRecordCount,
        source: SecretImportSource,
    ) -> Result<NookImportResult, NookError> {
        drop(self.status.tx.send(source.status().to_owned()));
        self.ensure_vault_crypto_from_cache().await?;
        if !self
            .vault
            .architecture
            .can_create_secret_with_records(&self.stored_records_snapshot())
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret import.".to_owned(),
            )
            .into());
        }

        let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
        let coalesced = CoalescedSecretImport::new(items, &secrets_key)?;
        let dedup_state = self.live_secret_dedup_state().await?;
        let crypto = self.vault.crypto.get()?;
        let catalog = if self.application.is_simple()
            && self.vault.architecture.vault_type == VaultType::Simple
        {
            ImportSearchCatalog::collecting()
        } else {
            ImportSearchCatalog::Disabled
        };
        let prepared = coalesced
            .prepare(ImportPreparation {
                dedup_state,
                crypto,
                catalog,
            })
            .await?;
        prepared.commit(self, source, skipped_unsupported).await
    }
}

impl PreparedSecretImport {
    async fn commit(
        self,
        manager: &mut NookVaultManager,
        source: SecretImportSource,
        skipped_unsupported: SecretImportUnsupportedRecordCount,
    ) -> Result<NookImportResult, NookError> {
        let Self {
            operations,
            catalog,
            skipped_duplicates,
        } = self;
        let imported = operations
            .iter()
            .filter(|operation| {
                matches!(
                    operation,
                    VaultOperation::SecretCreated { .. } | VaultOperation::SecretReplaced { .. }
                )
            })
            .count();
        if !operations.is_empty() {
            let committed_event = manager.append_vault_operations(operations).await?;
            match catalog {
                ImportSearchCatalog::Collecting { rows, .. } => {
                    manager
                        .create_imported_search_catalog_hint(ImportedSearchCatalogHintSource {
                            committed_event,
                            rows,
                        })
                        .await;
                }
                ImportSearchCatalog::Disabled => {
                    manager.vault.encrypted_search_catalog_hint =
                        NookEncryptedSearchCatalogHint::Absent;
                }
            }
        }
        drop(manager.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-secrets",
            action = source.action(),
            import_source = source.label(),
            imported,
            skipped_unsupported = usize::from(skipped_unsupported),
            skipped_duplicates,
            "Secret import completed"
        );
        Ok(NookImportResult::new(
            imported,
            usize::from(skipped_unsupported),
            skipped_duplicates,
        ))
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Check the size before reading a Proton Pass export.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: checks the browser File.size Number before reading an export"
        )
    )]
    pub fn check_proton_pass_size(size: f64) -> Result<(), crate::NookRejection> {
        ProtonPassImportInput::check_file_size(
            Self::checked_export_length(size)
                .map_err(|_| nook_core::ProtonPassImportError::ExportTooLarge)?,
        )
        .map_err(Into::into)
    }

    /// Bytes needed to distinguish KDBX from CSV.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the Blob.slice prefix length as a Number"
        )
    )]
    #[must_use]
    pub fn password_manager_prefix_length() -> usize {
        PasswordManagerExport::PREFIX_LENGTH
    }

    /// Apply the format-specific bound before allocating the full file.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: consumes a browser Uint8Array prefix and File.size Number"
        )
    )]
    pub fn check_password_manager_size(
        prefix: Vec<u8>,
        size: f64,
    ) -> Result<(), crate::NookRejection> {
        let prefix = Zeroizing::new(prefix);
        PasswordManagerExport::check_file_size(
            &prefix,
            Self::checked_export_length(size)
                .map_err(|_| nook_core::PasswordManagerImportError::CsvTooLarge)?,
        )
        .map_err(Into::into)
    }

    /// Import supported entries from a plaintext or password-protected encrypted
    /// Bitwarden JSON export in one signed event. Exact values already present in
    /// the active vault are not imported again.
    #[wasm_bindgen]
    pub async fn import_bitwarden_json(
        &mut self,
        json: String,
        password: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let json = Zeroizing::new(json);
        let password = Zeroizing::new(password);
        let plan = nook_core::BitwardenExport {
            json: json.as_str(),
            password: BitwardenExportAccess::PasswordProvided(password.as_str()),
        }
        .plan()
        .map_err(|error| NookError::Database(error.to_string()))?;
        drop(password);
        drop(json);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::Bitwarden,
        )
        .await
        .map(|result| result.with_skipped_passkeys(plan.skipped_passkeys))
        .map_err(Into::into)
    }

    /// Import a `KeePassXC` CSV or password-protected KDBX file in one signed event.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_keepassxc` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_keepassxc(
        &mut self,
        export: Vec<u8>,
        password: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        self.import_csv_or_kdbx(
            PasswordManagerSource::KeePassXc,
            Zeroizing::new(export),
            Zeroizing::new(password),
        )
        .await
        .map_err(Into::into)
    }

    /// Import logins and secure notes from a plaintext `LastPass` generic CSV
    /// export in one signed event. The CSV is parsed in memory and never
    /// persisted.
    #[wasm_bindgen]
    pub async fn import_lastpass_csv(
        &mut self,
        csv: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let csv = Zeroizing::new(csv);
        let plan = LastPassCsvInput::new(csv.as_str())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(csv);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::LastPass,
        )
        .await
        .map_err(Into::into)
    }

    /// Import a Keeper CSV or password-protected KDBX file in one signed event.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_keeper` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_keeper(
        &mut self,
        export: Vec<u8>,
        password: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        self.import_csv_or_kdbx(
            PasswordManagerSource::Keeper,
            Zeroizing::new(export),
            Zeroizing::new(password),
        )
        .await
        .map_err(Into::into)
    }

    /// Import supported entries from an unencrypted 1Password 1PUX archive in
    /// one signed event. The archive is parsed in memory and never persisted.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_onepassword_pux` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_onepassword_pux(
        &mut self,
        archive: Vec<u8>,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let archive = Zeroizing::new(archive);
        let plan = OnePasswordExport::from_bytes(archive.as_slice())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(archive);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::OnePassword,
        )
        .await
        .map_err(Into::into)
    }

    /// Import passwords and verification codes from an Apple Passwords CSV or
    /// Safari browsing-data ZIP export in one signed event. The export is
    /// parsed only in memory.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_apple_passwords_export` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_apple_passwords_export(
        &mut self,
        export: Vec<u8>,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let export = Zeroizing::new(export);
        let plan = ApplePasswordsExportInput::from_bytes(export.as_slice())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(export);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::ApplePasswords,
        )
        .await
        .map_err(Into::into)
    }

    /// Import logins from a Chrome-family CSV export in one signed event. The
    /// plaintext CSV is parsed only in memory.
    #[wasm_bindgen]
    pub async fn import_chrome_passwords_csv(
        &mut self,
        csv: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let csv = Zeroizing::new(csv);
        let plan = ChromePasswordsCsvInput::new(csv.as_str())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(csv);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::ChromePasswords,
        )
        .await
        .map_err(Into::into)
    }

    /// Import supported items from an unencrypted Dashlane CSV or CSV ZIP export
    /// in one signed event. The export is parsed only in memory.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_dashlane_export` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_dashlane_export(
        &mut self,
        export: Vec<u8>,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let export = Zeroizing::new(export);
        let plan = DashlaneExport::from_bytes(export.as_slice())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(export);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::Dashlane,
        )
        .await
        .map_err(Into::into)
    }

    /// Import TOTP accounts from one complete Google Authenticator migration
    /// QR batch in one signed event. QR contents are decoded only in memory.
    #[wasm_bindgen]
    pub async fn import_google_authenticator_migration(
        &mut self,
        migration_uris: Vec<String>,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let migration_uris = Zeroizing::new(migration_uris);
        let plan = GoogleAuthenticatorMigrationInput::from_uris(migration_uris.as_slice())
            .plan()
            .map_err(|error| NookError::Database(error.to_string()))?;
        drop(migration_uris);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::GoogleAuthenticator,
        )
        .await
        .map_err(Into::into)
    }

    /// Import a Proton Pass ZIP, PGP or JSON export in one signed event.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `import_proton_pass` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn import_proton_pass(
        &mut self,
        export: Vec<u8>,
        password: String,
    ) -> Result<NookImportResult, crate::NookRejection> {
        let export = Zeroizing::new(export);
        let password = Zeroizing::new(password);
        let plan = ProtonPassImportInput::from_bytes(export.as_slice())
            .plan_with_password(password.as_str(), &ProtonPassCrypto)
            .await?;
        drop(password);
        drop(export);
        self.commit_secret_import(
            plan.items,
            plan.skipped_unsupported,
            SecretImportSource::ProtonPass,
        )
        .await
        .map(|result| result.with_proton_passkey_skips(&plan.passkey_skips))
        .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn import_sources_keep_status_actions_and_labels_aligned() {
        let cases = [
            (
                SecretImportSource::ApplePasswords,
                "IMPORT_APPLE_PASSWORDS_START",
                "import-apple-passwords",
                "Safari / Apple Passwords",
            ),
            (
                SecretImportSource::Bitwarden,
                "IMPORT_BITWARDEN_START",
                "import-bitwarden",
                "Bitwarden",
            ),
            (
                SecretImportSource::ChromePasswords,
                "IMPORT_CHROME_PASSWORDS_START",
                "import-chrome-passwords",
                "Chrome passwords",
            ),
            (
                SecretImportSource::Dashlane,
                "IMPORT_DASHLANE_START",
                "import-dashlane",
                "Dashlane",
            ),
            (
                SecretImportSource::GoogleAuthenticator,
                "IMPORT_GOOGLE_AUTHENTICATOR_START",
                "import-google-authenticator",
                "Google Authenticator",
            ),
            (
                SecretImportSource::KeePassXc,
                "IMPORT_KEEPASSXC_START",
                "import-keepassxc",
                "KeePassXC",
            ),
            (
                SecretImportSource::Keeper,
                "IMPORT_KEEPER_START",
                "import-keeper",
                "Keeper",
            ),
            (
                SecretImportSource::LastPass,
                "IMPORT_LASTPASS_START",
                "import-lastpass",
                "LastPass",
            ),
            (
                SecretImportSource::OnePassword,
                "IMPORT_ONEPASSWORD_START",
                "import-onepassword",
                "1Password",
            ),
            (
                SecretImportSource::ProtonPass,
                "IMPORT_PROTON_PASS_START",
                "import-proton-pass",
                "Proton Pass",
            ),
        ];

        for (source, status, action, label) in cases {
            assert_eq!(source.status(), status);
            assert_eq!(source.action(), action);
            assert_eq!(source.label(), label);
        }
    }
}

#[cfg(test)]
mod prepared_page_tests {
    use super::*;
    use crate::NookSecretTypeFilter;
    use crate::manager::VaultCryptoState;
    use nook_core::DeviceIdentity;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn default_page_restores_crypto_from_the_cached_projection()
    -> Result<(), crate::NookRejection> {
        let identity = DeviceIdentity::generate()?;
        let mut manager = NookVaultManager::new();
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()
            .map_err(NookError::from)?
            .to_string();
        manager.vault.last_synced_content = manager.serialize_current_projection_yaml()?;
        manager.vault.secrets_key.clear();
        manager.vault.members_key.clear();
        manager.vault.crypto = VaultCryptoState::Locked;

        manager
            .query_prepared_secret_page_js("", NookSecretTypeFilter::All, 0, 25)
            .await?;

        assert!(manager.vault.crypto.is_unlocked());
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod secret_import_browser_tests {
    use super::*;
    use crate::NookDatabase;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{DeviceIdentity, SecretValue};
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    async fn ready_manager() -> anyhow::Result<NookVaultManager> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let identity = DeviceIdentity::generate()?;
        manager.device.identity_private_key = identity.secret_string().into_inner();
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager.drain_status_log();
        Ok(manager)
    }

    fn assert_status(manager: &NookVaultManager, source: &str) {
        assert_eq!(
            manager.drain_status_log(),
            vec![format!("{source}_START"), "READY".to_owned()]
        );
    }

    #[wasm_bindgen_test]
    fn import_size_checks_reject_unrepresentable_browser_lengths()
    -> Result<(), crate::NookRejection> {
        let prefix = b"Titl".to_vec();
        assert_eq!(
            NookVaultManager::password_manager_prefix_length(),
            prefix.len()
        );
        NookVaultManager::check_password_manager_size(prefix.clone(), 100.0)?;
        NookVaultManager::check_proton_pass_size(100.0)?;
        for size in [
            -1.0,
            1.5,
            f64::NAN,
            f64::INFINITY,
            4_294_967_296.0,
            4_294_967_300.0,
        ] {
            for result in [
                NookVaultManager::check_proton_pass_size(size),
                NookVaultManager::check_password_manager_size(prefix.clone(), size),
            ] {
                let error = result.expect_err("size cannot be represented by WASM");
                let report = error
                    .failure()
                    .report(nook_core::MessageKey::of(keys::AuthStorageKey::SyncFailed));
                assert_eq!(
                    report.message_key,
                    nook_core::MessageKey::of(keys::PasswordImportKey::ExportTooLarge)
                );
            }
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn import_rejections_hide_parser_details_and_never_start_a_commit() -> anyhow::Result<()>
    {
        let mut manager = ready_manager().await?;
        let malformed = b"fixture title".to_vec();
        for (result, expected) in [
            (
                manager
                    .import_proton_pass(b"-----BEGIN PGP MESSAGE-----".to_vec(), String::new())
                    .await,
                keys::PasswordImportKey::PasswordRequired.as_str(),
            ),
            (
                manager
                    .import_proton_pass(malformed.clone(), "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport.as_str(),
            ),
            (
                manager
                    .import_keeper(malformed.clone(), "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport.as_str(),
            ),
            (
                manager
                    .import_keepassxc(malformed, "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport.as_str(),
            ),
        ] {
            let Err(error) = result else {
                anyhow::bail!("unexpected import of a malformed export");
            };
            let report = error
                .failure()
                .report(nook_core::MessageKey::of(keys::AuthStorageKey::SyncFailed));
            assert_eq!(report.message_key.as_str(), expected);
            assert!(!String::from(error.message()).contains("fixture"));
        }
        assert!(manager.drain_status_log().is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn import_wrappers_commit_duplicate_and_empty_plans() -> anyhow::Result<()> {
        let mut manager = ready_manager().await?;

        let bitwarden = r#"{"items":[{"type":1,"name":"Bitwarden","notes":"recovery","login":{"username":"alice","password":"bitwarden-secret","uris":[{"uri":"https://bitwarden.example"}],"fido2Credentials":[{}]}}]}"#;
        let result = WasmFixture::js(
            manager
                .import_bitwarden_json(bitwarden.to_owned(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_eq!(result.skipped_unsupported(), 1);
        assert_eq!(result.skipped_passkeys(), 1);
        assert_eq!(result.skipped_duplicates(), 0);
        assert_status(&manager, "IMPORT_BITWARDEN");

        let chrome = "name,url,username,password,note\nChrome,https://chrome.example,alice,chrome-secret,notes\n";
        let result = WasmFixture::js(manager.import_chrome_passwords_csv(chrome.to_owned()).await)?;
        assert_eq!(result.imported(), 1);
        assert_eq!(result.skipped_passkeys(), 0);
        assert_status(&manager, "IMPORT_CHROME_PASSWORDS");
        let result = WasmFixture::js(manager.import_chrome_passwords_csv(chrome.to_owned()).await)?;
        assert_eq!(result.imported(), 0);
        assert_eq!(result.skipped_duplicates(), 1);
        assert_status(&manager, "IMPORT_CHROME_PASSWORDS");

        let lastpass = "url,username,password,extra,name,grouping,fav\nhttps://lastpass.example,alice,lastpass-secret,Recovery,LastPass,Personal,1\n";
        let result = WasmFixture::js(manager.import_lastpass_csv(lastpass.to_owned()).await)?;
        assert_eq!(result.imported(), 1);
        assert_status(&manager, "IMPORT_LASTPASS");

        let keepassxc = "Group,Title,Username,Password,URL,Notes\n,Keepass,alice,keepass-secret,https://keepass.example,offline\n";
        let result = WasmFixture::js(
            manager
                .import_keepassxc(keepassxc.as_bytes().to_vec(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_status(&manager, "IMPORT_KEEPASSXC");

        let keeper = "Title,Login,Password,Website Address,Notes\nKeeper,alice,keeper-secret,https://keeper.example,offline\n";
        let result = WasmFixture::js(
            manager
                .import_keeper(keeper.as_bytes().to_vec(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_status(&manager, "IMPORT_KEEPER");

        let apple = "Title,URL,Username,Password\nApple,https://apple.example,alice,apple-secret\n";
        let result = WasmFixture::js(
            manager
                .import_apple_passwords_export(apple.as_bytes().to_vec())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_status(&manager, "IMPORT_APPLE_PASSWORDS");

        let dashlane = "username,title,password,note,url,category,otpSecret\nalice,Dashlane,dashlane-secret,offline,https://dashlane.example,Personal,\n";
        let result = WasmFixture::js(
            manager
                .import_dashlane_export(dashlane.as_bytes().to_vec())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_status(&manager, "IMPORT_DASHLANE");

        let proton = br#"{"vaults":{"test":{"items":[{"data":{"type":"login","metadata":{"name":"Example"},"content":{"itemUsername":"alice","password":"fixture","passkeys":[{},{}]}}}]}}}"#;
        let result = WasmFixture::js(
            manager
                .import_proton_pass(proton.to_vec(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 1);
        assert_eq!(result.skipped_passkeys(), 2);
        assert_eq!(result.skipped_unsupported(), 2);
        let [reason] = result
            .passkey_skips()
            .try_into()
            .map_err(|_| anyhow::anyhow!("expected one reason"))?;
        assert_eq!(
            reason.translation_key(),
            keys::ImportFeedbackKey::PasskeyMalformedEntry.as_str()
        );
        assert_eq!(
            WasmFixture::js(reason.message(nook_core::AppLocale::get_translation_catalog("en")))?,
            "Unreadable passkey entries: 2."
        );
        assert!(reason.message("{}").is_err());
        assert_eq!(WasmFixture::js(reason.count())?, 2);
        assert_status(&manager, "IMPORT_PROTON_PASS");

        let result = WasmFixture::js(
            manager
                .import_proton_pass(br#"{"vaults":{}}"#.to_vec(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 0);
        assert_status(&manager, "IMPORT_PROTON_PASS");

        assert!(
            manager
                .import_google_authenticator_migration(vec!["not-a-migration-uri".to_owned()])
                .await
                .is_err()
        );
        assert!(manager.import_onepassword_pux(Vec::new()).await.is_err());

        WasmFixture::js(manager.delete_local_browser_data().await)?;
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
    async fn composite_personal_items_count_every_produced_record() -> anyhow::Result<()> {
        let mut manager = ready_manager().await?;
        let bitwarden = r#"{"items":[
          {"type":4,"name":"Personal","identity":{"firstName":"Ada","lastName":"Lovelace",
            "address1":"12 Analytical Row","city":"London","passportNumber":"X1234567",
            "licenseNumber":"D1234567"}},
          {"type":4,"name":"Bad","identity":{"firstName":"Ada","email":"not-an-email"}}]}"#;
        let result = WasmFixture::js(
            manager
                .import_bitwarden_json(bitwarden.to_owned(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 4);
        assert_eq!(result.skipped_unsupported(), 1);
        assert_eq!(result.skipped_duplicates(), 0);
        assert_status(&manager, "IMPORT_BITWARDEN");

        let result = WasmFixture::js(
            manager
                .import_bitwarden_json(bitwarden.to_owned(), String::new())
                .await,
        )?;
        assert_eq!(result.imported(), 0);
        assert_eq!(result.skipped_duplicates(), 4);
        assert_status(&manager, "IMPORT_BITWARDEN");

        WasmFixture::js(manager.delete_local_browser_data().await)?;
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
    async fn yielding_import_publishes_one_event_and_retry_only_counts_duplicates()
    -> anyhow::Result<()> {
        use futures_util::future::{Either, select};
        use gloo_timers::future;
        use std::time::Duration;
        let mut manager = ready_manager().await?;
        let store_id = manager.vault.store_id.clone();
        let before = NookDatabase::load_local_event_store(&store_id)
            .await?
            .event_ids();
        manager.ensure_vault_crypto_from_cache().await?;
        let secrets_key = SymmetricKey::parse(&manager.vault.secrets_key)?;
        let dedup_state = manager.live_secret_dedup_state().await?;
        let prepared = {
            let coalesced = CoalescedSecretImport::new(
                (0..33)
                    .map(|index| {
                        SecretValue::SecureNote(nook_core::SecureNoteSecret {
                            title: format!("Batch note {index}"),
                            note: format!("Batch content {index}"),
                        })
                    })
                    .collect(),
                &secrets_key,
            )?;
            let preparation = coalesced.prepare(ImportPreparation {
                dedup_state,
                crypto: manager.vault.crypto.get()?,
                catalog: ImportSearchCatalog::Disabled,
            });
            futures_util::pin_mut!(preparation);
            let browser_task = future::sleep(Duration::ZERO);
            futures_util::pin_mut!(browser_task);
            match select(preparation, browser_task).await {
                Either::Right(((), preparation)) => {
                    // Storage reads finish before this race. Suspending a live
                    // IndexedDB future while observing storage can miss its
                    // transaction completion event.
                    // A yielded import has prepared data in memory only. The
                    // persisted event set is unchanged until its single commit.
                    assert_eq!(
                        NookDatabase::load_local_event_store(&store_id)
                            .await?
                            .event_ids(),
                        before
                    );
                    preparation.await?
                }
                Either::Left(_) => {
                    anyhow::bail!("Import finished before the browser could run a task")
                }
            }
        };
        let result = WasmFixture::js(
            prepared
                .commit(
                    &mut manager,
                    SecretImportSource::Bitwarden,
                    SecretImportUnsupportedRecordCount::default(),
                )
                .await,
        )?;
        assert_eq!(result.imported(), 33);
        let after = NookDatabase::load_local_event_store(&store_id)
            .await?
            .event_ids();
        assert_eq!(after.len(), before.len() + 1);
        let duplicate = WasmFixture::js(
            manager
                .commit_secret_import(
                    (0..33)
                        .map(|index| {
                            SecretValue::SecureNote(nook_core::SecureNoteSecret {
                                title: format!("Batch note {index}"),
                                note: format!("Batch content {index}"),
                            })
                        })
                        .collect(),
                    SecretImportUnsupportedRecordCount::default(),
                    SecretImportSource::Bitwarden,
                )
                .await,
        )?;
        assert_eq!(duplicate.imported(), 0);
        assert_eq!(duplicate.skipped_duplicates(), 33);
        assert_eq!(
            NookDatabase::load_local_event_store(&store_id)
                .await?
                .event_ids(),
            after
        );
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
