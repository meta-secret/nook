use super::*;
use crate::DeviceProtectionDeviceModeState;
use crate::NookVaultManager;
use nook_core::DeviceProtectionStatus;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn device_protection_projection_and_material_guards_fail_closed()
-> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;

    assert_eq!(
        manager.device_protection_device_mode().await?,
        DeviceProtectionDeviceModeState::Missing
    );
    assert_eq!(
        manager.device_protection_status().await?,
        nook_core::DeviceProtectionStatus::Missing
    );
    let setup = manager.begin_device_protection().await?;
    assert_eq!(setup.user_handle()?.length(), 32);
    assert_eq!(setup.prf_input()?.length(), 32);
    assert!(
        manager
            .device_access_snapshot_request()?
            .resolve()
            .await
            .is_ok()
    );

    let identity = nook_core::AppKey::generate()?;
    manager.device.identity_private_key = identity.secret_string().into_inner().into();
    assert_eq!(
        manager.device_protection_status().await?,
        nook_core::DeviceProtectionStatus::Unlocked
    );
    manager.lock_device_identity();

    assert!(
        manager
            .finish_device_protection(vec![], vec![], vec![], vec![])
            .await
            .is_err()
    );
    assert!(
        manager
            .finish_device_protection_with_mode(
                vec![],
                vec![],
                vec![],
                vec![],
                nook_core::DeviceMode::AntiHacker,
            )
            .await
            .is_err()
    );
    assert!(
        manager
            .recover_device_protection_with_passkey_material(vec![], vec![], vec![])
            .await
            .is_err()
    );
    assert!(manager.unlock_device_identity(vec![]).await.is_err());
    assert!(manager.passkey_unlock_options().await.is_err());

    let app_key = nook_core::AppKey::generate()?;
    assert!(
        manager
            .set_device_access_passkey_name(
                app_key.app_id().to_string(),
                "missing-credential".to_owned(),
                "New name".to_owned(),
            )
            .await
            .is_err()
    );
    manager.delete_local_browser_data().await?;
    Ok(())
}

#[wasm_bindgen_test]
async fn wrapped_passkey_roundtrip_restores_identity() -> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;

    manager.protect_passkey_fixture().await?;
    let protected_id = manager.device_id();
    manager.require_drive_invite_passkey().await?;
    assert_eq!(
        manager.device_protection_device_mode().await?,
        DeviceProtectionDeviceModeState::AntiHacker
    );
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Unlocked
    );

    manager.lock_device_identity();
    assert!(manager.require_drive_invite_passkey().await.is_err());
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Passkey
    );
    assert!(manager.begin_device_protection().await.is_err());

    manager.unlock_passkey_fixture().await?;
    manager.require_drive_invite_passkey().await?;
    assert_eq!(manager.device_id(), protected_id);
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Unlocked
    );
    manager.lock_device_identity();
    assert!(manager.unlock_device_identity(vec![42; 32]).await.is_err());
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Passkey
    );
    assert!(manager.ensure_signing_identity().await.is_err());

    manager.delete_local_browser_data().await?;
    Ok(())
}

#[wasm_bindgen_test]
async fn invited_device_reuses_passkey_without_reusing_membership()
-> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;
    let input = nook_core::PasskeyRecoveryInput {
        credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
        user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
        prf_output: &WebAuthnPrfOutput::try_from(vec![10; 32])?,
    };
    let existing = PasskeyRecoveryRequest::deterministic().recover(&input)?;
    let original = nook_core::DeviceSigningPublicKey::try_from(
        &input.user_handle.derive_signing_seed(input.prf_output)?,
    )
    .map_err(nook_core::EventError::from)?;
    let mut racing_tab = NookVaultManager::new();
    manager
        .setup_invited_device_with_passkey_material(vec![7; 48], vec![8; 32], vec![10; 32])
        .await?;
    let id = manager.device_id();
    let signer = nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?);
    assert_ne!(
        &nook_core::AppId::parse(&id).map_err(crate::NookError::from)?,
        existing.device_id()
    );
    assert_ne!(signer, original);
    assert_eq!(
        manager.device_protection_device_mode().await?,
        DeviceProtectionDeviceModeState::AntiHacker
    );
    // A second tab started with an empty database but publishes too late.
    assert!(racing_tab.save_invited_device(&input).await.is_err());
    assert_eq!(
        racing_tab.device_protection_status().await?,
        DeviceProtectionStatus::Passkey
    );
    assert!(
        manager
            .setup_invited_device_with_passkey("localhost")
            .await
            .is_err()
    );
    assert!(
        manager
            .setup_invited_device_with_passkey_material(vec![7; 48], vec![8; 32], vec![10; 32])
            .await
            .is_err()
    );
    manager.lock_device_identity();
    assert!(manager.unlock_device_identity(vec![11; 32]).await.is_err());
    manager.unlock_device_identity(vec![10; 32]).await?;
    assert_eq!(manager.device_id(), id);
    assert_eq!(
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?),
        signer
    );
    manager.delete_local_browser_data().await?;
    Ok(())
}

