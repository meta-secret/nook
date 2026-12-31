//! Passkey-PRF setup, unlock, and recovery orchestration.

mod association;
pub(super) mod device_passphrase;
pub(super) mod first_device;
use nook_core::PasskeyAccessProfile;

use super::NookVaultManager;
use crate::BrowserPasskeyClient;
use crate::BrowserPasskeyCreationOptions;
use crate::BrowserPasskeyObservation;
use crate::BrowserPasskeyPasskeyLabelWithDeviceId;
use crate::BrowserPasskeyPrfOutput;
use crate::BrowserPasskeyRequestOptions;
use crate::BrowserPasskeySignalCurrentUserDetails;
use crate::manager::session::DeviceAuthentication;
use crate::passkey_browser::PasskeyPrfEvaluation;
use crate::storage::keyring::ProtectedKeyringLookup;
use crate::storage::keyring::ProtectedLocalKeyring;
#[path = "device_protection_recovery.rs"]
mod device_protection_recovery;
use crate::storage::device_access;
use crate::storage::device_access::PasskeyCreationCeremony;
use crate::{DeviceProtectionDeviceModeState, NookDeviceAccessSnapshotRequest};
use crate::{NookError, NookPasskeySetup, NookPasskeyUnlockOptions};
use nook_core::{
    AppId, AppKey, DeviceKeyProtectionSetup, DeviceMode, DeviceProtectionStatus,
    PasskeyDeviceProtectionMode, PasskeyRecoveryRequest, PasskeyRegistration,
    PasskeyRegistrationInput, PasskeyRegistrationOutcome, PasskeyRegistrationPrfOutput,
    WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
};
use secrecy::SecretString;
use wasm_bindgen::prelude::wasm_bindgen;

enum AssertionPurpose {
    RecoverMember,
    InvitedDevice,
}

impl NookVaultManager {
    async fn require_empty_device_for_setup(&self) -> Result<(), crate::NookRejection> {
        if self.is_creating_local_keyring()
            || self.device_protection_status().await? != DeviceProtectionStatus::Missing
        {
            return Err(NookError::Refusal(
                nook_core::Refusal::DeviceProtectionAuthorizationRequired,
            )
            .into());
        }
        Ok(())
    }

