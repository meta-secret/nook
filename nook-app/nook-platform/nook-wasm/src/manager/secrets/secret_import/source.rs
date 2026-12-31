use nook_core::PasswordManagerSource;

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

impl From<PasswordManagerSource> for SecretImportSource {
    fn from(source: PasswordManagerSource) -> Self {
        match source {
            PasswordManagerSource::KeePassXc => Self::KeePassXc,
            PasswordManagerSource::Keeper => Self::Keeper,
        }
    }
}

pub(super) struct SecretImportActivity {
    pub(super) status: &'static str,
    pub(super) action: &'static str,
    pub(super) label: &'static str,
}

impl From<SecretImportSource> for SecretImportActivity {
    fn from(source: SecretImportSource) -> Self {
        match source {
            SecretImportSource::ApplePasswords => Self {
                status: "IMPORT_APPLE_PASSWORDS_START",
                action: "import-apple-passwords",
                label: "Safari / Apple Passwords",
            },
            SecretImportSource::Bitwarden => Self {
                status: "IMPORT_BITWARDEN_START",
                action: "import-bitwarden",
                label: "Bitwarden",
            },
            SecretImportSource::ChromePasswords => Self {
                status: "IMPORT_CHROME_PASSWORDS_START",
                action: "import-chrome-passwords",
                label: "Chrome passwords",
            },
            SecretImportSource::Dashlane => Self {
                status: "IMPORT_DASHLANE_START",
                action: "import-dashlane",
                label: "Dashlane",
            },
            SecretImportSource::GoogleAuthenticator => Self {
                status: "IMPORT_GOOGLE_AUTHENTICATOR_START",
                action: "import-google-authenticator",
                label: "Google Authenticator",
            },
            SecretImportSource::KeePassXc => Self {
                status: "IMPORT_KEEPASSXC_START",
                action: "import-keepassxc",
                label: "KeePassXC",
            },
            SecretImportSource::Keeper => Self {
                status: "IMPORT_KEEPER_START",
                action: "import-keeper",
                label: "Keeper",
            },
            SecretImportSource::LastPass => Self {
                status: "IMPORT_LASTPASS_START",
                action: "import-lastpass",
                label: "LastPass",
            },
            SecretImportSource::OnePassword => Self {
                status: "IMPORT_ONEPASSWORD_START",
                action: "import-onepassword",
                label: "1Password",
            },
            SecretImportSource::ProtonPass => Self {
                status: "IMPORT_PROTON_PASS_START",
                action: "import-proton-pass",
                label: "Proton Pass",
            },
        }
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
            let activity = SecretImportActivity::from(source);
            assert_eq!(activity.status, status);
            assert_eq!(activity.action, action);
            assert_eq!(activity.label, label);
        }
    }
}
