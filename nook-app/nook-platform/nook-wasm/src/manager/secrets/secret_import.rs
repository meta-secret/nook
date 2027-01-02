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
use nook_core::{
    ImportCatalog, ImportCatalogMode, ImportTarget, ImportedRecordCount, IncomingSecretImport,
    PreparedSecretImport, SecretImportChanges, SecretImportCounts, SecretImportLogContext,
    SecretImportUnsupportedRecordCount, VaultApplication, VaultType,
};
#[cfg(all(test, feature = "browser-wasm-tests"))]
use nook_i18n::keys;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

mod preparation;
mod proton_crypto;
mod source;
use preparation::BrowserImport;
use proton_crypto::ProtonPassCrypto;
use source::{SecretImportActivity, SecretImportSource};

struct SecretImportRequest {
    items: IncomingSecretImport,
    source: SecretImportSource,
    skipped_unsupported: SecretImportUnsupportedRecordCount,
}

struct LoadedImport<'vault> {
    preparation: BrowserImport<'vault>,
    activity: SecretImportActivity,
    skipped_unsupported: SecretImportUnsupportedRecordCount,
}

struct BrowserImportCommit {
    prepared: PreparedSecretImport,
    activity: SecretImportActivity,
    skipped_unsupported: SecretImportUnsupportedRecordCount,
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
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: source.into(),
        })
        .await
    }

    async fn commit_secret_import(
        &mut self,
        request: SecretImportRequest,
    ) -> Result<NookImportResult, NookError> {
        request
            .load(self)
            .await?
            .prepare()
            .await?
            .commit(self)
            .await
    }
}

impl SecretImportRequest {
    async fn load(self, manager: &mut NookVaultManager) -> Result<LoadedImport<'_>, NookError> {
        let SecretImportRequest {
            items,
            source,
            skipped_unsupported,
        } = self;
        let activity = SecretImportActivity::from(source);
        drop(manager.status.tx.send(activity.status.to_owned()));
        manager.ensure_vault_crypto_from_cache().await?;
        if !manager
            .vault
            .architecture
            .can_create_secret_with_records(&manager.stored_records_snapshot()?)
        {
            return Err(NookError::Database(
                "Sentinel vault is not ready for secret import.".to_owned(),
            ));
        }

        let batch = items.coalesce(manager.vault.crypto.session()?)?;
        let live = manager.live_secret_index().await?;
        let catalog = match manager.vault.architecture.vault_type {
            VaultType::Simple if manager.application == VaultApplication::Simple => {
                ImportCatalogMode::Collect
            }
            VaultType::Simple | VaultType::Sentinel => ImportCatalogMode::Disabled,
        };
        Ok(LoadedImport {
            preparation: BrowserImport {
                batch,
                target: ImportTarget { live, catalog },
            },
            activity,
            skipped_unsupported,
        })
    }
}

impl LoadedImport<'_> {
    async fn prepare(self) -> Result<BrowserImportCommit, NookError> {
        Ok(BrowserImportCommit {
            prepared: self.preparation.prepare().await?,
            activity: self.activity,
            skipped_unsupported: self.skipped_unsupported,
        })
    }
}

impl BrowserImportCommit {
    async fn commit(self, manager: &mut NookVaultManager) -> Result<NookImportResult, NookError> {
        let Self {
            prepared,
            activity,
            skipped_unsupported,
        } = self;
        let skipped_duplicates = prepared.skipped_duplicates();
        let imported = match SecretImportChanges::from(prepared) {
            SecretImportChanges::Unchanged => ImportedRecordCount::default(),
            SecretImportChanges::Append {
                operations,
                catalog,
            } => {
                let imported = ImportedRecordCount::from(operations.len());
                let committed_event = manager.append_vault_operations(operations).await?;
                match catalog {
                    ImportCatalog::Rows(rows) => {
                        manager
                            .create_imported_search_catalog_hint(ImportedSearchCatalogHintSource {
                                committed_event,
                                rows,
                            })
                            .await;
                    }
                    ImportCatalog::Disabled => {
                        manager.vault.encrypted_search_catalog_hint =
                            NookEncryptedSearchCatalogHint::Absent;
                    }
                }
                imported
            }
        };
        drop(manager.status.tx.send("READY".to_owned()));
        let counts = SecretImportCounts {
            imported,
            skipped_unsupported,
            skipped_duplicates,
        };
        counts.log_completion(&SecretImportLogContext {
            action: activity.action,
            source: activity.label,
        });
        Ok(NookImportResult::from(counts))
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
                .map_err(|_| nook_core::ProtonPassImportError::InvalidBrowserLength)?,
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
                .map_err(|_| nook_core::PasswordManagerImportFailure::InvalidBrowserLength)?,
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
        .map_err(crate::manager::ManagerError::BitwardenImport)?;
        drop(password);
        drop(json);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::Bitwarden,
        })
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
        let plan = LastPassCsvInput::from(csv.as_str())
            .plan()
            .map_err(crate::manager::ManagerError::LastPassImport)?;
        drop(csv);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::LastPass,
        })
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
        let plan = OnePasswordExport::from(archive.as_slice())
            .plan()
            .map_err(crate::manager::ManagerError::OnePasswordImport)?;
        drop(archive);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::OnePassword,
        })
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
        let plan = ApplePasswordsExportInput::from(export.as_slice())
            .plan()
            .map_err(crate::manager::ManagerError::ApplePasswordsImport)?;
        drop(export);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::ApplePasswords,
        })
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
        let plan = ChromePasswordsCsvInput::from(csv.as_str())
            .plan()
            .map_err(crate::manager::ManagerError::ChromePasswordsImport)?;
        drop(csv);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::ChromePasswords,
        })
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
        let plan = DashlaneExport::from(export.as_slice())
            .plan()
            .map_err(crate::manager::ManagerError::DashlaneImport)?;
        drop(export);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::Dashlane,
        })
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
        let plan = GoogleAuthenticatorMigrationInput::from(migration_uris.as_slice())
            .plan()
            .map_err(crate::manager::ManagerError::GoogleAuthenticatorImport)?;
        drop(migration_uris);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::GoogleAuthenticator,
        })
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
        let plan = ProtonPassImportInput::from(export.as_slice())
            .plan_with_password(password.as_str(), &ProtonPassCrypto)
            .await?;
        drop(password);
        drop(export);
        self.commit_secret_import(SecretImportRequest {
            items: plan.items.into(),
            skipped_unsupported: plan.skipped_unsupported,
            source: SecretImportSource::ProtonPass,
        })
        .await
        .map(|result| result.with_proton_passkey_skips(&plan.passkey_skips))
        .map_err(Into::into)
    }
}

