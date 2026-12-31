use anyhow::Result;
use nook_auth2::SymmetricKey;
use nook_core::{PasswordGenerationOptions, VaultApplication};
use nook_wasm::ConfiguredVaultApplication;

#[test]
fn auth2_key_is_accepted_by_core_crypto() -> Result<()> {
    let key = SymmetricKey::generate()?;
    let crypto = nook_core::VaultCrypto::new(&key)?;
    let fixture = "0123456789abcdef".repeat(4);
    let ciphertext = crypto.encrypt_value(&fixture)?;
    let opened = SymmetricKey::try_from(crypto.decrypt_value(&ciphertext)?)?;
    assert_eq!(opened, SymmetricKey::try_from(fixture)?);
    Ok(())
}

#[test]
fn core_application_capability_constructs_real_wasm_manager() {
    ConfiguredVaultApplication::configure_vault_application(VaultApplication::UnifiedDevelopment);
    let manager = nook_wasm::NookVaultManager::new();
    assert_eq!(
        manager.vault_application(),
        VaultApplication::UnifiedDevelopment
    );
}

#[test]
fn core_password_policy_rejects_an_empty_character_set() {
    let options = PasswordGenerationOptions {
        lowercase: nook_core::PasswordCharacterSet::Excluded,
        uppercase: nook_core::PasswordCharacterSet::Excluded,
        numbers: nook_core::PasswordCharacterSet::Excluded,
        symbols: nook_core::PasswordCharacterSet::Excluded,
        ..PasswordGenerationOptions::default()
    };
    assert!(options.validate().is_err());
}
