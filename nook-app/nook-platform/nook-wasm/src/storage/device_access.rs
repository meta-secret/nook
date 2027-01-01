#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Non-secret, versioned metadata for the Devices & access dashboard.
//!
//! This companion record is separate from the local key store.
//! Corrupt or future descriptive metadata must never block device-key unlock.

use crate::NookError;
use js_sys::Date;
use nook_core::{AppId, IsoTimestamp};
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use nook_core::{DeviceIdentityProtection, PasskeyProtectionInput};
#[cfg(test)]
use nook_core::{PasskeyRecordMetadata, WrappedDeviceIdentity};

pub(crate) use nook_core::{
    DeviceAccessProfile, DeviceAccessProfileDecodeResult, PasskeyAccessProfile,
    PasskeyBrowserObservation, PasskeyCreatedAtEvidence, PasskeyCreationCeremony,
    PasskeyLastUsedAtEvidence,
};

use super::indexed_db::{StringUpdateGuard, StringUpdateResult};

mod profile_store;
mod verified_vault_access;
pub(crate) use verified_vault_access::VerifiedVaultAccessUpdate;

pub(crate) use profile_store::DeviceAccessProfileKey;
use profile_store::{DeviceAccessProfileMutation, DeviceAccessProfileUpdateIntent};

pub(super) const DEVICE_ACCESS_PROFILE_KEY: &str = "device_access_profile";

#[cfg(test)]
pub(crate) struct SelectedPasskeyCreation<'a> {
    pub(crate) credential_fingerprint: &'a nook_auth2::CredentialLabel,
    pub(crate) nook_name: &'a str,
    pub(crate) observation: PasskeyBrowserObservation,
    pub(crate) ceremony: PasskeyCreationCeremony,
}
#[cfg(test)]
impl SelectedPasskeyCreation<'_> {
    pub(crate) async fn apply(self) -> Result<(), NookError> {
        let Self {
            credential_fingerprint,
            nook_name,
            observation,
            ceremony,
        } = self;

        let now = IsoTimestamp::from_trusted(Date::new_0().to_iso_string().into());
        DeviceAccessProfileKey::selected()
            .await?
            .update(DeviceAccessProfileMutation {
                guard: StringUpdateGuard::WrappedCredentialFingerprint(credential_fingerprint),
                update: move |profile: DeviceAccessProfile| {
                    Ok(profile.record_passkey_created(
                        credential_fingerprint,
                        nook_name,
                        observation,
                        now,
                        ceremony,
                    ))
                },
            })
            .await
            .map(|_| ())
    }
}

pub(crate) struct AppPasskeyCreation<'a> {
    pub(crate) app_id: &'a str,
    pub(crate) credential_fingerprint: &'a nook_auth2::CredentialLabel,
    pub(crate) nook_name: &'a str,
    pub(crate) observation: PasskeyBrowserObservation,
    pub(crate) ceremony: PasskeyCreationCeremony,
}
impl AppPasskeyCreation<'_> {
    pub(crate) async fn apply(self) -> Result<(), NookError> {
        self.apply_with_intent(DeviceAccessProfileUpdateIntent::BestEffort)
            .await
    }
    pub(crate) async fn apply_required(self) -> Result<(), NookError> {
        self.apply_with_intent(DeviceAccessProfileUpdateIntent::Interactive)
            .await
    }
    async fn apply_with_intent(
        self,
        intent: DeviceAccessProfileUpdateIntent,
    ) -> Result<(), NookError> {
        let Self {
            app_id,
            credential_fingerprint,
            nook_name,
            observation,
            ceremony,
        } = self;

        let now = IsoTimestamp::from_trusted(Date::new_0().to_iso_string().into());
        let local_app =
            AppId::parse(app_id).map_err(|error| NookError::Database(error.to_string()))?;
        DeviceAccessProfileKey::for_app_id(&local_app)
            .await?
            .update(DeviceAccessProfileMutation {
                guard: StringUpdateGuard::AppWrappedCredentialFingerprint {
                    app_id: &local_app,
                    expected: credential_fingerprint,
                },
                update: move |profile: DeviceAccessProfile| {
                    Ok(profile.record_passkey_created(
                        credential_fingerprint,
                        nook_name,
                        observation,
                        now,
                        ceremony,
                    ))
                },
            })
            .await
            .and_then(|result| match (intent, result) {
                (
                    DeviceAccessProfileUpdateIntent::Interactive,
                    StringUpdateResult::GuardRejected,
                ) => Err(NookError::AppProtection(
                    nook_core::AppProtectionFailure::PasskeyMetadataChanged,
                )),
                (DeviceAccessProfileUpdateIntent::Interactive, StringUpdateResult::Applied)
                | (
                    DeviceAccessProfileUpdateIntent::BestEffort,
                    StringUpdateResult::Applied | StringUpdateResult::GuardRejected,
                ) => Ok(()),
            })
    }
}