#[wasm_bindgen_test]
async fn device_passphrase_setup_is_single_use_and_never_replaces_a_passkey()
-> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;
    let setup = manager.begin_device_passphrase_setup().await?;
    assert!(
        manager
            .setup_device_protection_with_device_passphrase(setup, String::new())
            .await
            .is_err()
    );
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Missing
    );
    let setup = manager.begin_device_passphrase_setup().await?;
    let words = zeroize::Zeroizing::new(setup.words());
    manager.protect_passkey_fixture().await?;
    let app_id = manager.device_id();
    assert!(manager.begin_device_passphrase_setup().await.is_err());
    manager.lock_device_identity();
    assert!(manager.begin_device_passphrase_setup().await.is_err());
    assert!(
        manager
            .setup_device_protection_with_device_passphrase(setup, words.to_string())
            .await
            .is_err()
    );
    manager.unlock_passkey_fixture().await?;
    assert_eq!(manager.device_id(), app_id);
    manager.delete_local_browser_data().await?;
    Ok(())
}

#[wasm_bindgen_test]
async fn device_passphrase_reopens_only_the_protected_app_after_reload()
-> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;
    let setup = manager.begin_device_passphrase_setup().await?;
    let words = zeroize::Zeroizing::new(setup.display_words());
    let wire = zeroize::Zeroizing::new(setup.words());
    assert_eq!(wire.split(' ').count(), 5);
    assert_eq!(words.split('-').count(), 5);
    assert!(!words.contains(char::is_whitespace));
    assert_eq!(
        setup.check_entry(wire.to_string()),
        crate::NookDevicePassphraseEntry::Matches
    );
    let first_word_only = words.split('-').next().unwrap_or_default().to_owned();
    assert_eq!(
        setup.check_entry(first_word_only),
        crate::NookDevicePassphraseEntry::Differs
    );
    assert!(setup.display_words() == words.as_str());
    assert_eq!(
        setup.check_entry(words.to_uppercase()),
        crate::NookDevicePassphraseEntry::Matches
    );
    manager
        .setup_device_protection_with_device_passphrase(setup, words.to_string())
        .await?;
    let app_id = manager.device_id();
    manager.lock_device_identity();
    assert_eq!(
        manager.device.authentication,
        DeviceAuthentication::Unverified
    );
    let mut reopened = NookVaultManager::new();
    assert_eq!(
        reopened.device_protection_status().await?,
        DeviceProtectionStatus::DevicePassphrase
    );
    assert_eq!(
        reopened.device_protection_device_mode().await?,
        DeviceProtectionDeviceModeState::DevicePassphrase
    );
    assert!(reopened.begin_device_protection().await.is_err());
    assert!(reopened.passkey_unlock_options().await.is_err());
    assert!(
        reopened
            .unlock_device_protection_with_device_passphrase(String::new())
            .await
            .is_err()
    );
    assert_eq!(
        reopened.device_protection_status().await?,
        DeviceProtectionStatus::DevicePassphrase
    );
    reopened
        .unlock_device_protection_with_device_passphrase(wire.to_string())
        .await?;
    assert_eq!(reopened.device_id(), app_id);
    assert_eq!(
        reopened.device.authentication,
        DeviceAuthentication::DevicePassphrase
    );
    let invited = nook_core::KeyringId::generate()?;
    assert!(
        reopened
            .bind_local_keyring_to_drive_invitation(invited.as_str().to_owned(), "Work".to_owned())
            .await
            .is_err()
    );
    // Stale in-memory authentication cannot override a persisted PIN record.
    reopened.device.authentication = DeviceAuthentication::Passkey;
    assert!(reopened.require_drive_invite_passkey().await.is_err());
    reopened.device.authentication = DeviceAuthentication::DevicePassphrase;
    assert_eq!(
        reopened.device_protection_status().await?,
        DeviceProtectionStatus::Unlocked
    );
    reopened.delete_local_browser_data().await?;
    assert_eq!(
        reopened.device.authentication,
        DeviceAuthentication::Unverified
    );
    Ok(())
}
