use super::*;
use crate::EventDbRemoveEventFixture;
use crate::VaultSnapshotLookup;
use crate::identity_record::NookIdentityDirectorySelectionKind;
use crate::manager::{OutboxTarget, ProviderCacheRef, SyncOutbox};
use crate::storage::identity_record::StoredIdentityProtection;
use crate::test_fixtures::WasmFixture;
use crate::{
    DeviceProtectionDeviceModeState, IdbPutStringRequest, ImportVaultBlobRequest, NookDatabase,
};
use nook_core::ActiveVaultScope;
use nook_core::AppKeyIdentityMembership;
use nook_core::StoredSigningSeed;

use crate::storage::identity_record;
use crate::vault_api_local::list_local_vaults;
use nook_core::{AssessConnectAccessRequest, VaultMetaState};
use nook_core::{
    ConnectAccessStatus, DeviceAccessIdentityState, DeviceIdentity, DeviceKeyProtectionSetup,
    DeviceMode, DeviceProtectionStatus, IdentityId, IdentitySelection, SigningIdentity,
    VaultApplication, VaultArchitecture, VaultNameRef, VaultOperation, VaultStoreIdentity,
    VaultStoreIdentityRef, VaultType, VaultVersionWrite,
};
use secrecy::ExposeSecret;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn stale_tab_cannot_recreate_a_retired_signer() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    NookDatabase::clear_identity_directory_for_test().await?;
    let identity = DeviceIdentity::generate()?;
    manager.protect_test_identity(&identity).await?;
    let established = manager.ensure_signing_identity().await?.public_key();
    let mut reopened = NookVaultManager::new();
    reopened.set_test_device_identity(&identity);
    assert_eq!(
        reopened.ensure_signing_identity().await?.public_key(),
        established
    );
    NookDatabase::clear_identity_directory_for_test().await?;
    assert!(manager.ensure_signing_identity().await.is_err());
    assert_eq!(
        manager.event_log.signing_public_key,
        nook_core::DeviceSigningPublicKey::Unavailable
    );
    assert!(matches!(
        NookDatabase::load_signing_seed().await?,
        StoredSigningSeed::Missing
    ));
    Ok(())
}