#[cfg(test)]
mod prepared_page_tests {
    use super::*;
    use crate::NookSecretTypeFilter;
    use crate::manager::VaultCryptoState;
    use nook_core::AppKey;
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
        let identity = AppKey::generate();
        let mut manager = NookVaultManager::new();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        manager.initialize_genesis_vault(&identity)?;
        manager.vault.store_id = nook_core::StoreId::generate()
            .map_err(NookError::from)?
            .to_string();
        manager.vault.last_synced_content = manager.serialize_current_projection_yaml()?;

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
    use crate::TypedInput;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{AppKey, MessageKey, NookFailure, SecretValue};
    use nook_i18n::CatalogMessage;
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    async fn ready_manager() -> anyhow::Result<NookVaultManager> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let identity = AppKey::generate();
        manager.protect_test_identity(&identity).await?;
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
                let report = NookFailure::from(&error)
                    .report(MessageKey::from(keys::AuthStorageKey::SyncFailed));
                assert_eq!(
                    report.message_key,
                    MessageKey::from(keys::PasswordImportKey::ExportTooLarge)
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
                keys::PasswordImportKey::PasswordRequired,
            ),
            (
                manager
                    .import_proton_pass(malformed.clone(), "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                manager
                    .import_keeper(malformed.clone(), "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                manager
                    .import_keepassxc(malformed, "fixture".to_owned())
                    .await,
                keys::PasswordImportKey::InvalidExport,
            ),
        ] {
            let Err(error) = result else {
                anyhow::bail!("unexpected import of a malformed export");
            };
            let report = NookFailure::from(&error)
                .report(MessageKey::from(keys::AuthStorageKey::SyncFailed));
            assert_eq!(report.message_key, MessageKey::from(expected));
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
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_eq!(
            WasmFixture::js(result.skipped_unsupported())?.js_value(),
            1_u32
        );
        assert_eq!(result.skipped_passkeys(), 1);
        assert_eq!(
            WasmFixture::js(result.skipped_duplicates())?.js_value(),
            0_u32
        );
        assert_status(&manager, "IMPORT_BITWARDEN");

        let chrome = "name,url,username,password,note\nChrome,https://chrome.example,alice,chrome-secret,notes\n";
        let result = WasmFixture::js(manager.import_chrome_passwords_csv(chrome.to_owned()).await)?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_eq!(result.skipped_passkeys(), 0);
        assert_status(&manager, "IMPORT_CHROME_PASSWORDS");
        let result = WasmFixture::js(manager.import_chrome_passwords_csv(chrome.to_owned()).await)?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 0_u32);
        assert_eq!(
            WasmFixture::js(result.skipped_duplicates())?.js_value(),
            1_u32
        );
        assert_status(&manager, "IMPORT_CHROME_PASSWORDS");

        let lastpass = "url,username,password,extra,name,grouping,fav\nhttps://lastpass.example,alice,lastpass-secret,Recovery,LastPass,Personal,1\n";
        let result = WasmFixture::js(manager.import_lastpass_csv(lastpass.to_owned()).await)?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_status(&manager, "IMPORT_LASTPASS");

        let keepassxc = "Group,Title,Username,Password,URL,Notes\n,Keepass,alice,keepass-secret,https://keepass.example,offline\n";
        let result = WasmFixture::js(
            manager
                .import_keepassxc(keepassxc.as_bytes().to_vec(), String::new())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_status(&manager, "IMPORT_KEEPASSXC");

        let keeper = "Title,Login,Password,Website Address,Notes\nKeeper,alice,keeper-secret,https://keeper.example,offline\n";
        let result = WasmFixture::js(
            manager
                .import_keeper(keeper.as_bytes().to_vec(), String::new())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_status(&manager, "IMPORT_KEEPER");

        let apple = "Title,URL,Username,Password\nApple,https://apple.example,alice,apple-secret\n";
        let result = WasmFixture::js(
            manager
                .import_apple_passwords_export(apple.as_bytes().to_vec())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_status(&manager, "IMPORT_APPLE_PASSWORDS");

        let dashlane = "username,title,password,note,url,category,otpSecret\nalice,Dashlane,dashlane-secret,offline,https://dashlane.example,Personal,\n";
        let result = WasmFixture::js(
            manager
                .import_dashlane_export(dashlane.as_bytes().to_vec())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_status(&manager, "IMPORT_DASHLANE");

        let proton = br#"{"vaults":{"test":{"items":[{"data":{"type":"login","metadata":{"name":"Example"},"content":{"itemUsername":"alice","password":"fixture","passkeys":[{},{}]}}}]}}}"#;
        let result = WasmFixture::js(
            manager
                .import_proton_pass(proton.to_vec(), String::new())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 1_u32);
        assert_eq!(result.skipped_passkeys(), 2);
        assert_eq!(
            WasmFixture::js(result.skipped_unsupported())?.js_value(),
            2_u32
        );
        let reasons = result.passkey_skips();
        let [reason] = reasons.as_slice() else {
            anyhow::bail!("expected one reason");
        };
        assert_eq!(
            WasmFixture::js(reason.translation_key())?.decode()?,
            CatalogMessage::from(keys::ImportFeedbackKey::PasskeyMalformedEntry)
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
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 0_u32);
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
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 4_u32);
        assert_eq!(
            WasmFixture::js(result.skipped_unsupported())?.js_value(),
            1_u32
        );
        assert_eq!(
            WasmFixture::js(result.skipped_duplicates())?.js_value(),
            0_u32
        );
        assert_status(&manager, "IMPORT_BITWARDEN");

        let result = WasmFixture::js(
            manager
                .import_bitwarden_json(bitwarden.to_owned(), String::new())
                .await,
        )?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 0_u32);
        assert_eq!(
            WasmFixture::js(result.skipped_duplicates())?.js_value(),
            4_u32
        );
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
        let batch = || {
            (0..33)
                .map(|index| {
                    SecretValue::SecureNote(nook_core::SecureNoteSecret {
                        title: format!("Batch note {index}"),
                        note: format!("Batch content {index}"),
                    })
                })
                .collect::<Vec<_>>()
        };
        let loaded = SecretImportRequest {
            source: SecretImportSource::Bitwarden,
            skipped_unsupported: SecretImportUnsupportedRecordCount::default(),
            items: batch().into(),
        }
        .load(&mut manager)
        .await?;
        let prepared = {
            let preparation = loaded.prepare();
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
        let result = WasmFixture::js(prepared.commit(&mut manager).await)?;
        assert_eq!(WasmFixture::js(result.imported())?.js_value(), 33_u32);
        assert_eq!(
            WasmFixture::js(result.skipped_duplicates())?.js_value(),
            0_u32
        );
        assert_status(&manager, "IMPORT_BITWARDEN");
        let store = NookDatabase::load_local_event_store(&store_id).await?;
        let after = store.event_ids();
        assert_eq!(after.len(), before.len() + 1);
        let graph = store.load_graph(&store_id)?;
        let heads = graph.heads();
        let [head] = heads.as_slice() else {
            anyhow::bail!("one import head expected");
        };
        let nook_core::EventLookup::Recorded(event) = graph.get(head) else {
            anyhow::bail!("missing import event");
        };
        assert_eq!(event.body.operations.len(), 33);
        let session = nook_core::VaultSecretSession::new(
            &manager.vault.meta.secrets,
            manager.vault.crypto.get()?,
        );
        let mut expected = batch();
        for operation in &event.body.operations {
            let nook_core::VaultOperation::SecretCreated { secret } = operation else {
                anyhow::bail!("new records must produce only create operations");
            };
            let mut record = session.decrypt(&secret.id)?;
            let found = expected.iter().position(|note| note == &record.data);
            record.zeroize_plaintext();
            let Some(index) = found else {
                anyhow::bail!("unexpected or repeated secure note in the import batch");
            };
            expected.swap_remove(index).zeroize_plaintext();
        }
        assert!(expected.is_empty());
        let duplicate = WasmFixture::js(
            manager
                .commit_secret_import(SecretImportRequest {
                    items: batch().into(),
                    skipped_unsupported: SecretImportUnsupportedRecordCount::default(),
                    source: SecretImportSource::Bitwarden,
                })
                .await,
        )?;
        assert_eq!(WasmFixture::js(duplicate.imported())?.js_value(), 0_u32);
        assert_eq!(
            WasmFixture::js(duplicate.skipped_duplicates())?.js_value(),
            33_u32
        );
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
