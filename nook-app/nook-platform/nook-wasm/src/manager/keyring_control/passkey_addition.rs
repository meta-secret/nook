//! Add a keyring a sync provider holds to this browser, proven by its
//! passkey. The passkey re-derives the member's app key and event signer;
//! Rust decides the addition against the source's keyring log, and the
//! keyring log, the directory entry under the original id, and the
//! passkey-protected keyring entry are written in one transaction.

use crate::NookError;
use crate::manager::session::DeviceAuthentication;
use crate::{TypedInput, TypedOutput};
use nook_core::{AddedKeyringSelection, KeyringId, ProviderKeyringLogEvents};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::NookDatabase;
use crate::manager::NookVaultManager;
use crate::manager::access_check::NookProviderSource;
use crate::public_api::{CheckedPasskey, DerivedPasskey};
use crate::storage::keyring::LocalKeyStoreDbSaveAddedPasskeyKeyring;

/// The keyring added to this browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookKeyringAdded {
    #[tsify(type = "string")]
    pub keyring_id: KeyringId,
    pub selection: AddedKeyringSelection,
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Ask for one passkey and add the keyring it opens at the source to
    /// this browser, under the keyring's original id. The passkey must
    /// re-derive a member app key and the signer the keyring's log lists
    /// for it; otherwise nothing changes. The keyring in use stays
    /// selected; when none is, the added one is. Its vaults open through
    /// the keyring's mounts, as for any member.
    #[wasm_bindgen]
    pub async fn add_keyring_with_passkey(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
        rp_id: &str,
    ) -> Result<tsify::Ts<NookKeyringAdded>, crate::NookRejection> {
        self.clear_keyring_passkey_check();
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let passkey = CheckedPasskey { rp_id }.derive().await?;
        self.add_passkey_member(&source, keyring_id, passkey)
            .await
            .map_err(Into::into)
    }

    /// Open with the passkey checked on the current recovery list. Re-read
    /// membership on Open so a revoked key cannot be added from an old check.
    pub async fn open_keyring_with_checked_passkey(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
    ) -> Result<tsify::Ts<NookKeyringAdded>, crate::NookRejection> {
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let passkey = self.take_checked_keyring(&source, &keyring_id)?;
        self.add_passkey_member(&source, keyring_id, passkey)
            .await
            .map_err(Into::into)
    }
}

