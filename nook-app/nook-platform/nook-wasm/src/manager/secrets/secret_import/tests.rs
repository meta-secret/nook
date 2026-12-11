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