pub(crate) struct AppPasskeyUse<'a> {
    pub(crate) app_id: &'a str,
    pub(crate) credential_fingerprint: &'a nook_auth2::CredentialLabel,
    pub(crate) observation: PasskeyBrowserObservation,
}
impl AppPasskeyUse<'_> {
    pub(crate) async fn apply(self) -> Result<(), NookError> {
        let Self {
            app_id,
            credential_fingerprint,
            observation,
        } = self;

        let now = IsoTimestamp::from_trusted(Date::new_0().to_iso_string().into());
        let local_app =
            AppId::parse(app_id).map_err(|error| NookError::Database(error.to_string()))?;
        DeviceAccessProfileKey::for_app_id(&local_app)
            .await?
            .update(DeviceAccessProfileMutation {
                guard: StringUpdateGuard::AppWrappedCredentialFingerprint {
                    app_id: &local_app,
                    expected: credential_fingerprint,
                },
                update: move |profile: DeviceAccessProfile| {
                    Ok(profile.record_passkey_used(credential_fingerprint, observation, now))
                },
            })
            .await
            .map(|_| ())
    }
}

pub(crate) struct PasskeyProviderLabelUpdate<'a> {
    pub(crate) credential_fingerprint: &'a nook_auth2::CredentialLabel,
    pub(crate) label: &'a str,
}
impl PasskeyProviderLabelUpdate<'_> {
    pub(crate) async fn apply(self) -> Result<(), NookError> {
        let Self {
            credential_fingerprint,
            label,
        } = self;

        let normalized = nook_core::PasskeyAccessProfile::normalize_provider_label(label)
            .map_err(|error| NookError::Database(error.to_string()))?;
        let result = DeviceAccessProfileKey::selected()
            .await?
            .update(DeviceAccessProfileMutation {
                guard: StringUpdateGuard::WrappedCredentialFingerprint(credential_fingerprint),
                update: move |profile: DeviceAccessProfile| {
                    profile
                        .set_passkey_provider_label(credential_fingerprint, normalized)
                        .map_err(|error| NookError::Database(error.to_string()))
                },
            })
            .await?;
        match result {
            StringUpdateResult::Applied => Ok(()),
            StringUpdateResult::GuardRejected => Err(NookError::Database(
                "Passkey changed before its provider label was saved".to_owned(),
            )),
        }
    }
}

