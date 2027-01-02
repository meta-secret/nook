use super::*;
use crate::EventDbRemoveEventFixture;
use crate::VaultSnapshotLookup;
use crate::keyring::NookKeyringDirectorySelectionKind;
use crate::manager::search_catalog::extension_hint::{
    NookEncryptedSearchCatalogHint, NookExtensionLocalEventLogUpdate,
};
use crate::manager::{NookExternalEventLogRecords, OutboxTarget, ProviderCacheRef, SyncOutbox};
use crate::storage::keyring::StoredKeyringProtection;
use crate::test_fixtures::FixtureFailure;
use crate::test_fixtures::WasmFixture;
use crate::{
    DeviceProtectionDeviceModeState, IdbPutStringRequest, ImportVaultBlobRequest, NookDatabase,
};
use anyhow::Context as _;
use nook_core::ActiveVaultScope;
use nook_core::AppKeyMembership;

use crate::storage::keyring;
use crate::vault_api_local::list_local_vaults;
use nook_core::{
    AppKey, ConnectAccessStatus, DeviceAccessKeyringState, DeviceKeyProtectionSetup, DeviceMode,
    DeviceProtectionStatus, KeyringId, KeyringSelection, SigningIdentity, VaultApplication,
    VaultArchitecture, VaultFormatDocument, VaultNameRef, VaultOperation, VaultStoreIdentity,
    VaultStoreIdentityRef, VaultType, VaultVersionWrite,
};
use nook_core::{AssessConnectAccessRequest, VaultMetaState};
use secrecy::ExposeSecret;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn stale_tab_cannot_recreate_a_retired_signer() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    NookDatabase::clear_keyring_directory_for_test().await?;
    let app_key = AppKey::generate();
    manager.protect_test_identity(&app_key).await?;
    let established =
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?);
    let mut reopened = NookVaultManager::new();
    reopened.set_test_app_key(&app_key);
    assert_eq!(
        nook_core::DeviceSigningPublicKey::from(&reopened.ensure_signing_identity().await?),
        established
    );
    NookDatabase::clear_keyring_directory_for_test().await?;
    assert!(manager.ensure_signing_identity().await.is_err());
    assert!(matches!(
        NookDatabase::load_entry_for_app_id(app_key.app_id()).await?,
        StoredKeyringProtection::Unprotected
    ));
    assert_eq!(
        manager.event_log.signing_public_key,
        nook_core::DeviceSigningPublicKey::Unavailable
    );
    Ok(())
}

