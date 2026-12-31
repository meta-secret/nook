use super::{NookImportResult, NookVaultManager, SecretImportUnsupportedRecordCount};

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
    pub(super) fn finish(self, records: ImportedRecords) -> NookImportResult {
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