pub(crate) struct AppPasskeyNameUpdate<'a> {
    pub(crate) app_id: &'a AppId,
    pub(crate) credential_fingerprint: &'a nook_auth2::CredentialLabel,
    pub(crate) name: &'a str,
}
impl AppPasskeyNameUpdate<'_> {
    pub(crate) async fn apply(self) -> Result<(), NookError> {
        let Self {
            app_id,
            credential_fingerprint,
            name,
        } = self;

        let normalized = nook_core::PasskeyAccessProfile::normalize_name(name)
            .map_err(|error| NookError::Database(error.to_string()))?;
        let result = DeviceAccessProfileKey::for_app_id(app_id)
            .await?
            .update(DeviceAccessProfileMutation {
                guard: StringUpdateGuard::AppWrappedCredentialFingerprint {
                    app_id,
                    expected: credential_fingerprint,
                },
                update: move |profile: DeviceAccessProfile| {
                    profile
                        .set_passkey_name(credential_fingerprint, normalized)
                        .map_err(|error| NookError::Database(error.to_string()))
                },
            })
            .await?;
        match result {
            StringUpdateResult::Applied => Ok(()),
            StringUpdateResult::GuardRejected => Err(NookError::Database(
                "Passkey changed before its name was saved".to_owned(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use crate::KeyringDbSaveNewProtectedLocalKeyring;
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use crate::{IdbPutStringRequest, StoredStringRecord};
    use crate::{
        KeyringDbSaveProtectedLocalKeyring, NookDatabase, NookDeviceAccessTextKind,
        NookPasskeyTimestampEvidenceKind, NookVaultManager, SaveWrappedDeviceIdentityRequest,
    };
    use nook_core::{
        AppKey, AuthenticatorGuidEvidence, DeviceKeyProtectionSetup, IsoTimestamp,
        PasskeyAuthenticatorAttachment, PasskeyBackupState, PasskeyObservedBrowser,
        PasskeyObservedPlatform, PasskeyTransport,
    };
    use rexie::Rexie;

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use super::{AppPasskeyCreation, DeviceIdentityProtection, PasskeyProtectionInput};
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use super::{DEVICE_ACCESS_PROFILE_KEY, VerifiedVaultAccessUpdate};
    use super::{
        DeviceAccessProfile, DeviceAccessProfileDecodeResult, DeviceAccessProfileKey, NookError,
        PasskeyAccessProfile, PasskeyBrowserObservation, PasskeyCreatedAtEvidence,
        PasskeyCreationCeremony, PasskeyLastUsedAtEvidence, PasskeyProviderLabelUpdate,
        PasskeyRecordMetadata, SelectedPasskeyCreation, WrappedDeviceIdentity,
    };
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    use nook_core::{AppId, StoreId};
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    struct BrowserObservationFixture {
        browser: PasskeyObservedBrowser,
        platform: PasskeyObservedPlatform,
    }
    impl BrowserObservationFixture {
        const SAFARI_MACOS: Self = Self {
            browser: PasskeyObservedBrowser::Safari,
            platform: PasskeyObservedPlatform::MacOs,
        };
    }

    impl From<BrowserObservationFixture> for PasskeyBrowserObservation {
        fn from(fixture: BrowserObservationFixture) -> Self {
            Self {
                attachment: PasskeyAuthenticatorAttachment::Platform,
                transports: vec![PasskeyTransport::Internal],
                backup_state: PasskeyBackupState::Eligible,
                aaguid: AuthenticatorGuidEvidence::Reported("aaguid-one".to_owned()),
                browser: fixture.browser,
                platform: fixture.platform,
            }
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn reject_corrupt_and_future_profiles() {
        assert_eq!(
            nook_core::DeviceAccessProfile::decode("not-json"),
            DeviceAccessProfileDecodeResult::Invalid
        );
        assert_eq!(
            nook_core::DeviceAccessProfile::decode(r#"{"version":999,"verifiedVaults":[]}"#),
            DeviceAccessProfileDecodeResult::FutureVersion
        );
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn passkey_creation_replaces_credential_metadata_and_usage_merges_observations()
    -> anyhow::Result<()> {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &nook_auth2::CredentialLabel::from("passkey:first"),
            "First credential",
            PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            IsoTimestamp::from_trusted("2026-01-01T00:00:00.000Z".to_owned()),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        assert_eq!(
            <&PasskeyAccessProfile>::try_from(&profile)?.last_used_at,
            PasskeyLastUsedAtEvidence::NotYetObserved
        );
        <&mut PasskeyAccessProfile>::try_from(&mut profile)?.provider_label =
            "Bitwarden".to_owned();

        let mut replacement =
            PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS);
        replacement.aaguid = AuthenticatorGuidEvidence::Reported("aaguid-two".to_owned());
        replacement.transports = vec![PasskeyTransport::Hybrid];
        profile = profile.record_passkey_created(
            &nook_auth2::CredentialLabel::from("passkey:replacement"),
            "Replacement credential",
            replacement,
            IsoTimestamp::from_trusted("2026-02-01T00:00:00.000Z".to_owned()),
            PasskeyCreationCeremony::RegistrationAndAssertion,
        );
        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(passkey.nook_name, "Replacement credential");
        assert!(passkey.provider_label.is_empty());
        assert_eq!(
            passkey.observation.aaguid,
            AuthenticatorGuidEvidence::Reported("aaguid-two".to_owned())
        );
        assert_eq!(
            passkey.last_used_at,
            PasskeyLastUsedAtEvidence::Known {
                timestamp: IsoTimestamp::from_trusted("2026-02-01T00:00:00.000Z".to_owned())
            }
        );

        let usage = PasskeyBrowserObservation {
            attachment: PasskeyAuthenticatorAttachment::Unknown,
            transports: Vec::new(),
            backup_state: PasskeyBackupState::BackedUp,
            aaguid: AuthenticatorGuidEvidence::NotReported,
            browser: PasskeyObservedBrowser::Firefox,
            platform: PasskeyObservedPlatform::Linux,
        };
        profile = profile.record_passkey_used(
            &nook_auth2::CredentialLabel::from("passkey:replacement"),
            usage,
            IsoTimestamp::from_trusted("2026-03-01T00:00:00.000Z".to_owned()),
        );
        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(passkey.observation.transports, [PasskeyTransport::Hybrid]);
        assert_eq!(
            passkey.observation.aaguid,
            AuthenticatorGuidEvidence::Reported("aaguid-two".to_owned())
        );
        assert_eq!(
            passkey.observation.backup_state,
            PasskeyBackupState::BackedUp
        );
        assert_eq!(passkey.observation.browser, PasskeyObservedBrowser::Firefox);
        assert_eq!(passkey.observation.platform, PasskeyObservedPlatform::Linux);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn passkey_usage_clears_metadata_when_the_credential_fingerprint_changes() -> anyhow::Result<()>
    {
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &nook_auth2::CredentialLabel::from("passkey:old"),
            "Old credential",
            PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            IsoTimestamp::from_trusted("2026-01-01T00:00:00.000Z".to_owned()),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        <&mut PasskeyAccessProfile>::try_from(&mut profile)?.provider_label =
            "Old provider".to_owned();

        let recovered_observation = PasskeyBrowserObservation {
            attachment: PasskeyAuthenticatorAttachment::Unknown,
            transports: Vec::new(),
            backup_state: PasskeyBackupState::BackedUp,
            aaguid: AuthenticatorGuidEvidence::NotReported,
            browser: PasskeyObservedBrowser::Firefox,
            platform: PasskeyObservedPlatform::Linux,
        };
        profile = profile.record_passkey_used(
            &nook_auth2::CredentialLabel::from("passkey:recovered"),
            recovered_observation.clone(),
            IsoTimestamp::from_trusted("2026-02-01T00:00:00.000Z".to_owned()),
        );

        let passkey = <&PasskeyAccessProfile>::try_from(&profile)?;
        assert_eq!(
            passkey.credential_fingerprint,
            nook_auth2::CredentialLabel::from("passkey:recovered")
        );
        assert!(passkey.nook_name.is_empty());
        assert!(passkey.provider_label.is_empty());
        assert_eq!(passkey.created_at, PasskeyCreatedAtEvidence::Unavailable);
        assert_eq!(passkey.observation, recovered_observation);
        Ok(())
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn profile_persistence_can_be_replaced_and_deleted() -> Result<(), NookError> {
        DeviceAccessProfileKey::clear_companion().await?;
        let mut profile = DeviceAccessProfile::default();
        profile = profile.record_passkey_created(
            &nook_auth2::CredentialLabel::from("passkey:persisted"),
            "Persisted credential",
            PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            IsoTimestamp::from_trusted("2026-04-01T00:00:00.000Z".to_owned()),
            PasskeyCreationCeremony::RegistrationOnly,
        );
        DeviceAccessProfileKey::save_companion(&profile).await?;
        assert_eq!(
            DeviceAccessProfileKey::selected().await?.load().await?,
            profile
        );

        DeviceAccessProfileKey::clear_companion().await?;
        assert_eq!(
            DeviceAccessProfileKey::selected().await?.load().await?,
            DeviceAccessProfile::default()
        );
        Ok(())
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn provider_label_recovers_missing_metadata_only_for_the_wrapped_passkey()
    -> Result<(), NookError> {
        drop(Rexie::delete("nook_db").await);
        let setup = DeviceKeyProtectionSetup::generate()?;
        let output = nook_core::WebAuthnPrfOutput::try_from(vec![21u8; 32])?;
        let secret = setup.user_handle().derive_identity(&output)?;
        let identity = AppKey::try_from(&secret)?;
        let credential_id = [7u8; 32];
        let typed_credential = nook_core::WebAuthnCredentialId::try_from(credential_id.to_vec())?;
        let wrapped = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
            credential_id: &typed_credential,
            user_handle: setup.user_handle(),
            prf_input: setup.prf_input(),
        });
        NookDatabase::save_wrapped_device_identity(SaveWrappedDeviceIdentityRequest {
            app_key: &identity,
            record: &wrapped,
        })
        .await?;
        DeviceAccessProfileKey::clear_companion().await?;

        assert!(
            PasskeyProviderLabelUpdate {
                credential_fingerprint: &nook_auth2::CredentialLabel::from("passkey:stale"),
                label: "Bitwarden"
            }
            .apply()
            .await
            .is_err()
        );
        let credential_fingerprint =
            nook_auth2::CredentialFingerprint::from(&typed_credential).into();
        PasskeyProviderLabelUpdate {
            credential_fingerprint: &credential_fingerprint,
            label: "Bitwarden",
        }
        .apply()
        .await?;

        let profile = DeviceAccessProfileKey::selected().await?.load().await?;
        let passkey = PasskeyAccessProfile::try_from(profile)
            .map_err(|_| NookError::Database("Recovered passkey profile is missing".to_owned()))?;
        assert_eq!(passkey.credential_fingerprint, credential_fingerprint);
        assert_eq!(passkey.provider_label, "Bitwarden");
        assert_eq!(passkey.created_at, PasskeyCreatedAtEvidence::Unavailable);
        drop(Rexie::delete("nook_db").await);
        Ok(())
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn stale_passkey_ceremony_cannot_overwrite_replaced_keyring_metadata()
    -> Result<(), crate::NookRejection> {
        drop(Rexie::delete("nook_db").await);
        let setup = DeviceKeyProtectionSetup::generate()?;
        let identity = AppKey::generate()?;
        let current_credential = [8u8; 32];
        let typed_credential =
            nook_core::WebAuthnCredentialId::try_from(current_credential.to_vec())?;
        let current_fingerprint = nook_auth2::CredentialFingerprint::from(&typed_credential).into();
        let current_wrapped = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
            credential_id: &typed_credential,
            user_handle: setup.user_handle(),
            prf_input: setup.prf_input(),
        });
        NookDatabase::save_wrapped_device_identity(SaveWrappedDeviceIdentityRequest {
            app_key: &identity,
            record: &current_wrapped,
        })
        .await?;

        SelectedPasskeyCreation {
            credential_fingerprint: &current_fingerprint,
            nook_name: "Current credential",
            observation: PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            ceremony: PasskeyCreationCeremony::RegistrationOnly,
        }
        .apply()
        .await?;
        SelectedPasskeyCreation {
            credential_fingerprint: &nook_auth2::CredentialFingerprint::from(
                &nook_core::WebAuthnCredentialId::try_from([7u8; 32].to_vec())?,
            )
            .into(),
            nook_name: "Stale credential",
            observation: PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            ceremony: PasskeyCreationCeremony::RegistrationOnly,
        }
        .apply()
        .await?;

        let passkey =
            PasskeyAccessProfile::try_from(DeviceAccessProfileKey::selected().await?.load().await?)
                .map_err(|_| NookError::Database("Passkey profile is missing".to_owned()))?;
        assert_eq!(passkey.credential_fingerprint, current_fingerprint);
        assert_eq!(passkey.nook_name, "Current credential");

        let request = NookVaultManager::new().device_access_snapshot_request()?;
        let current = request.resolve().await?;
        assert_eq!(current.passkey_name().value()?, "Current credential");
        assert_eq!(
            current.created_at().kind(),
            NookPasskeyTimestampEvidenceKind::Known
        );
        assert_eq!(current.observed_browser(), PasskeyObservedBrowser::Safari);

        // Replacing the wrapped credential leaves the same app's older profile on disk.
        let replacement = NookDatabase::passkey_fixture(&identity)?;
        NookDatabase::save_protected_local_keyring(KeyringDbSaveProtectedLocalKeyring {
            app_key: &identity,
            record: &replacement,
            label: "Personal",
        })
        .await?;
        let replaced = request.resolve().await?;
        assert!(
            !replaced
                .credential_id()
                .value()?
                .eq(&current.credential_id().value()?),
            "the dashboard must identify the replacement credential"
        );
        assert_eq!(
            replaced.passkey_name().kind(),
            NookDeviceAccessTextKind::Unknown
        );
        assert_eq!(
            replaced.created_at().kind(),
            NookPasskeyTimestampEvidenceKind::Unavailable
        );
        assert_eq!(replaced.observed_browser(), PasskeyObservedBrowser::Unknown);
        drop(Rexie::delete("nook_db").await);
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn app_scoped_passkey_update_ignores_another_tabs_shared_selection()
    -> Result<(), NookError> {
        let _ = Rexie::delete("nook_db").await;
        let first_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let first_setup = DeviceKeyProtectionSetup::generate()?;
        let first_credential = [31u8; 32];
        let typed_credential =
            nook_core::WebAuthnCredentialId::try_from(first_credential.to_vec())?;
        let output = nook_core::WebAuthnPrfOutput::try_from(vec![41u8; 32])?;
        let first_wrapped = DeviceIdentityProtection::from(&first_key.secret_string())
            .with_passkey(&PasskeyProtectionInput {
                credential_id: &typed_credential,
                user_handle: first_setup.user_handle(),
                prf_input: first_setup.prf_input(),
                prf_output: &output,
            })?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        let companion_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let companion_id = companion_key.app_id().clone();
        let companion_store = nook_core::StoreId::generate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        VerifiedVaultAccessUpdate {
            device_id: &companion_id,
            store_id: &companion_store,
        }
        .apply()
        .await?;
        assert!(
            DeviceAccessProfileKey::companion()
                .load()
                .await?
                .verified_vaults
                .iter()
                .any(|access| access.device_id == companion_id)
        );
        let second_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;

        let first_fingerprint = nook_auth2::CredentialFingerprint::from(&typed_credential).into();
        AppPasskeyCreation {
            app_id: first_key.app_id().as_str(),
            credential_fingerprint: &first_fingerprint,
            nook_name: "Personal passkey",
            observation: PasskeyBrowserObservation::from(BrowserObservationFixture::SAFARI_MACOS),
            ceremony: PasskeyCreationCeremony::RegistrationOnly,
        }
        .apply()
        .await?;

        let first_profile = DeviceAccessProfileKey::for_app_id(first_key.app_id())
            .await?
            .load()
            .await?;
        assert_eq!(
            PasskeyAccessProfile::try_from(first_profile)
                .map_err(|_| NookError::Database("First passkey profile is missing".to_owned()))?
                .nook_name,
            "Personal passkey"
        );
        assert_eq!(
            DeviceAccessProfileKey::for_app_id(second_key.app_id())
                .await?
                .load()
                .await?,
            DeviceAccessProfile::default()
        );
        let _ = Rexie::delete("nook_db").await;
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn future_profile_is_preserved_during_best_effort_updates() -> Result<(), NookError> {
        const FUTURE_PROFILE: &str = r#"{"version":999,"futureField":"keep-me"}"#;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: DEVICE_ACCESS_PROFILE_KEY,
            value: FUTURE_PROFILE,
        })
        .await?;

        let device_id = AppId::parse("0123456789abcdef")
            .map_err(|error| NookError::Database(error.to_string()))?;
        let store_id = StoreId::parse("store_testtoken11")
            .map_err(|error| NookError::Database(error.to_string()))?;
        assert!(
            VerifiedVaultAccessUpdate {
                device_id: &device_id,
                store_id: &store_id,
            }
            .apply()
            .await
            .is_err()
        );
        assert!(
            PasskeyProviderLabelUpdate {
                credential_fingerprint: &nook_auth2::CredentialLabel::from("passkey:future"),
                label: "1Password"
            }
            .apply()
            .await
            .is_err()
        );
        assert_eq!(
            NookDatabase::idb_get_string(DEVICE_ACCESS_PROFILE_KEY).await?,
            StoredStringRecord::Stored((FUTURE_PROFILE).to_owned())
        );

        DeviceAccessProfileKey::clear_companion().await?;
        Ok(())
    }
}
