use super::{NookImportResult, NookVaultManager, SecretImportUnsupportedRecordCount};

pub(in crate::manager::secrets::secret_import) enum SecretImportSource {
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

pub(super) struct StartedImport<'a> {
    pub(super) manager: &'a mut NookVaultManager,
    action: &'static str,
    label: &'static str,
}

pub(super) struct ImportedRecords {
    pub(super) imported: usize,
    pub(super) skipped_duplicates: usize,
    pub(super) skipped_unsupported: SecretImportUnsupportedRecordCount,
}

impl SecretImportSource {
    pub(super) fn start(self, manager: &mut NookVaultManager) -> StartedImport<'_> {
        let (status, action, label) = match self {
            Self::ApplePasswords => (
                "IMPORT_APPLE_PASSWORDS_START",
                "import-apple-passwords",
                "Safari / Apple Passwords",
            ),
            Self::Bitwarden => ("IMPORT_BITWARDEN_START", "import-bitwarden", "Bitwarden"),
            Self::ChromePasswords => (
                "IMPORT_CHROME_PASSWORDS_START",
                "import-chrome-passwords",
                "Chrome passwords",
            ),
            Self::Dashlane => ("IMPORT_DASHLANE_START", "import-dashlane", "Dashlane"),
            Self::GoogleAuthenticator => (
                "IMPORT_GOOGLE_AUTHENTICATOR_START",
                "import-google-authenticator",
                "Google Authenticator",
            ),
            Self::KeePassXc => ("IMPORT_KEEPASSXC_START", "import-keepassxc", "KeePassXC"),
            Self::Keeper => ("IMPORT_KEEPER_START", "import-keeper", "Keeper"),
            Self::LastPass => ("IMPORT_LASTPASS_START", "import-lastpass", "LastPass"),
            Self::OnePassword => (
                "IMPORT_ONEPASSWORD_START",
                "import-onepassword",
                "1Password",
            ),
            Self::ProtonPass => (
                "IMPORT_PROTON_PASS_START",
                "import-proton-pass",
                "Proton Pass",
            ),
        };
        drop(manager.status.tx.send(status.to_owned()));
        StartedImport {
            manager,
            action,
            label,
        }
    }
}

impl StartedImport<'_> {
    pub(super) fn finish(self, records: &ImportedRecords) -> NookImportResult {
        drop(self.manager.status.tx.send("READY".to_owned()));
        tracing::info!(
            scope = "wasm-secrets",
            action = self.action,
            import_source = self.label,
            imported = records.imported,
            skipped_unsupported = usize::from(records.skipped_unsupported),
            skipped_duplicates = records.skipped_duplicates,
            "Secret import completed"
        );
        NookImportResult::new(
            records.imported,
            usize::from(records.skipped_unsupported),
            records.skipped_duplicates,
        )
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
            let mut manager = NookVaultManager::new();
            let import = source.start(&mut manager);
            assert_eq!(import.manager.drain_status_log(), vec![status.to_owned()]);
            assert_eq!(import.action, action);
            assert_eq!(import.label, label);
        }
    }
}
