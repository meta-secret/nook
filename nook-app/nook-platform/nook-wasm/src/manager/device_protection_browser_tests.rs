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
    assert!(!setup.user_handle().is_empty());
    assert!(!setup.prf_input().is_empty());
    assert!(
        manager
            .device_access_snapshot_request()?
            .resolve()
            .await
            .is_ok()
    );

    let identity = nook_core::DeviceIdentity::generate()?;
    manager.device.identity_private_key = identity.secret_string().into_inner();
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
    assert!(
        manager
            .unlock_pin_device_identity("wrong pin".to_owned())
            .await
            .is_err()
    );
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
async fn pin_device_protection_roundtrip_restores_identity() -> Result<(), crate::NookRejection> {
    let mut manager = NookVaultManager::new();
    manager.delete_local_browser_data().await?;

    manager
        .finish_pin_device_protection("coverage-pin".to_owned())
        .await?;
    assert_eq!(
        manager.device_protection_device_mode().await?,
        DeviceProtectionDeviceModeState::Pin
    );
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Unlocked
    );

    manager.lock_device_identity();
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Pin
    );
    assert!(manager.begin_device_protection().await.is_err());

    manager
        .unlock_pin_device_identity("coverage-pin".to_owned())
        .await?;
    assert_eq!(
        manager.device_protection_status().await?,
        DeviceProtectionStatus::Unlocked
    );
    manager.lock_device_identity();
    assert!(
        manager
            .unlock_pin_device_identity("wrong coverage pin".to_owned())
            .await
            .is_err()
    );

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
    let original = nook_core::SigningIdentity::from_seed_hex_stored(
        input
            .user_handle
            .derive_signing_seed(input.prf_output)?
            .as_str(),
    )?;
    let mut racing_tab = NookVaultManager::new();
    manager.save_invited_device(&input).await?;
    let id = manager.device_id();
    let signer = manager.ensure_signing_identity().await?.public_key();
    assert_ne!(id, existing.device_id());
    assert_ne!(signer, original.public_key());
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
    manager.lock_device_identity();
    assert!(manager.unlock_device_identity(vec![11; 32]).await.is_err());
    manager.unlock_device_identity(vec![10; 32]).await?;
    assert_eq!(manager.device_id(), id);
    assert_eq!(
        manager.ensure_signing_identity().await?.public_key(),
        signer
    );
    manager.delete_local_browser_data().await?;
    Ok(())
}