#[wasm_bindgen_test]
async fn pin_protection_bootstraps_the_initial_identity() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;

    manager
        .legacy_pin_fixture("correct horse battery staple".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect device: {error:?}"))?;
    let request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build identity snapshot request: {error:?}"))?;
    let snapshot = request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve identity snapshot: {error:?}"))?;

    assert_eq!(snapshot.length(), 1);
    assert_eq!(
        snapshot.selection_kind(),
        NookIdentityDirectorySelectionKind::Selected
    );
    assert_eq!(
        snapshot
            .identity(0)
            .map_err(|error| anyhow::anyhow!("read initial identity: {error:?}"))?
            .label(),
        "Personal"
    );
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn passkey_protection_bootstraps_the_initial_identity() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    let setup = DeviceKeyProtectionSetup::generate()?;

    manager
        .finish_device_protection(
            vec![7u8; 32],
            setup.user_handle().as_ref().to_vec(),
            setup.prf_input().as_ref().to_vec(),
            vec![21u8; 32],
        )
        .await
        .map_err(|error| anyhow::anyhow!("protect device with passkey: {error:?}"))?;
    let request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build identity snapshot request: {error:?}"))?;
    let snapshot = request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve identity snapshot: {error:?}"))?;

    assert_eq!(snapshot.length(), 1);
    assert_eq!(
        snapshot
            .identity(0)
            .map_err(|error| anyhow::anyhow!("read initial identity: {error:?}"))?
            .label(),
        "Personal"
    );
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn local_identities_never_fall_back_to_the_singleton_signing_seed() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    manager
        .legacy_pin_fixture("first identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect first identity: {error:?}"))?;
    let first_request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build first identity snapshot: {error:?}"))?;
    let first_snapshot = first_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve first identity snapshot: {error:?}"))?;
    let first_identity_id = first_snapshot
        .identity(0)
        .map_err(|error| anyhow::anyhow!("read first identity: {error:?}"))?
        .identity_id();
    let first_app_id = manager.device_id();
    let first_signing_public_key = manager.ensure_signing_identity().await?.public_key();
    assert!(matches!(
        NookDatabase::load_signing_seed().await?,
        StoredSigningSeed::Missing
    ));

    manager
        .begin_local_identity_creation("Work")
        .await
        .map_err(|error| anyhow::anyhow!("begin second identity: {error:?}"))?;
    manager
        .legacy_pin_fixture("second identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect second identity: {error:?}"))?;
    let second_request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build second identity snapshot: {error:?}"))?;
    let second_snapshot = second_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve second identity snapshot: {error:?}"))?;
    let second_identity_id = second_snapshot
        .selected_identity_id()
        .map_err(|error| anyhow::anyhow!("read second identity: {error:?}"))?;
    let second_app_id = manager.device_id();

    let observer = NookVaultManager::new();
    let observer_request = observer
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build observer identity snapshot: {error:?}"))?;
    let observer_snapshot = observer_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve observer identity snapshot: {error:?}"))?;
    assert_eq!(
        observer_snapshot
            .selected_identity_id()
            .map_err(|error| anyhow::anyhow!("read observer identity: {error:?}"))?,
        second_identity_id
    );
    assert_eq!(
        observer_snapshot
            .device_access()
            .device_id()
            .value()
            .map_err(|error| anyhow::anyhow!("read observer app id: {error:?}"))?,
        second_app_id
    );
    let second_signing_public_key = manager.ensure_signing_identity().await?.public_key();
    assert_ne!(first_signing_public_key, second_signing_public_key);
    assert!(matches!(
        NookDatabase::load_signing_seed().await?,
        StoredSigningSeed::Missing
    ));

    manager
        .activate_local_identity(first_identity_id.clone())
        .await
        .map_err(|error| anyhow::anyhow!("select first identity: {error:?}"))?;
    assert_eq!(manager.device_id(), first_app_id);
    NookDatabase::select_local_identity(IdentityId::parse(&second_identity_id)?).await?;
    assert_eq!(
        manager
            .local_identity_recovery_app_id()
            .await
            .map_err(|error| anyhow::anyhow!("read first recovery app id: {error:?}"))?,
        first_app_id
    );
    manager
        .unlock_pin_device_identity("first identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("unlock first identity: {error:?}"))?;
    assert_eq!(
        manager.ensure_signing_identity().await?.public_key(),
        first_signing_public_key
    );
    assert!(matches!(
        NookDatabase::load_signing_seed().await?,
        StoredSigningSeed::Missing
    ));
    manager.lock_device_identity();
    assert_eq!(manager.device_id(), first_app_id);
    assert_eq!(
        manager
            .local_identity_recovery_app_id()
            .await
            .map_err(|error| anyhow::anyhow!("read retained recovery app id: {error:?}"))?,
        first_app_id
    );
    manager
        .unlock_pin_device_identity("first identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("unlock retained first identity: {error:?}"))?;
    assert_eq!(manager.device_id(), first_app_id);

    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn simple_genesis_uses_the_tabs_app_key_after_another_tab_switches_identity()
-> anyhow::Result<()> {
    let mut first_tab = NookVaultManager::new();
    first_tab
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    first_tab
        .legacy_pin_fixture("first identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect first identity: {error:?}"))?;
    let first_key = first_tab.device_identity()?;
    let first_identity_id = match NookDatabase::load_identity_directory()
        .await?
        .identity_for_app_key(&first_key)?
    {
        AppKeyIdentityMembership::Enrolled(identity_id) => identity_id,
        AppKeyIdentityMembership::Unenrolled => {
            return Err(anyhow::anyhow!("first identity is missing"));
        }
    };

    let mut second_tab = NookVaultManager::new();
    second_tab
        .begin_local_identity_creation("Work")
        .await
        .map_err(|error| anyhow::anyhow!("begin second identity: {error:?}"))?;
    second_tab
        .legacy_pin_fixture("second identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect second identity: {error:?}"))?;
    let selected_by_second_tab = NookDatabase::load_identity_directory()
        .await?
        .selected()?
        .identity_id
        .clone();
    assert_ne!(selected_by_second_tab, first_identity_id);

    let pending = first_tab
        .initialize_genesis_vault_with_identity(&first_key)
        .await?;

    assert_eq!(pending.identity_id, first_identity_id);
    assert_eq!(
        NookDatabase::load_identity_directory().await?.selection(),
        &IdentitySelection::Selected(selected_by_second_tab),
    );
    first_tab
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn locked_passkey_tab_ignores_another_tabs_selection() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    let first_credential = vec![7u8; 32];
    let first_user_handle = vec![8u8; 32];
    let first_prf_input = vec![9u8; 32];
    let first_prf_output = vec![10u8; 32];
    manager
        .finish_device_protection(
            first_credential.clone(),
            first_user_handle,
            first_prf_input.clone(),
            first_prf_output.clone(),
        )
        .await
        .map_err(|error| anyhow::anyhow!("protect first passkey identity: {error:?}"))?;
    let first_app_id = manager.device_id();
    let first_request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build first identity snapshot: {error:?}"))?;
    let first_snapshot = first_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve first identity snapshot: {error:?}"))?;
    let first_identity_id = first_snapshot
        .selected_identity_id()
        .map_err(|error| anyhow::anyhow!("read first identity: {error:?}"))?;

    manager
        .begin_local_identity_creation("Work")
        .await
        .map_err(|error| anyhow::anyhow!("begin second identity: {error:?}"))?;
    manager
        .legacy_pin_fixture("second identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect second PIN identity: {error:?}"))?;
    let second_request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build second identity snapshot: {error:?}"))?;
    let second_snapshot = second_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve second identity snapshot: {error:?}"))?;
    let second_identity_id = second_snapshot
        .selected_identity_id()
        .map_err(|error| anyhow::anyhow!("read second identity: {error:?}"))?;

    manager
        .activate_local_identity(first_identity_id.clone())
        .await
        .map_err(|error| anyhow::anyhow!("select first passkey identity: {error:?}"))?;
    manager
        .unlock_device_identity(first_prf_output.clone())
        .await
        .map_err(|error| anyhow::anyhow!("unlock first passkey identity: {error:?}"))?;
    NookDatabase::select_local_identity(IdentityId::parse(&second_identity_id)?).await?;
    manager.lock_device_identity();
    let retained_request = manager
        .identity_directory_snapshot_request()
        .map_err(|error| anyhow::anyhow!("build retained identity snapshot: {error:?}"))?;
    let retained_snapshot = retained_request
        .resolve()
        .await
        .map_err(|error| anyhow::anyhow!("resolve retained identity snapshot: {error:?}"))?;
    assert_eq!(
        retained_snapshot
            .selected_identity_id()
            .map_err(|error| anyhow::anyhow!("read retained identity: {error:?}"))?,
        first_identity_id
    );
    assert_eq!(
        retained_snapshot
            .device_access()
            .device_id()
            .value()
            .map_err(|error| anyhow::anyhow!("read retained app id: {error:?}"))?,
        first_app_id
    );
    assert_eq!(
        retained_snapshot.device_access().identity_state(),
        DeviceAccessIdentityState::Locked
    );

    assert_eq!(
        manager
            .device_protection_status()
            .await
            .map_err(|error| anyhow::anyhow!("read retained protection: {error:?}"))?,
        DeviceProtectionStatus::Passkey
    );
    assert_eq!(
        manager
            .device_protection_device_mode()
            .await
            .map_err(|error| anyhow::anyhow!("read retained device mode: {error:?}"))?,
        DeviceProtectionDeviceModeState::Standard
    );
    let options = manager
        .passkey_unlock_options()
        .await
        .map_err(|error| anyhow::anyhow!("read retained passkey options: {error:?}"))?;
    assert_eq!(options.credential_id(), first_credential);
    assert_eq!(options.prf_input(), first_prf_input);
    assert_eq!(
        manager
            .local_identity_recovery_app_id()
            .await
            .map_err(|error| anyhow::anyhow!("read retained recovery app id: {error:?}"))?,
        first_app_id
    );
    manager
        .unlock_device_identity(first_prf_output)
        .await
        .map_err(|error| anyhow::anyhow!("unlock retained passkey identity: {error:?}"))?;
    assert_eq!(manager.device_id(), first_app_id);

    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn keyring_backed_simple_genesis_keeps_the_signer_out_of_the_singleton_seed()
-> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    manager
        .legacy_pin_fixture("identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect identity: {error:?}"))?;
    let identity = manager.device_identity()?;
    let pending = manager
        .initialize_genesis_vault_with_identity(&identity)
        .await?;

    manager.bootstrap_simple_event_log_genesis(&pending).await?;

    assert!(
        matches!(
            NookDatabase::load_signing_seed().await?,
            StoredSigningSeed::Missing
        ),
        "keyring-backed genesis must not recreate the plaintext singleton signer"
    );
    let entry = match NookDatabase::load_entry_for_app_id(identity.app_id()).await? {
        StoredIdentityProtection::Protected(value) => Ok(value),
        StoredIdentityProtection::Unprotected => Err(anyhow::anyhow!(
            "protected identity keyring entry is missing"
        )),
    }?;
    assert!(entry.signing_public_key(&identity).is_ok());
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn failed_reprotection_zeroizes_the_existing_local_app_key() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    manager
        .legacy_pin_fixture("first identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect identity: {error:?}"))?;
    NookDatabase::idb_put_string(IdbPutStringRequest {
        key: identity_record::PENDING_SIMPLE_GENESIS_KEY,
        value: "pending",
    })
    .await?;

    let setup = DeviceKeyProtectionSetup::generate()?;
    let result = manager
        .finish_device_protection(
            vec![9; 48],
            setup.user_handle().as_ref().to_vec(),
            setup.prf_input().as_ref().to_vec(),
            vec![10; 32],
        )
        .await;

    assert!(result.is_err());
    assert_eq!(
        manager
            .device_protection_status()
            .await
            .map_err(|error| anyhow::anyhow!(
                "read protection after failed replacement: {error:?}"
            ))?,
        DeviceProtectionStatus::Pin
    );
    NookDatabase::idb_delete_key(identity_record::PENDING_SIMPLE_GENESIS_KEY).await?;
    manager
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