    async fn assert_passkey_for_device(
        &mut self,
        rp_id: &str,
        purpose: AssertionPurpose,
    ) -> Result<(), NookError> {
        let request_options = BrowserPasskeyClient::recovery_options(rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
        let ceremony_rp = BrowserPasskeyClient::ceremony_rp(rp_id);
        let observation = BrowserPasskeyObservation::from(&credential).observe_assertion();
        let credential_id = BrowserPasskeyClient::credential_id(&credential)?;
        let credential_fingerprint = PasskeyAccessProfile::credential_identifier(&credential_id);
        let user_handle = BrowserPasskeyClient::assertion_user_handle(&credential)?;
        {
            let prf_output = BrowserPasskeyClient::require_prf_output(&credential)?;
            let input = nook_core::PasskeyRecoveryInput {
                credential_id: &WebAuthnCredentialId::try_from(credential_id)?,
                user_handle: &WebAuthnUserHandle::try_from(user_handle)?,
                prf_output: &prf_output,
            };
            match purpose {
                AssertionPurpose::RecoverMember => {
                    let material = PasskeyRecoveryRequest::deterministic().recover(&input)?;
                    self.save_passkey_material(&material).await?;
                }
                AssertionPurpose::InvitedDevice => self.save_invited_device(&input).await?,
            }
        }
        self.device.ceremony_rp = ceremony_rp;
        let app_id = self.device.public_app_id();
        drop(
            device_access::AppPasskeyUse {
                app_id: &app_id,
                credential_fingerprint: &credential_fingerprint,
                observation,
            }
            .apply()
            .await,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn lock_clears_session_keys_so_access_can_project_a_locked_keyring() -> Result<(), NookError> {
        let identity = AppKey::generate()?;
        let mut manager = NookVaultManager::new();
        manager.device.identity_private_key = identity.secret_string().into_inner().into();
        manager.device.ceremony_rp = nook_core::CreationRpId::Observed(
            nook_core::ObservedRpId::try_from("nokey.sh".to_owned())?,
        );

        manager.lock_device_identity();

        assert!(!manager.device.has_private_key());
        assert_eq!(
            manager.device.ceremony_rp,
            nook_core::CreationRpId::Unrecorded
        );
        assert!(manager.device_access_snapshot_request().is_ok());
        assert!(manager.keyring_directory_snapshot_request().is_ok());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn legacy_mode_arguments_cannot_downgrade_new_passkeys() {
        assert_eq!(
            NookVaultManager::passkey_enrollment_mode(DeviceMode::Standard),
            PasskeyDeviceProtectionMode::AntiHacker
        );
        assert_eq!(
            NookVaultManager::passkey_enrollment_mode(DeviceMode::AntiHacker),
            PasskeyDeviceProtectionMode::AntiHacker
        );
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
#[path = "device_protection_browser_tests.rs"]
mod browser_tests;

#[wasm_bindgen]
impl NookVaultManager {
    /// Require passkey authorization again before any device-key operation.
    #[wasm_bindgen]
    pub fn lock_device_identity(&mut self) {
        self.clear_vault_keys();
        self.end_private_operations();
        self.storage = super::StorageSession::default();
        self.vault.search_catalog = super::SearchCatalogState::Unavailable;
        self.vault.search_catalog_store_id.clear();
        self.vault.mark_search_catalog_dirty();
        self.vault.encrypted_search_catalog_hint =
            super::search_catalog::extension_hint::NookEncryptedSearchCatalogHint::Absent;
        self.device.identity_private_key = SecretString::default();
        self.device.authentication = DeviceAuthentication::Unverified;
        self.device.ceremony_rp = nook_core::CreationRpId::Unrecorded;
        self.event_log.signing_public_key = nook_core::DeviceSigningPublicKey::Unavailable;
    }

    #[wasm_bindgen]
    pub async fn device_protection_status(
        &self,
    ) -> Result<nook_core::DeviceProtectionStatus, crate::NookRejection> {
        if self.device.has_private_key() {
            return Ok(DeviceProtectionStatus::Unlocked);
        }
        Ok(self.persisted_device_protection_status().await?)
    }

    /// Project Devices & access from the live Rust session. Caller-owned web
    /// state is not authoritative.
    #[wasm_bindgen]
    pub fn device_access_snapshot_request(
        &self,
    ) -> Result<crate::NookDeviceAccessSnapshotRequest, crate::NookRejection> {
        // A locked session must still project persisted passkey evidence. Do
        // not fail the dashboard when in-memory keys cannot be parsed after lock.
        let session_device_id = self.device.public_app_id();
        Ok(NookDeviceAccessSnapshotRequest::new(
            session_device_id,
            (self.device.has_private_key()).into(),
        ))
    }

    #[wasm_bindgen]
    pub async fn set_device_access_passkey_name(
        &self,
        app_id: String,
        credential_fingerprint: String,
        name: String,
    ) -> Result<(), crate::NookRejection> {
        AppId::parse(&app_id)?;
        device_access::AppPasskeyNameUpdate {
            app_id: &app_id,
            credential_fingerprint: &credential_fingerprint,
            name: &name,
        }
        .apply()
        .await
        .map_err(Into::into)
    }

    /// Return the product device-protection mode persisted during device setup.
    #[wasm_bindgen]
    pub async fn device_protection_device_mode(
        &self,
    ) -> Result<crate::DeviceProtectionDeviceModeState, crate::NookRejection> {
        let ProtectedKeyringLookup::Configured(identity) =
            self.load_protected_local_keyring().await?
        else {
            return Ok(DeviceProtectionDeviceModeState::Missing);
        };
        Ok(
            match Option::<PasskeyDeviceProtectionMode>::from(&identity.wrapped_identity) {
                None => DeviceProtectionDeviceModeState::DevicePassphrase,
                Some(PasskeyDeviceProtectionMode::Standard) => {
                    DeviceProtectionDeviceModeState::Standard
                }
                Some(PasskeyDeviceProtectionMode::AntiHacker) => {
                    DeviceProtectionDeviceModeState::AntiHacker
                }
            },
        )
    }

    #[wasm_bindgen]
    pub async fn begin_device_protection(
        &mut self,
    ) -> Result<NookPasskeySetup, crate::NookRejection> {
        self.begin_device_protection_inner()
            .await
            .map_err(Into::into)
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn begin_device_protection_inner(
        &mut self,
    ) -> Result<NookPasskeySetup, NookError> {
        if !self.is_creating_local_keyring()
            && !self.device.has_private_key()
            && self.persisted_device_protection_status().await? != DeviceProtectionStatus::Missing
        {
            return Err(NookError::Refusal(
                nook_core::Refusal::DeviceProtectionAuthorizationRequired,
            ));
        }

        let setup = DeviceKeyProtectionSetup::generate()?;
        Ok(NookPasskeySetup::from(setup))
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn setup_device_protection_with_passkey(
        &mut self,
        rp_id: &str,
        rp_name: &str,
        passkey_label: &str,
    ) -> Result<(), crate::NookRejection> {
        self.setup_device_protection_with_passkey_mode(
            rp_id,
            rp_name,
            passkey_label,
            DeviceMode::AntiHacker,
        )
        .await
    }

    #[wasm_bindgen]
    #[expect(
        clippy::too_many_lines,
        reason = "the exported ceremony keeps one atomic passkey setup and rollback path"
    )]
    pub async fn setup_device_protection_with_passkey_mode(
        &mut self,
        rp_id: &str,
        rp_name: &str,
        passkey_label: &str,
        device_mode: nook_core::DeviceMode,
    ) -> Result<(), crate::NookRejection> {
        let creating_local_keyring = self.is_creating_local_keyring();
        let result: Result<(), NookError> = async {
            let mode = NookVaultManager::passkey_enrollment_mode(device_mode);
            let passkey_label = BrowserPasskeyClient::normalized_passkey_label(passkey_label);
            let setup = self.begin_device_protection_inner().await?;
            let user_handle = setup.user_handle();
            let prf_input = setup.prf_input();
            let creation_options =
                BrowserPasskeyClient::creation_options(BrowserPasskeyCreationOptions {
                    rp_id,
                    rp_name,
                    passkey_label: &passkey_label,
                    user_handle: &user_handle,
                    prf_input: &prf_input,
                })?;
            let credential = BrowserPasskeyClient::create_credential(&creation_options).await?;
            let mut observation =
                BrowserPasskeyObservation::from(&credential).observe_registration();
            let credential_id = BrowserPasskeyClient::credential_id(&credential)?;
            let credential_id = WebAuthnCredentialId::try_from(credential_id)?;
            let user_handle = WebAuthnUserHandle::try_from(user_handle)?;
            let prf_input = WebAuthnPrfInput::try_from(prf_input)?;
            let create_prf_output =
                match BrowserPasskeyClient::prf_output(BrowserPasskeyPrfOutput {
                    credential: &credential,
                    requirement: crate::PasskeyPrfRequirement::Enabled,
                })? {
                    PasskeyPrfEvaluation::NotEvaluated => PasskeyRegistrationPrfOutput::Unavailable,
                    PasskeyPrfEvaluation::Evaluated(output) => {
                        PasskeyRegistrationPrfOutput::Available(output)
                    }
                };
            let resolution = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &credential_id,
                user_handle: &user_handle,
                prf_input: &prf_input,
                mode,
            })
            .resolve(create_prf_output)?;
            let (material, ceremony) = match resolution {
                PasskeyRegistrationOutcome::Complete(material) => {
                    (*material, PasskeyCreationCeremony::RegistrationOnly)
                }
                PasskeyRegistrationOutcome::NeedsAssertion(pending) => {
                    let request = pending.request();
                    let request_options =
                        BrowserPasskeyClient::request_options(BrowserPasskeyRequestOptions {
                            rp_id,
                            credential_id: request.credential_id().as_ref(),
                            prf_input: request.prf_input().as_ref(),
                        })?;
                    let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
                    observation = observation.merge_usage(
                        BrowserPasskeyObservation::from(&credential).observe_assertion(),
                    );
                    let prf_output = BrowserPasskeyClient::require_prf_output(&credential)?;
                    (
                        pending.complete(&prf_output)?,
                        PasskeyCreationCeremony::RegistrationAndAssertion,
                    )
                }
            };
            let ceremony_rp = BrowserPasskeyClient::ceremony_rp(rp_id);
            let device_id = self.save_passkey_material(&material).await?;
            self.device.ceremony_rp = ceremony_rp;
            let credential_fingerprint =
                PasskeyAccessProfile::credential_identifier(credential_id.as_ref());
            drop(
                device_access::AppPasskeyCreation {
                    app_id: &device_id,
                    credential_fingerprint: &credential_fingerprint,
                    nook_name: &passkey_label,
                    observation,
                    ceremony,
                }
                .apply()
                .await,
            );
            let updated_label = BrowserPasskeyClient::passkey_label_with_device_id(
                BrowserPasskeyPasskeyLabelWithDeviceId {
                    passkey_label: &passkey_label,
                    device_id: &device_id,
                },
            );
            BrowserPasskeyClient::signal_current_user_details(
                BrowserPasskeySignalCurrentUserDetails {
                    rp_id,
                    user_handle: user_handle.as_ref(),
                    passkey_label: &updated_label,
                },
            )
            .await;
            Ok(())
        }
        .await;
        if result.is_err() && !creating_local_keyring {
            self.clear_failed_device_protection();
        }
        result.map_err(Into::into)
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `finish_device_protection` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn finish_device_protection(
        &mut self,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_input: Vec<u8>,
        prf_output: Vec<u8>,
    ) -> Result<(), crate::NookRejection> {
        self.finish_device_protection_with_mode(
            credential_id,
            user_handle,
            prf_input,
            prf_output,
            DeviceMode::AntiHacker,
        )
        .await
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `finish_device_protection_with_mode` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn finish_device_protection_with_mode(
        &mut self,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_input: Vec<u8>,
        prf_output: Vec<u8>,
        device_mode: nook_core::DeviceMode,
    ) -> Result<(), crate::NookRejection> {
        let creating_local_keyring = self.is_creating_local_keyring();
        let mode = NookVaultManager::passkey_enrollment_mode(device_mode);
        let prf_output = WebAuthnPrfOutput::try_from(prf_output);
        let result = async {
            let credential_id = WebAuthnCredentialId::try_from(credential_id)?;
            let user_handle = WebAuthnUserHandle::try_from(user_handle)?;
            let prf_input = WebAuthnPrfInput::try_from(prf_input)?;
            let typed_prf_output = prf_output?;
            let material = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &credential_id,
                user_handle: &user_handle,
                prf_input: &prf_input,
                mode,
            })
            .complete(&typed_prf_output)?;
            self.save_passkey_material(&material).await
        }
        .await;
        if result.is_err() && !creating_local_keyring {
            self.clear_failed_device_protection();
        }
        result.map(|_| ()).map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn recover_device_protection_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<(), crate::NookRejection> {
        self.assert_passkey_for_device(rp_id, AssertionPurpose::RecoverMember)
            .await
            .map_err(Into::into)
    }

    /// Set up an independent installation with a passkey the user already
    /// owns. The invite is verified separately before the device can join.
    #[wasm_bindgen]
    pub async fn setup_invited_device_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<(), crate::NookRejection> {
        self.require_empty_device_for_setup().await?;
        self.assert_passkey_for_device(rp_id, AssertionPurpose::InvitedDevice)
            .await
            .map_err(Into::into)
    }

    /// Protect a new installation with an existing passkey asserted by the extension.
    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: accepts WebAuthn assertion bytes from the extension"
        )
    )]
    pub async fn setup_invited_device_with_passkey_material(
        &mut self,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_output: Vec<u8>,
    ) -> Result<(), crate::NookRejection> {
        let prf_output = WebAuthnPrfOutput::try_from(prf_output)?;
        self.require_empty_device_for_setup().await?;
        self.save_invited_device(&nook_core::PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(credential_id)?,
            user_handle: &WebAuthnUserHandle::try_from(user_handle)?,
            prf_output: &prf_output,
        })
        .await?;
        Ok(())
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `recover_device_protection_with_passkey_material` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn recover_device_protection_with_passkey_material(
        &mut self,
        credential_id: Vec<u8>,
        user_handle: Vec<u8>,
        prf_output: Vec<u8>,
    ) -> Result<(), crate::NookRejection> {
        let prf_output = WebAuthnPrfOutput::try_from(prf_output);
        let result = async {
            let credential_id = WebAuthnCredentialId::try_from(credential_id)?;
            let user_handle = WebAuthnUserHandle::try_from(user_handle)?;
            let typed_prf_output = prf_output?;
            let material = PasskeyRecoveryRequest::deterministic().recover(
                &nook_core::PasskeyRecoveryInput {
                    credential_id: &credential_id,
                    user_handle: &user_handle,
                    prf_output: &typed_prf_output,
                },
            )?;
            self.save_passkey_material(&material).await
        }
        .await;
        result.map(|_| ()).map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn passkey_unlock_options(
        &self,
    ) -> Result<NookPasskeyUnlockOptions, crate::NookRejection> {
        let ProtectedLocalKeyring {
            wrapped_identity: record,
            ..
        } = *match self.load_protected_local_keyring().await? {
            ProtectedKeyringLookup::Configured(value) => Ok(value),
            ProtectedKeyringLookup::Unconfigured => Err({
                NookError::IndexedDb("No passkey-protected device identity found.".to_owned())
            }),
        }?;
        Ok(NookPasskeyUnlockOptions::try_from(&record)?)
    }

    #[wasm_bindgen]
    pub async fn unlock_device_protection_with_passkey(
        &mut self,
        rp_id: &str,
    ) -> Result<(), crate::NookRejection> {
        let options = self.passkey_unlock_options().await?;
        let request_options = options.request_options(rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
        let observation = BrowserPasskeyObservation::from(&credential).observe_assertion();
        let credential_id = BrowserPasskeyClient::credential_id(&credential)?;
        let credential_fingerprint = PasskeyAccessProfile::credential_identifier(&credential_id);
        let ceremony_rp = BrowserPasskeyClient::ceremony_rp(rp_id);
        let prf_output = BrowserPasskeyClient::require_prf_output(&credential)?;
        self.unlock_with_prf(Ok(prf_output)).await?;
        self.device.ceremony_rp = ceremony_rp;
        let app_id = self.device.public_app_id();
        drop(
            device_access::AppPasskeyUse {
                app_id: &app_id,
                credential_fingerprint: &credential_fingerprint,
                observation,
            }
            .apply()
            .await,
        );
        Ok(())
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: exchanges `unlock_device_identity` bytes with JavaScript as a Uint8Array"
        )
    )]
    pub async fn unlock_device_identity(
        &mut self,
        prf_output: Vec<u8>,
    ) -> Result<(), crate::NookRejection> {
        self.unlock_with_prf(WebAuthnPrfOutput::try_from(prf_output))
            .await
            .map_err(Into::into)
    }
}

impl NookVaultManager {
    async fn unlock_with_prf(
        &mut self,
        prf_output: Result<WebAuthnPrfOutput, nook_core::DeviceKeyProtectionError>,
    ) -> Result<(), NookError> {
        let ProtectedLocalKeyring {
            app_id: stored_device_id,
            wrapped_identity: record,
        } = *match self.load_protected_local_keyring().await? {
            ProtectedKeyringLookup::Configured(value) => Ok(value),
            ProtectedKeyringLookup::Unconfigured => Err({
                NookError::IndexedDb("No passkey-protected device identity found.".to_owned())
            }),
        }?;
        let typed_prf_output = prf_output?;
        let secret = record.unlock_passkey(&nook_core::PasskeyIdentityUnlock {
            stored_device_id: stored_device_id.as_str(),
            prf_output: &typed_prf_output,
        })?;
        let app_key = AppKey::try_from(&secret)?;
        self.adopt_unlocked_local_keyring(app_key, &record).await
    }

    // Older WASM callers still pass a mode. Only stored records may be Standard.
    fn passkey_enrollment_mode(
        device_mode: nook_core::DeviceMode,
    ) -> nook_core::PasskeyDeviceProtectionMode {
        match device_mode {
            DeviceMode::Standard | DeviceMode::AntiHacker => {
                PasskeyDeviceProtectionMode::AntiHacker
            }
        }
    }
}
