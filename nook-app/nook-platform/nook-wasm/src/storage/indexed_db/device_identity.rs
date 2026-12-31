#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::IdbPutStringRequest;
#[cfg(test)]
use crate::KeyringDbSaveNewProtectedLocalKeyring;
use crate::NookDatabase;
use crate::storage::keyring;
use crate::storage::keyring::ProtectedKeyringLookup;
use crate::storage::keyring::ProtectedLocalKeyring;
use crate::storage::keyring::StoredKeyringProtection;
use nook_core::AppId;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use nook_core::PasskeyRecordMetadata;
#[cfg(test)]
use nook_core::{
    AppKey, DeviceIdentityProtection, DeviceKeyProtectionSetup, PasskeyProtectionInput,
    WebAuthnCredentialId, WebAuthnPrfOutput, WrappedDeviceIdentity,
};

use wasm_bindgen::prelude::wasm_bindgen;

use super::NookError;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use nook_core::DeviceProtectionStatus;

/// Named values required by `NookDatabase::save_wrapped_device_identity`.
#[cfg(test)]
pub(crate) struct SaveWrappedDeviceIdentityRequest<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl NookDatabase {
    async fn device_identity_protection_status()
    -> Result<nook_core::DeviceProtectionStatus, NookError> {
        Ok(match NookDatabase::load_wrapped_device_identity().await? {
            ProtectedKeyringLookup::Configured(identity)
                if matches!(
                    identity.wrapped_identity,
                    nook_core::WrappedDeviceIdentity::WordPin(_)
                ) =>
            {
                DeviceProtectionStatus::DevicePassphrase
            }
            ProtectedKeyringLookup::Configured(_) => DeviceProtectionStatus::Passkey,
            ProtectedKeyringLookup::Unconfigured => DeviceProtectionStatus::Missing,
        })
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceProtectionDeviceModeState {
    Missing = 0,
    Standard = 2,
    AntiHacker = 3,
    DevicePassphrase = 4,
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl NookDatabase {
    async fn device_identity_device_mode() -> Result<DeviceProtectionDeviceModeState, NookError> {
        let ProtectedKeyringLookup::Configured(identity) =
            NookDatabase::load_wrapped_device_identity().await?
        else {
            return Ok(DeviceProtectionDeviceModeState::Missing);
        };
        let ProtectedLocalKeyring {
            wrapped_identity: wrapped,
            ..
        } = *identity;
        Ok(match wrapped {
            WrappedDeviceIdentity::WordPin(_) => DeviceProtectionDeviceModeState::DevicePassphrase,
            WrappedDeviceIdentity::PasskeyDerived(_) => DeviceProtectionDeviceModeState::Standard,
            WrappedDeviceIdentity::PasskeyWrappedLocal(_) => {
                DeviceProtectionDeviceModeState::AntiHacker
            }
        })
    }
}

impl NookDatabase {
    /// The selected local identity's protected app key.
    pub(crate) async fn load_wrapped_device_identity() -> Result<ProtectedKeyringLookup, NookError>
    {
        Ok(match NookDatabase::load_selected_entry().await? {
            StoredKeyringProtection::Protected(entry) => {
                ProtectedKeyringLookup::from(ProtectedLocalKeyring {
                    app_id: entry.app_id().clone(),
                    wrapped_identity: entry.wrapped_app_key(),
                })
            }
            StoredKeyringProtection::Unprotected => ProtectedKeyringLookup::Unconfigured,
        })
    }
}

impl NookDatabase {
    pub(crate) async fn load_wrapped_device_identity_for_app_id(
        app_id: &str,
    ) -> Result<ProtectedKeyringLookup, NookError> {
        let app_id =
            AppId::parse(app_id).map_err(|error| NookError::Database(error.to_string()))?;
        Ok(match NookDatabase::load_entry_for_app_id(&app_id).await? {
            StoredKeyringProtection::Protected(entry) => {
                ProtectedKeyringLookup::from(ProtectedLocalKeyring {
                    app_id: entry.app_id().clone(),
                    wrapped_identity: entry.wrapped_app_key(),
                })
            }
            StoredKeyringProtection::Unprotected => ProtectedKeyringLookup::Unconfigured,
        })
    }
}

/// Test fixture: protect an app key as a new local identity.
#[cfg(test)]
impl NookDatabase {
    pub(crate) fn passkey_fixture(app_key: &AppKey) -> Result<WrappedDeviceIdentity, NookError> {
        let setup = DeviceKeyProtectionSetup::generate()?;
        let credential_id = WebAuthnCredentialId::try_from(setup.user_handle().as_ref().to_vec())?;
        let output = WebAuthnPrfOutput::try_from(vec![41; 32])?;
        Ok(
            DeviceIdentityProtection::from(&app_key.secret_string()).with_passkey(
                &PasskeyProtectionInput {
                    credential_id: &credential_id,
                    user_handle: setup.user_handle(),
                    prf_input: setup.prf_input(),
                    prf_output: &output,
                },
            )?,
        )
    }

    pub(crate) async fn save_wrapped_device_identity(
        request: SaveWrappedDeviceIdentityRequest<'_>,
    ) -> Result<(), NookError> {
        let SaveWrappedDeviceIdentityRequest { app_key, record } = request;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key,
            record,
            label: "Personal",
        })
        .await?;
        Ok(())
    }
}

impl NookDatabase {
    pub(crate) async fn delete_device_identity_for_recovery(
        request: keyring::LocalKeyringRecoveryRequest,
    ) -> Result<keyring::LocalKeyringRecovery, NookError> {
        request.execute().await
    }
}
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use crate::NookError;
    use crate::storage::indexed_db::StoredStringRecord;
    use crate::storage::keyring;
    use crate::storage::keyring::RecoveryTarget;
    use crate::storage::keyring::simple_genesis;
    use rexie::Rexie;

    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn verified_passkey_keyring_metadata_round_trips() -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        assert_eq!(
            NookDatabase::device_identity_protection_status().await?,
            DeviceProtectionStatus::Missing
        );