struct ImportFixture {
    records: Vec<ExternalEventLogRecord>,
    store_id: String,
    device_id: String,
    device_secret: secrecy::SecretString,
    device_public_key: nook_core::DevicePublicKey,
    signing_public_key: nook_core::DeviceSigningPublicKey,
    signer: SigningIdentity,
}

async fn import_fixture(with_update: bool) -> anyhow::Result<ImportFixture> {
    let mut source = NookVaultManager::new();
    source.application = VaultApplication::Extension;
    source
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser-WASM identity fixture: {error:?}"))?;
    source
        .legacy_pin_fixture("correct horse battery staple".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect extension device identity: {error:?}"))?;
    let identity = source.device_identity()?;
    source.initialize_genesis_vault(&identity)?;
    source.vault.store_id = nook_core::StoreId::generate()?.to_string();
    source.bootstrap_event_log_genesis().await?;
    source.persist_projection_cache().await?;
    if with_update {
        source
            .append_vault_operations(vec![VaultOperation::VaultCleared])
            .await
            .map_err(|error| anyhow::anyhow!("append candidate update: {error}"))?;
    }
    let signer = source.ensure_signing_identity().await?;
    let signing_public_key = signer.public_key();
    let records = source
        .export_event_log_records()
        .await?
        .into_iter()
        .map(|record| ExternalEventLogRecord {
            event_id: record.event_id,
            event: record.event,
        })
        .collect();
    Ok(ImportFixture {
        records,
        store_id: source.vault.store_id.clone(),
        device_id: source.device.id.clone(),
        device_secret: source.device.identity_private_key.clone(),
        device_public_key: identity.public_key(),
        signing_public_key,
        signer,
    })
}

async fn replacement_manager(
    fixture: &ImportFixture,
) -> anyhow::Result<(NookVaultManager, String)> {
    let previous_store_id = nook_core::StoreId::generate()?.to_string();
    let previous_projection = nook_core::VaultRecordSet::serialize_yaml_with_name_architecture(
        &[],
        VaultStoreIdentityRef::Assigned(&previous_store_id),
        VaultNameRef::Named("Previous vault"),
        VaultVersionWrite::Initial,
        &VaultArchitecture::default(),
    )?;
    NookDatabase::import_vault_blob(ImportVaultBlobRequest {
        content: previous_projection.as_str(),
    })
    .await?;
    NookDatabase::switch_active_vault(&previous_store_id).await?;

    let mut replacement = NookVaultManager::new();
    replacement.application = VaultApplication::Extension;
    replacement.device.id.clone_from(&fixture.device_id);
    replacement
        .device
        .identity_private_key
        .clone_from(&fixture.device_secret);
    replacement.vault.store_id.clone_from(&previous_store_id);
    replacement.vault.secrets_key = "previous-secrets-key".to_owned().into();
    replacement.vault.members_key = "previous-members-key".to_owned().into();
    replacement.event_log.signing_public_key =
        nook_core::DeviceSigningPublicKey::Ed25519Hex("ab".repeat(32));
    replacement.event_log.key_epoch = "previous-key-epoch".to_owned();
    replacement.sync_outbox = SyncOutbox::Bound(OutboxTarget {
        provider: ProviderCacheRef::fixture("previous-provider"),
        connection: WasmFixture::github_connection("previous-access-token", "previous/repository")?,
    });
    Ok((replacement, previous_store_id))
}

async fn assert_rollback(
    manager: &NookVaultManager,
    previous_store_id: &str,
) -> anyhow::Result<()> {
    assert_eq!(manager.vault.store_id, previous_store_id);
    assert!(manager.vault.secrets_key.as_str() == "previous-secrets-key");
    assert!(manager.vault.members_key.as_str() == "previous-members-key");
    assert_eq!(
        manager.event_log.signing_public_key.as_str(),
        "ab".repeat(32)
    );
    assert_eq!(manager.event_log.key_epoch, "previous-key-epoch");
    let SyncOutbox::Bound(target) = &manager.sync_outbox else {
        anyhow::bail!("the rollback keeps the previous outbox");
    };
    assert_eq!(target.provider.as_str(), "previous-provider");
    assert_eq!(
        target.connection,
        WasmFixture::github_connection("previous-access-token", "previous/repository")?
    );
    assert_eq!(
        NookDatabase::get_active_vault_id().await?,
        ActiveVaultScope::StoreId(previous_store_id.to_owned())
    );
    let projection = match NookDatabase::load_from_indexed_db().await? {
        VaultSnapshotLookup::Stored(content) => content,
        VaultSnapshotLookup::NotStored => {
            return Err(anyhow::anyhow!("restored active projection is missing").into());
        }
    };
    assert_eq!(
        nook_core::VaultFormatDocument::new(&projection).store_id()?,
        VaultStoreIdentity::Assigned(previous_store_id.to_owned())
    );
    Ok(())
}

#[wasm_bindgen_test]
async fn extension_repair_import_replaces_sentinel_vault_and_preserves_device() -> anyhow::Result<()>
{
    let fixture = import_fixture(false).await?;
    let (mut replacement, _) = replacement_manager(&fixture).await?;
    replacement.vault.architecture = VaultArchitecture::sentinel_personal(
        DeviceMode::Standard,
        nook_core::SentinelPolicy {
            threshold: 2.into(),
            required_participants: 3.into(),
            ready_participants: 3.into(),
        },
    );
    let status = replacement
        .import_extension_event_log_records(
            &fixture.store_id,
            &fixture.device_id,
            fixture.device_public_key.as_str(),
            fixture.signing_public_key.as_str(),
            fixture.records,
        )
        .await?;
    assert!(status.access_granted);
    assert_eq!(replacement.vault.store_id, fixture.store_id);
    assert_eq!(replacement.vault.architecture.vault_type, VaultType::Simple);
    assert_eq!(replacement.device.id, fixture.device_id);
    assert!(
        replacement.device.identity_private_key.expose_secret()
            == fixture.device_secret.expose_secret()
    );
    Ok(())
}

#[wasm_bindgen_test]
async fn extension_import_rejects_a_grant_for_an_inactive_identity() -> anyhow::Result<()> {
    let fixture = import_fixture(false).await?;
    let mut other_identity = NookVaultManager::new();
    other_identity
        .begin_local_identity_creation("Other")
        .await
        .map_err(|error| anyhow::anyhow!("begin other identity: {error:?}"))?;
    other_identity
        .legacy_pin_fixture("other identity pin".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect other identity: {error:?}"))?;
    let selected_device_id = other_identity.device.id.clone();
    let selected_device_secret = other_identity.device.identity_private_key.clone();
    assert_ne!(selected_device_id, fixture.device_id);

    let (mut importer, _) = replacement_manager(&fixture).await?;
    importer.device.id.clone_from(&selected_device_id);
    importer
        .device
        .identity_private_key
        .clone_from(&selected_device_secret);

    let result = importer
        .import_extension_event_log_records(
            &fixture.store_id,
            &fixture.device_id,
            fixture.device_public_key.as_str(),
            fixture.signing_public_key.as_str(),
            fixture.records,
        )
        .await;

    assert!(result.is_err());
    assert_eq!(importer.device.id, selected_device_id);
    assert!(
        importer.device.identity_private_key.expose_secret()
            == selected_device_secret.expose_secret()
    );
    importer
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    Ok(())
}

#[wasm_bindgen_test]
async fn invalid_encrypted_catalog_keeps_signed_extension_update_receipt() -> anyhow::Result<()> {
    use crate::TypedInput;
    use crate::manager::NookExternalEventLogRecords;
    use crate::manager::search_catalog::extension_hint::NookExtensionLocalEventLogUpdate;
    use nook_core::{
        AgeArmoredCiphertext, DeviceId, EncryptedSearchCatalogBucket, ExtensionEventCount,
        SearchCatalogHintContext, SearchCatalogHintSignRequest, SignedSearchCatalogHint,
    };
    use tsify::Ts;

    let fixture = import_fixture(true).await?;
    let store_id = StoreId::parse(&fixture.store_id)?;
    let device_id = DeviceId::parse(&fixture.device_id)?;
    let store = NookDatabase::load_local_event_store(store_id.as_str()).await?;
    let graph = store.load_graph(store_id.as_str())?;
    let encoded = SignedSearchCatalogHint::sign(SearchCatalogHintSignRequest {
        context: SearchCatalogHintContext {
            store_id: &store_id,
            graph: &graph,
        },
        issuer: &device_id,
        signer: &fixture.signer,
        buckets: vec![EncryptedSearchCatalogBucket {
            bucket: 1.into(),
            ciphertext: AgeArmoredCiphertext::from_trusted_armored(
                "-----BEGIN AGE ENCRYPTED FILE-----\n-----END AGE ENCRYPTED FILE-----\n".to_owned(),
            ),
        }],
    })?;
    let (mut replacement, _) = replacement_manager(&fixture).await?;
    let update = serde_json::json!({
        "vaultStoreId": fixture.store_id,
        "deviceId": fixture.device_id,
        "devicePublicKey": fixture.device_public_key,
        "deviceSigningPublicKey": fixture.signing_public_key,
        "catalogHint": { "kind": "sealed", "encoded": encoded },
    });
    let update = js_sys::JSON::parse(&serde_json::to_string(&update)?)
        .map_err(|_| anyhow::anyhow!("construct typed event update fixture"))?;
    let expected_count = fixture.records.len();
    let update = NookExternalEventLogRecords(fixture.records)
        .with_local_update(&Ts::<NookExtensionLocalEventLogUpdate>::new_unchecked(
            update,
        ))
        .map_err(|error| anyhow::anyhow!("decode typed event update fixture: {error:?}"))?;
    let status = replacement
        .import_extension_local_event_log_update_js(update)
        .await
        .and_then(|status| status.to_object())
        .map_err(|error| anyhow::anyhow!("signed event update should be admitted: {error:?}"))?
        .decode()?;
    assert!(status.access_granted);
    assert_eq!(
        status.event_count,
        ExtensionEventCount::from(u32::try_from(expected_count)?)
    );
    assert_eq!(status.vault_store_id.as_str(), fixture.store_id);
    assert!(
        NookDatabase::load_secret_search_catalog_buckets(&fixture.store_id)
            .await?
            .is_empty()
    );
    Ok(())
}

#[path = "event_log_browser_tests/catalog_handoff_tests.rs"]
mod catalog_handoff;

#[path = "event_log_browser_tests/listed_vault_tests.rs"]
mod listed_vault;

#[wasm_bindgen_test]
async fn denied_extension_import_restores_session_and_active_projection() -> anyhow::Result<()> {
    let fixture = import_fixture(false).await?;
    let (mut replacement, previous_store_id) = replacement_manager(&fixture).await?;
    let unrelated_signing_key = SigningIdentity::generate()?.0.public_key();
    let status = replacement
        .import_extension_event_log_records(
            &fixture.store_id,
            &fixture.device_id,
            fixture.device_public_key.as_str(),
            unrelated_signing_key.as_str(),
            fixture.records,
        )
        .await?;
    assert!(!status.access_granted);
    assert_rollback(&replacement, &previous_store_id).await
}

#[wasm_bindgen_test]
async fn locked_external_import_preserves_prior_vault() -> anyhow::Result<()> {
    let mut source = NookVaultManager::new();
    source.application = VaultApplication::Simple;
    source
        .delete_local_browser_data()
        .await
        .map_err(|error| anyhow::anyhow!("clear browser data: {error:?}"))?;
    source
        .legacy_pin_fixture("correct horse battery staple".to_owned())
        .await
        .map_err(|error| anyhow::anyhow!("protect device: {error:?}"))?;
    let identity = source.device_identity()?;
    source.initialize_genesis_vault(&identity)?;
    source.vault.store_id = nook_core::StoreId::generate()?.to_string();
    source.bootstrap_event_log_genesis().await?;
    let imported_store_id = source.vault.store_id.clone();
    let records = source
        .export_event_log_records()
        .await?
        .into_iter()
        .map(|record| ExternalEventLogRecord {
            event_id: record.event_id,
            event: record.event,
        })
        .collect::<Vec<_>>();

    let previous_store_id = nook_core::StoreId::generate()?.to_string();
    let previous_projection = nook_core::VaultRecordSet::serialize_yaml_with_name_architecture(
        &[],
        VaultStoreIdentityRef::Assigned(&previous_store_id),
        VaultNameRef::Named("Empty local vault"),
        VaultVersionWrite::Initial,
        &VaultArchitecture::default(),
    )?;
    NookDatabase::import_vault_blob(ImportVaultBlobRequest {
        content: previous_projection.as_str(),
    })
    .await?;
    NookDatabase::switch_active_vault(&previous_store_id).await?;

    let mut importer = NookVaultManager::new();
    importer.application = VaultApplication::Simple;
    importer.vault.store_id.clone_from(&previous_store_id);
    importer.reset_vault_session();
    let _ = importer.sync_external_event_log_records(records).await?;
    assert_eq!(importer.vault.store_id, imported_store_id);

    let registry = NookDatabase::list_vault_registry_entries().await?;
    assert!(
        registry
            .iter()
            .any(|entry| entry.store_id == previous_store_id),
        "previous empty local vault must remain registered after import"
    );
    assert!(
        registry
            .iter()
            .any(|entry| entry.store_id == imported_store_id),
        "imported provider vault must be registered"
    );
    assert!(
        matches!(
            NookDatabase::load_vault_blob(&previous_store_id).await?,
            VaultSnapshotLookup::Stored(_)
        ),
        "previous vault blob must survive import-as-new-vault"
    );
    let local_vaults = list_local_vaults()
        .await
        .map_err(|error| anyhow::anyhow!("list local vaults: {error:?}"))?;
    assert_eq!(local_vaults.len(), 2);

    let stranger = DeviceIdentity::generate()?;
    let status = VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
        records: &importer.stored_records_snapshot(),
        identity: &stranger,
    })?;
    assert_eq!(status, ConnectAccessStatus::NeedsEnrollment);
    Ok(())
}

#[wasm_bindgen_test]
async fn staged_extension_import_without_ancestors_restores_session_and_active_projection()
-> anyhow::Result<()> {
    let mut fixture = import_fixture(true).await?;
    let dependent_index = fixture
        .records
        .iter()
        .position(|record| !record.event.body.parents.is_empty())
        .ok_or_else(|| anyhow::anyhow!("candidate update event is missing"))?;
    let dependent = fixture.records.remove(dependent_index);
    for record in &fixture.records {
        NookDatabase::remove_event_fixture(EventDbRemoveEventFixture {
            store_id: &fixture.store_id,
            event_id: &record.event_id,
        })
        .await?;
    }
    let (mut replacement, previous_store_id) = replacement_manager(&fixture).await?;
    let status = replacement
        .import_extension_event_log_records(
            &fixture.store_id,
            &fixture.device_id,
            fixture.device_public_key.as_str(),
            fixture.signing_public_key.as_str(),
            vec![dependent],
        )
        .await?;
    assert!(!status.access_granted);
    assert_rollback(&replacement, &previous_store_id).await
}
