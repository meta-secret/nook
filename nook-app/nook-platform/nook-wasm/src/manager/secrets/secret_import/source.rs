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
    pub(super) const fn status(self) -> &'static str {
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

    pub(super) const fn action(self) -> &'static str {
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

    pub(super) const fn label(self) -> &'static str {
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