#[wasm_bindgen_test]
async fn passkey_protection_bootstraps_the_initial_keyring() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    let setup = DeviceKeyProtectionSetup::generate()?;

    manager
        .finish_device_protection_with_mode(
            vec![7u8; 32],
            setup.user_handle().as_ref().to_vec(),
            setup.prf_input().as_ref().to_vec(),
            vec![21u8; 32],
            DeviceMode::Standard,
        )
        .await
        .map_err(FixtureFailure::from)
        .context("protect device with passkey")?;
    assert_eq!(
        WasmFixture::js(manager.device_protection_device_mode().await)?,
        DeviceProtectionDeviceModeState::AntiHacker
    );
    let request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build keyring snapshot request")?;
    let snapshot = request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve keyring snapshot")?;

    assert_eq!(snapshot.length(), 1);
    assert_eq!(
        snapshot
            .keyring(0)
            .map_err(FixtureFailure::from)
            .context("read initial keyring")?
            .label(),
        "Personal"
    );
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn local_keyrings_reopen_only_their_own_protected_signer() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    manager
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect first keyring")?;
    let first_request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build first keyring snapshot")?;
    let first_snapshot = first_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve first keyring snapshot")?;
    assert_eq!(first_snapshot.length(), 1);
    assert_eq!(
        first_snapshot.selection_kind(),
        NookKeyringDirectorySelectionKind::Selected
    );
    let first_keyring = first_snapshot
        .keyring(0)
        .map_err(FixtureFailure::from)
        .context("read first keyring")?;
    assert_eq!(first_keyring.label(), "Personal");
    let first_keyring_id = first_keyring.keyring_id();
    let first_app_id = manager.device_id();
    let first_signing_public_key =
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?);

    manager
        .begin_local_keyring_creation("Work")
        .await
        .map_err(FixtureFailure::from)
        .context("begin second keyring")?;
    manager
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect second keyring")?;
    let second_request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build second keyring snapshot")?;
    let second_snapshot = second_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve second keyring snapshot")?;
    let second_keyring_id: String = second_snapshot
        .selected_keyring_id()
        .map_err(FixtureFailure::from)
        .context("read second keyring")?
        .into();
    let second_app_id = manager.device_id();

    let observer = NookVaultManager::new();
    let observer_request = observer
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build observer keyring snapshot")?;
    let observer_snapshot = observer_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve observer keyring snapshot")?;
    assert_eq!(
        observer_snapshot
            .selected_keyring_id()
            .map_err(FixtureFailure::from)
            .context("read observer keyring")?,
        second_keyring_id
    );
    assert_eq!(
        observer_snapshot
            .device_access()
            .device_id()
            .value()
            .map_err(FixtureFailure::from)
            .context("read observer app id")?,
        second_app_id
    );
    let second_signing_public_key =
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?);
    assert_ne!(first_signing_public_key, second_signing_public_key);

    manager
        .activate_local_keyring(first_keyring_id.clone())
        .await
        .map_err(FixtureFailure::from)
        .context("select first keyring")?;
    assert_eq!(manager.device_id(), first_app_id);
    NookDatabase::select_local_keyring(KeyringId::parse(&second_keyring_id)?).await?;
    assert_eq!(
        manager
            .local_keyring_recovery_app_id()
            .await
            .map_err(FixtureFailure::from)
            .context("read first recovery app id")?,
        first_app_id
    );
    manager
        .unlock_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("unlock first keyring")?;
    assert_eq!(
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?),
        first_signing_public_key
    );
    manager.lock_device_identity();
    assert_eq!(manager.device_id(), first_app_id);
    assert_eq!(
        manager
            .local_keyring_recovery_app_id()
            .await
            .map_err(FixtureFailure::from)
            .context("read retained recovery app id")?,
        first_app_id
    );
    manager
        .unlock_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("unlock retained first keyring")?;
    assert_eq!(manager.device_id(), first_app_id);

    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn simple_genesis_uses_the_tabs_app_key_after_another_tab_switches_keyring()