impl NookVaultManager {
    async fn add_passkey_member(
        &mut self,
        source: &NookProviderSource,
        keyring_id: KeyringId,
        passkey: DerivedPasskey,
    ) -> Result<tsify::Ts<NookKeyringAdded>, NookError> {
        let events = self
            .keyring_source(source)
            .await?
            .keyring_events(&keyring_id)
            .await?;
        let keyring_logs = [ProviderKeyringLogEvents {
            keyring_id: keyring_id.clone(),
            events,
        }];
        let selection =
            NookDatabase::save_added_passkey_keyring(LocalKeyStoreDbSaveAddedPasskeyKeyring {
                app_key: &passkey.app_key,
                record: &passkey.record,
                signer: &passkey.signer,
                keyring_id: &keyring_id,
                keyring_logs: &keyring_logs,
            })
            .await?;
        if selection == AddedKeyringSelection::InUse {
            self.reset_vault_session();
            let signing_key = nook_core::DeviceSigningPublicKey::try_from(&passkey.signer)
                .map_err(nook_core::EventError::from)?;
            self.use_unlocked_app_key(&passkey.app_key, signing_key);
            self.device.authentication = DeviceAuthentication::Passkey;
            self.device.ceremony_rp = passkey.ceremony_rp;
        }
        Ok(NookKeyringAdded {
            keyring_id,
            selection,
        }
        .encode()?)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::public_api::NookRemoteSource;
    use crate::storage::local_folder::LocalFolderHandles;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{
        AppKey, DeviceKeyProtectionSetup, PasskeyDeviceIdentityMaterial, PasskeyMemberSigner,
        PasskeyRecoveryInput, PasskeyRecoveryRequest, WebAuthnCredentialId, WebAuthnPrfOutput,
        WebAuthnUserHandle,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    const CREDENTIAL_ID: [u8; 32] = [7; 32];
    const PRF_OUTPUT: [u8; 32] = [21; 32];

    /// What the same passkey re-derives on another browser.
    fn recovered(
        setup: &DeviceKeyProtectionSetup,
    ) -> anyhow::Result<PasskeyDeviceIdentityMaterial> {
        Ok(
            PasskeyRecoveryRequest::deterministic().recover(&PasskeyRecoveryInput {
                credential_id: &WebAuthnCredentialId::try_from(CREDENTIAL_ID.to_vec())?,
                user_handle: &WebAuthnUserHandle::try_from(setup.user_handle().as_ref().to_vec())?,
                prf_output: &WebAuthnPrfOutput::try_from(PRF_OUTPUT.to_vec())?,
            })?,
        )
    }

    async fn check_member(
        manager: &mut NookVaultManager,
        source: &NookProviderSource,
        material: &PasskeyDeviceIdentityMaterial,
        family: &KeyringId,
    ) -> anyhow::Result<()> {
        let PasskeyMemberSigner::Derived(signer) = material.signer() else {
            anyhow::bail!("missing passkey signer");
        };
        let key = DerivedPasskey {
            ceremony_rp: nook_core::CreationRpId::Observed(nook_core::ObservedRpId::try_from(
                "nokey.sh".to_owned(),
            )?),
            fingerprint: nook_auth2::CredentialFingerprint::from(
                &nook_core::WebAuthnCredentialId::try_from(CREDENTIAL_ID.to_vec())?,
            )
            .into(),
            app_key: AppKey::try_from(material.identity_secret())?,
            record: material.record().clone(),
            signer: signer.clone(),
        };
        let contents = manager.provider_source_contents(source).await?;
        let report =
            WasmFixture::js(manager.check_keyring_with(source.clone(), contents, key))?.decode()?;
        assert!(
            report
                .keyrings
                .iter()
                .any(|keyring| &keyring.keyring_id == family
                    && keyring.outcome == nook_core::KeyringCheckOutcome::Opens)
        );
        Ok(())
    }

    async fn verify_checked_key_scope(
        manager: &mut NookVaultManager,
        source: &NookProviderSource,
        material: &PasskeyDeviceIdentityMaterial,
        family: &KeyringId,
    ) -> anyhow::Result<()> {
        check_member(manager, source, material, family).await?;
        assert!(
            NookDatabase::load_keyring_directory()
                .await?
                .keyrings()
                .is_empty()
        );
        manager.lock_device_identity();
        assert!(
            manager
                .open_keyring_with_checked_passkey(&source.encode()?, family.to_string())
                .await
                .is_err()
        );
        for (other_source, other_id) in [
            (NookProviderSource::CurrentProvider, family.clone()),
            (source.clone(), KeyringId::generate()?),
        ] {
            check_member(manager, source, material, family).await?;
            assert!(
                manager
                    .open_keyring_with_checked_passkey(
                        &other_source.encode()?,
                        other_id.to_string()
                    )
                    .await
                    .is_err()
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn a_passkey_keyring_is_added_on_another_browser_and_signs_as_its_member()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        let setup = DeviceKeyProtectionSetup::generate()?;
        WasmFixture::js(
            manager
                .recover_device_protection_with_passkey_material(
                    CREDENTIAL_ID.to_vec(),
                    setup.user_handle().as_ref().to_vec(),
                    PRF_OUTPUT.to_vec(),
                )
                .await,
        )?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let material = recovered(&setup)?;
        let PasskeyMemberSigner::Derived(signer) = material.signer() else {
            anyhow::bail!("a passkey-derived app key derives its signer");
        };
        let derived = nook_core::DeviceSigningPublicKey::try_from(signer)?;
        assert_eq!(
            nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?),
            derived
        );
        let family = NookDatabase::load_keyring_directory()
            .await?
            .selected()?
            .keyring_id
            .clone();
        let events = NookDatabase::load_keyring_log(&family)
            .await?
            .storage_bytes()?;
        let folder = format!("checked-{}", family.as_str());
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&folder).await?;
        handles.write_keyring_log(&folder, &family, &events).await?;
        let source = NookProviderSource::Remote(NookRemoteSource::LocalFolder {
            handle_id: nook_core::LocalFolderHandleId::try_from(folder.clone())?,
        });
        for expected in [
            AddedKeyringSelection::InUse,
            AddedKeyringSelection::BesideKeyringInUse,
        ] {
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            handles.register_private_folder(&folder).await?;
            if expected == AddedKeyringSelection::BesideKeyringInUse {
                WasmFixture::js(manager.protect_passkey_fixture().await)?;
            }
            let current = manager.device_id();

            if expected == AddedKeyringSelection::InUse {
                verify_checked_key_scope(&mut manager, &source, &material, &family).await?;
            }
            check_member(&mut manager, &source, &material, &family).await?;
            let added = WasmFixture::js(
                manager
                    .open_keyring_with_checked_passkey(&source.encode()?, family.to_string())
                    .await,
            )?
            .decode()?;
            assert_eq!(added.selection, expected);
            let expected_rp = match expected {
                AddedKeyringSelection::InUse => nook_core::CreationRpId::Observed(
                    nook_core::ObservedRpId::try_from("nokey.sh".to_owned())?,
                ),
                AddedKeyringSelection::BesideKeyringInUse => nook_core::CreationRpId::Unrecorded,
            };
            assert_eq!(manager.device.ceremony_rp, expected_rp);
            assert!(!NookDatabase::load_keyring_log(&family).await?.is_empty());
            assert!(
                manager
                    .open_keyring_with_checked_passkey(&source.encode()?, family.to_string())
                    .await
                    .is_err()
            );
            if expected == AddedKeyringSelection::BesideKeyringInUse {
                assert_eq!(manager.device_id(), current);
                WasmFixture::js(manager.activate_local_keyring(family.to_string()).await)?;
                WasmFixture::js(manager.unlock_device_identity(PRF_OUTPUT.to_vec()).await)?;
            }
            assert_eq!(
                nook_core::DeviceSigningPublicKey::from(&manager.ensure_signing_identity().await?),
                derived
            );
            assert_eq!(
                WasmFixture::js(manager.device_protection_status().await)?,
                nook_core::DeviceProtectionStatus::Unlocked
            );
        }
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
