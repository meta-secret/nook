use anyhow::Result;
use nook_core::{PasswordGenerationOptions, VaultApplication};
use nook_wasm::ConfiguredVaultApplication;
use secrecy::{ExposeSecret, SecretString};

#[test]
fn auth2_key_is_accepted_by_core_crypto() -> Result<()> {
    let key = nook_auth2::SymmetricKey::generate()?;
    let crypto = nook_core::VaultCrypto::new(&key)?;
    let ciphertext = crypto.encrypt_value("composition boundary")?;
    let plaintext_matches = crypto.decrypt_value(&ciphertext)?.as_str() == "composition boundary";
    assert!(plaintext_matches);
    Ok(())
}

#[test]
fn core_password_options_generate_the_wasm_default_password() -> Result<()> {
    let options = PasswordGenerationOptions::default();
    let password = SecretString::from(PasswordGenerationOptions::generate(options)?);
    assert_eq!(password.expose_secret().len(), 20);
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
fn auth2_store_id_is_the_same_core_domain_type() -> Result<()> {
    let generated = nook_auth2::StoreId::generate()?;
    let through_core: nook_core::StoreId = generated.clone();
    assert_eq!(through_core, generated);
    Ok(())
}

#[test]
fn malformed_auth2_store_id_is_rejected_before_wasm_storage() {
    assert!(nook_auth2::StoreId::parse("store with spaces").is_err());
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