-> anyhow::Result<()> {
    let mut first_tab = NookVaultManager::new();
    first_tab
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    first_tab
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect first keyring")?;
    let first_key = first_tab.device_identity()?;
    let first_keyring_id = match NookDatabase::load_keyring_directory()
        .await?
        .keyring_for_app_key(&first_key)?
    {
        AppKeyMembership::Enrolled(keyring_id) => keyring_id,
        AppKeyMembership::Unenrolled => {
            return Err(anyhow::anyhow!("first keyring is missing"));
        }
    };

    let mut second_tab = NookVaultManager::new();
    second_tab
        .begin_local_keyring_creation("Work")
        .await
        .map_err(FixtureFailure::from)
        .context("begin second keyring")?;
    second_tab
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect second keyring")?;
    let selected_by_second_tab = NookDatabase::load_keyring_directory()
        .await?
        .selected()?
        .keyring_id
        .clone();
    assert_ne!(selected_by_second_tab, first_keyring_id);

    let pending = first_tab
        .initialize_genesis_vault_with_keyring(&first_key)
        .await?;

    assert_eq!(pending.keyring_id, first_keyring_id);
    assert_eq!(
        NookDatabase::load_keyring_directory().await?.selection(),
        &KeyringSelection::Selected(selected_by_second_tab),
    );
    first_tab
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn locked_passkey_tab_ignores_another_tabs_selection() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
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
        .map_err(FixtureFailure::from)
        .context("protect first passkey keyring")?;
    let first_app_id = manager.device_id();
    let first_request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build first keyring snapshot")?;
    let first_snapshot = first_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve first keyring snapshot")?;
    let first_keyring_id: String = first_snapshot
        .selected_keyring_id()
        .map_err(FixtureFailure::from)
        .context("read first keyring")?
        .into();

    manager
        .begin_local_keyring_creation("Work")
        .await
        .map_err(FixtureFailure::from)
        .context("begin second keyring")?;
    manager
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect second wrapped passkey keyring")?;
    let second_request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build second keyring snapshot")?;
    let second_snapshot = second_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve second keyring snapshot")?;
    let second_keyring_id: String = second_snapshot
        .selected_keyring_id()
        .map_err(FixtureFailure::from)
        .context("read second keyring")?
        .into();

    manager
        .activate_local_keyring(first_keyring_id.clone())
        .await
        .map_err(FixtureFailure::from)
        .context("select first passkey keyring")?;
    manager
        .unlock_device_identity(first_prf_output.clone())
        .await
        .map_err(FixtureFailure::from)
        .context("unlock first passkey keyring")?;
    NookDatabase::select_local_keyring(KeyringId::parse(&second_keyring_id)?).await?;
    manager.lock_device_identity();
    let retained_request = manager
        .keyring_directory_snapshot_request()
        .map_err(FixtureFailure::from)
        .context("build retained keyring snapshot")?;
    let retained_snapshot = retained_request
        .resolve()
        .await
        .map_err(FixtureFailure::from)
        .context("resolve retained keyring snapshot")?;
    assert_eq!(
        retained_snapshot
            .selected_keyring_id()
            .map_err(FixtureFailure::from)
            .context("read retained keyring")?,
        first_keyring_id
    );
    assert_eq!(
        retained_snapshot
            .device_access()
            .device_id()
            .value()
            .map_err(FixtureFailure::from)
            .context("read retained app id")?,
        first_app_id
    );
    assert_eq!(
        retained_snapshot.device_access().keyring_state(),
        DeviceAccessKeyringState::Locked
    );

    assert_eq!(
        manager
            .device_protection_status()
            .await
            .map_err(FixtureFailure::from)
            .context("read retained protection")?,
        DeviceProtectionStatus::Passkey
    );
    assert_eq!(
        manager
            .device_protection_device_mode()
            .await
            .map_err(FixtureFailure::from)
            .context("read retained device mode")?,
        DeviceProtectionDeviceModeState::AntiHacker
    );
    let options = manager
        .passkey_unlock_options()
        .await
        .map_err(FixtureFailure::from)
        .context("read retained passkey options")?;
    assert_eq!(
        WasmFixture::js(options.credential_id())?.to_vec(),
        first_credential
    );
    assert_eq!(
        WasmFixture::js(options.prf_input())?.to_vec(),
        first_prf_input
    );
    assert_eq!(
        manager
            .local_keyring_recovery_app_id()
            .await
            .map_err(FixtureFailure::from)
            .context("read retained recovery app id")?,
        first_app_id
    );
    manager
        .unlock_device_identity(first_prf_output)
        .await
        .map_err(FixtureFailure::from)
        .context("unlock retained passkey keyring")?;
    assert_eq!(manager.device_id(), first_app_id);

    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn simple_genesis_preserves_the_keyrings_signer() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    manager
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect keyring")?;
    let app_key = manager.device_identity()?;
    let pending = manager
        .initialize_genesis_vault_with_keyring(&app_key)
        .await?;

    manager.bootstrap_simple_event_log_genesis(&pending).await?;

    let entry = match NookDatabase::load_entry_for_app_id(app_key.app_id()).await? {
        StoredKeyringProtection::Protected(value) => Ok(value),
        StoredKeyringProtection::Unprotected => {
            Err(anyhow::anyhow!("protected key store entry is missing"))
        }
    }?;
    assert_eq!(
        entry.signing_public_key(&app_key)?,
        nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?)
    );
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn failed_reprotection_zeroizes_the_existing_local_app_key() -> anyhow::Result<()> {
    let mut manager = NookVaultManager::new();
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    manager
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect keyring")?;
    NookDatabase::idb_put_string(IdbPutStringRequest {
        key: keyring::PENDING_SIMPLE_GENESIS_KEY,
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
            .map_err(FixtureFailure::from)
            .context("read protection after failed replacement")?,
        DeviceProtectionStatus::Passkey
    );
    NookDatabase::idb_delete_key(keyring::PENDING_SIMPLE_GENESIS_KEY).await?;
    manager
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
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
        .map_err(FixtureFailure::from)
        .context("clear browser-WASM keyring fixture")?;
    source
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect extension device identity")?;
    let app_key = source.device_identity()?;
    source.initialize_genesis_vault(&app_key)?;
    source.vault.store_id = nook_core::StoreId::generate()?.to_string();
    source.bootstrap_event_log_genesis().await?;
    source.persist_projection_cache().await?;
    if with_update {
        source
            .append_vault_operations(vec![VaultOperation::VaultCleared])
            .await
            .context("append candidate update")?;
    }
    let signer = source.ensure_signing_identity().await?;
    let signing_public_key = nook_core::DeviceSigningPublicKey::from(&signer);
    let records = source
        .export_event_log_records()
        .await?
        .into_iter()
        .map(ExternalEventLogRecord::from)
        .collect();
    Ok(ImportFixture {
        records,
        store_id: source.vault.store_id.clone(),
        device_id: source.device.id.clone(),
        device_secret: source.device.identity_private_key.clone(),
        device_public_key: app_key.public_key(),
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
    replacement.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
    replacement.event_log.signing_public_key =
        nook_core::DeviceSigningPublicKey::Ed25519Hex("ab".repeat(32));
    replacement.event_log.key_epoch = crate::storage::event_db::StoredKeyEpoch::Recorded(
        nook_core::EventId::from_sha256_hex(&"ab".repeat(32))?,
    );
    replacement.sync_outbox = SyncOutbox::Bound(OutboxTarget {
        provider: ProviderCacheRef::from("previous-provider"),
        connection: WasmFixture::github_connection("previous-access-token", "previous/repository")?,
    });
    Ok((replacement, previous_store_id))
}

async fn assert_rollback(
    manager: &NookVaultManager,
    previous_keys: &nook_core::VaultKeys,
    previous_store_id: &str,
) -> anyhow::Result<()> {
    assert_eq!(manager.vault.store_id, previous_store_id);
    assert_eq!(manager.vault.crypto.keys()?, previous_keys);
    assert_eq!(
        manager.event_log.signing_public_key.as_str(),
        "ab".repeat(32)
    );
    assert_eq!(
        manager.event_log.key_epoch,
        crate::storage::event_db::StoredKeyEpoch::Recorded(nook_core::EventId::from_sha256_hex(
            &"ab".repeat(32)
        )?)
    );
    let SyncOutbox::Bound(target) = &manager.sync_outbox else {
        anyhow::bail!("the rollback keeps the previous outbox");
    };
    assert_eq!(target.provider, ProviderCacheRef::from("previous-provider"));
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
        VaultFormatDocument::from(projection.as_str()).store_id()?,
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
        .import_extension_event_log_records(ExtensionImportRequest {
            source: ExtensionImportSource::Update(NookExtensionLocalEventLogUpdate {
                vault_store_id: StoreId::parse(&fixture.store_id)?,
                device_id: nook_core::AppId::parse(&fixture.device_id)?,
                device_public_key: fixture.device_public_key,
                device_signing_public_key: fixture.signing_public_key,
                catalog_hint: NookEncryptedSearchCatalogHint::Absent,
            }),
            records: fixture.records,
        })
        .await?;
    let receipt = nook_companion_core::ExtensionEventLogProjection::try_from(&status)?;
    assert!(receipt.access_granted);
    assert_eq!(receipt.vault_store_id, StoreId::parse(&fixture.store_id)?);
    assert_eq!(receipt.heads, replacement.event_log.heads);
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
async fn extension_import_rejects_a_grant_for_an_inactive_keyring() -> anyhow::Result<()> {
    let fixture = import_fixture(false).await?;
    let mut other_keyring = NookVaultManager::new();
    other_keyring
        .begin_local_keyring_creation("Other")
        .await
        .map_err(FixtureFailure::from)
        .context("begin other keyring")?;
    other_keyring
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect other keyring")?;
    let selected_device_id = other_keyring.device.id.clone();
    let selected_device_secret = other_keyring.device.identity_private_key.clone();
    assert_ne!(selected_device_id, fixture.device_id);

    let (mut importer, _) = replacement_manager(&fixture).await?;
    importer.device.id.clone_from(&selected_device_id);
    importer
        .device
        .identity_private_key
        .clone_from(&selected_device_secret);

    let result = importer
        .import_extension_event_log_records(ExtensionImportRequest {
            source: ExtensionImportSource::Update(NookExtensionLocalEventLogUpdate {
                vault_store_id: StoreId::parse(&fixture.store_id)?,
                device_id: nook_core::AppId::parse(&fixture.device_id)?,
                device_public_key: fixture.device_public_key,
                device_signing_public_key: fixture.signing_public_key,
                catalog_hint: NookEncryptedSearchCatalogHint::Absent,
            }),
            records: fixture.records,
        })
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
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    Ok(())
}

#[wasm_bindgen_test]
async fn invalid_encrypted_catalog_keeps_signed_extension_update_receipt() -> anyhow::Result<()> {
    use nook_core::{
        AgeArmoredCiphertext, AppId, EncryptedSearchCatalogBucket, ExtensionEventCount,
        SearchCatalogHintContext, SearchCatalogHintSignRequest, SignedSearchCatalogHint,
    };
    use tsify::Ts;

    let fixture = import_fixture(true).await?;
    let store_id = StoreId::parse(&fixture.store_id)?;
    let device_id = AppId::parse(&fixture.device_id)?;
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
        .map_err(FixtureFailure::from)
        .context("decode typed event update fixture")?;
    let status = replacement
        .import_extension_local_event_log_update_js(update)
        .await
        .and_then(|status| status.to_object())
        .map_err(FixtureFailure::from)
        .context("signed event update should be admitted")?;
    let status: nook_core::ImportedExtensionEventLog =
        serde_wasm_bindgen::from_value(status.into()).map_err(crate::NookError::from)?;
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
    let previous_keys = replacement.vault.crypto.keys()?.clone();
    let expected_count = u32::try_from(fixture.records.len())?;
    let unrelated_signing_key = "cd".repeat(32);
    let status = WasmFixture::js(
        replacement
            .import_extension_event_log_records_js(
                &fixture.store_id,
                &fixture.device_id,
                &replacement.device_public_key(),
                &unrelated_signing_key,
                NookExternalEventLogRecords(fixture.records),
            )
            .await,
    )?;
    let receipt: nook_core::ImportedExtensionEventLog =
        serde_wasm_bindgen::from_value(WasmFixture::js(status.to_object())?.into())
            .map_err(crate::NookError::from)?;
    assert_eq!(receipt.vault_store_id, StoreId::parse(&fixture.store_id)?);
    assert_eq!(receipt.event_count, expected_count.into());
    assert!(!receipt.access_granted);
    assert!(receipt.heads.is_empty());
    assert_rollback(&replacement, &previous_keys, &previous_store_id).await
}

#[wasm_bindgen_test]
async fn locked_external_import_preserves_prior_vault() -> anyhow::Result<()> {
    let mut source = NookVaultManager::new();
    source.application = VaultApplication::Simple;
    source
        .delete_local_browser_data()
        .await
        .map_err(FixtureFailure::from)
        .context("clear browser data")?;
    source
        .protect_passkey_fixture()
        .await
        .map_err(FixtureFailure::from)
        .context("protect device")?;
    let app_key = source.device_identity()?;
    source.initialize_genesis_vault(&app_key)?;
    source.vault.store_id = nook_core::StoreId::generate()?.to_string();
    source.bootstrap_event_log_genesis().await?;
    let imported_store_id = source.vault.store_id.clone();
    let records = source
        .export_event_log_records()
        .await?
        .into_iter()
        .map(ExternalEventLogRecord::from)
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
        .map_err(FixtureFailure::from)
        .context("list local vaults")?;
    assert_eq!(local_vaults.len(), 2);

    let stranger = AppKey::generate();
    let status = VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
        records: &importer.stored_records_snapshot()?,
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
    let previous_keys = replacement.vault.crypto.keys()?.clone();
    let status = replacement
        .import_extension_event_log_records(ExtensionImportRequest {
            source: ExtensionImportSource::Update(NookExtensionLocalEventLogUpdate {
                vault_store_id: StoreId::parse(&fixture.store_id)?,
                device_id: nook_core::AppId::parse(&fixture.device_id)?,
                device_public_key: fixture.device_public_key,
                device_signing_public_key: fixture.signing_public_key,
                catalog_hint: NookEncryptedSearchCatalogHint::Absent,
            }),
            records: vec![dependent],
        })
        .await?;
    let receipt = nook_companion_core::ExtensionEventLogProjection::try_from(&status)?;
    assert!(!receipt.access_granted);
    assert!(receipt.heads.is_empty());
    assert_rollback(&replacement, &previous_keys, &previous_store_id).await
}