        let setup = DeviceKeyProtectionSetup::generate()?;
        let output = nook_core::WebAuthnPrfOutput::try_from(vec![21u8; 32])?;
        let secret = setup.user_handle().derive_identity(&output)?;
        let identity = AppKey::try_from(&secret)?;
        let credential = nook_core::WebAuthnCredentialId::try_from(vec![7u8; 32])?;
        let wrapped = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
            credential_id: &credential,
            user_handle: setup.user_handle(),
            prf_input: setup.prf_input(),
        });
        NookDatabase::save_wrapped_device_identity(SaveWrappedDeviceIdentityRequest {
            app_key: &identity,
            record: &wrapped,
        })
        .await?;

        let ProtectedLocalKeyring {
            wrapped_identity: reloaded,
            ..
        } = *match NookDatabase::load_wrapped_device_identity().await? {
            ProtectedKeyringLookup::Configured(value) => Ok(value),
            ProtectedKeyringLookup::Unconfigured => Err(NookError::invariant(
                "wrapped device identity record should exist",
            )),
        }?;
        assert_eq!(
            NookDatabase::device_identity_protection_status().await?,
            DeviceProtectionStatus::Passkey
        );
        assert_eq!(
            Option::<nook_core::PasskeyDeviceProtectionMode>::from(&reloaded),
            Some(nook_core::PasskeyDeviceProtectionMode::Standard)
        );
        assert_eq!(
            NookDatabase::device_identity_device_mode().await?,
            DeviceProtectionDeviceModeState::Standard
        );
        assert_eq!(
            nook_core::WebAuthnUserHandle::try_from(&reloaded)?,
            *setup.user_handle()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn wrapped_passkey_keyring_reports_anti_hacker_mode() -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        let identity = AppKey::generate()?;
        let wrapped = NookDatabase::passkey_fixture(&identity)?;

        NookDatabase::save_wrapped_device_identity(SaveWrappedDeviceIdentityRequest {
            app_key: &identity,
            record: &wrapped,
        })
        .await?;

        assert_eq!(
            NookDatabase::device_identity_device_mode().await?,
            DeviceProtectionDeviceModeState::AntiHacker
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn live_app_id_lookup_is_independent_of_persisted_selection()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        let first_key = AppKey::generate()?;
        let second_key = AppKey::generate()?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;

        let ProtectedLocalKeyring {
            app_id,
            wrapped_identity: reloaded,
        } = *match NookDatabase::load_wrapped_device_identity_for_app_id(
            first_key.app_id().as_str(),
        )
        .await?
        {
            ProtectedKeyringLookup::Configured(value) => Ok(value),
            ProtectedKeyringLookup::Unconfigured => {
                Err(NookError::invariant("first identity record is missing"))
            }
        }?;

        assert_eq!(&app_id, first_key.app_id());
        assert_eq!(reloaded, first_wrapped);
        assert_eq!(
            match NookDatabase::load_wrapped_device_identity().await? {
                ProtectedKeyringLookup::Configured(value) => Ok(value),
                ProtectedKeyringLookup::Unconfigured =>
                    Err(NookError::invariant("selected identity record is missing")),
            }?
            .app_id,
            second_key.app_id().clone()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn recovery_atomically_forgets_app_key_and_keyring_ownership()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        let identity = AppKey::generate()?;
        let wrapped = NookDatabase::passkey_fixture(&identity)?;
        NookDatabase::save_wrapped_device_identity(SaveWrappedDeviceIdentityRequest {
            app_key: &identity,
            record: &wrapped,
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
            value: "pending",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: "vault:store_requestvlt1",
            value: "ciphertext",
        })
        .await?;

        let recovery = NookDatabase::delete_device_identity_for_recovery(
            keyring::LocalKeyringRecoveryRequest {
                target: RecoveryTarget::App(identity.app_id().clone()),
            },
        )
        .await?;

        assert!(matches!(
            NookDatabase::load_wrapped_device_identity().await?,
            ProtectedKeyringLookup::Unconfigured
        ));
        assert!(
            !NookDatabase::load_keyring_directory()
                .await?
                .keyrings()
                .iter()
                .any(|owner| owner.has_app_id(identity.app_id()))
        );
        assert!(matches!(
            NookDatabase::idb_get_string(simple_genesis::PENDING_SIMPLE_GENESIS_KEY,).await?,
            StoredStringRecord::MissingKey
        ));
        assert_eq!(
            NookDatabase::idb_get_string("vault:store_requestvlt1").await?,
            StoredStringRecord::Stored("ciphertext".to_owned())
        );
        recovery.complete().await?;
        Ok(())
    }
}
