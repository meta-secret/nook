#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Deterministic derivation and stored-identity checks, without browser authorization claims.
use super::protected_identity::DeviceIdentitySecretEncoding;
use super::{
    AppKey, DETERMINISTIC_IDENTITY_HKDF_INFO, DETERMINISTIC_PRF_INPUT_CONTEXT,
    DETERMINISTIC_SIGNER_HKDF_INFO, DeviceIdentitySecret, DeviceKeyProtectionError,
    DeviceKeyProtectionResult, PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION, PRF_INPUT_LEN,
    PasskeyAssertionRequest, PasskeyDeviceIdentityMaterial, PasskeyDeviceProtectionMode,
    PasskeyRecoveryRequest, SigningSeedHex, WebAuthnCredentialId, WebAuthnPrfInput,
    WebAuthnPrfOutput, WebAuthnUserHandle, WrappedDeviceIdentity, WrappedDeviceIdentityV3,
};
use super::{PasskeyRegistration, PasskeyRegistrationInput};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub struct PasskeyIdentityUnlock<'a> {
    pub stored_device_id: &'a str,
    pub prf_output: &'a WebAuthnPrfOutput,
}
pub struct PasskeyRecoveryInput<'a> {
    pub credential_id: &'a WebAuthnCredentialId,
    pub user_handle: &'a WebAuthnUserHandle,
    pub prf_output: &'a WebAuthnPrfOutput,
}
impl PasskeyRecoveryInput<'_> {
    /// One discoverable assertion can unlock multiple independent installation
    /// keys. Never open a signer or treat a failed unwrap as a missing key.
    pub fn local_access_keys(
        &self,
        store: &crate::LocalKeyStore,
    ) -> DeviceKeyProtectionResult<Vec<AppKey>> {
        let mut keys = Vec::new();
        let prf_input = WebAuthnPrfInput::deterministic();
        for entry in store.entries() {
            let record = entry.wrapped_app_key();
            if Option::<PasskeyDeviceProtectionMode>::from(&record)
                != Some(PasskeyDeviceProtectionMode::AntiHacker)
                || &WebAuthnCredentialId::try_from(&record)? != self.credential_id
                || &WebAuthnUserHandle::try_from(&record)? != self.user_handle
                || WebAuthnPrfInput::try_from(&record)? != prf_input
            {
                continue;
            }
            let secret = record.unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: entry.app_id().as_str(),
                prf_output: self.prf_output,
            })?;
            keys.push(
                AppKey::try_from(&secret)
                    .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?,
            );
        }
        Ok(keys)
    }

    /// Reuse the authenticator, but give an invited installation its own
    /// random member key. Only its local wrapper can reopen this identity.
    pub fn protect_invited_device(
        &self,
    ) -> DeviceKeyProtectionResult<PasskeyDeviceIdentityMaterial> {
        PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: self.credential_id,
            user_handle: self.user_handle,
            prf_input: &WebAuthnPrfInput::deterministic(),
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(self.prf_output)
    }
}

impl WebAuthnPrfInput {
    #[must_use]
    pub fn deterministic() -> Self {
        let digest = Sha256::digest(DETERMINISTIC_PRF_INPUT_CONTEXT);
        let mut input = [0u8; PRF_INPUT_LEN];
        input.copy_from_slice(&digest);
        WebAuthnPrfInput::from_validated(input)
    }
}
impl WebAuthnUserHandle {
    pub fn derive_identity(
        &self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let user_handle = self;

        let hkdf = Hkdf::<Sha256>::new(Some(user_handle.as_ref()), prf_output.as_ref());
        let mut secret_bytes = Zeroizing::new([0u8; 32]);
        hkdf.expand(DETERMINISTIC_IDENTITY_HKDF_INFO, secret_bytes.as_mut())
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)?;
        (DeviceIdentitySecretEncoding {
            bytes: secret_bytes.as_ref(),
        })
        .encode()
    }

    /// The member's Ed25519 event-signing seed, from the same PRF output as
    /// the app key under its own label, so the two keys never coincide.
    pub fn derive_signing_seed(
        &self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<SigningSeedHex> {
        let hkdf = Hkdf::<Sha256>::new(Some(self.as_ref()), prf_output.as_ref());
        let mut seed_bytes = Zeroizing::new([0u8; 32]);
        hkdf.expand(DETERMINISTIC_SIGNER_HKDF_INFO, seed_bytes.as_mut())
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)?;
        SigningSeedHex::try_from(hex::encode(seed_bytes.as_slice()))
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)
    }
}
impl TryFrom<&WrappedDeviceIdentityV3> for PasskeyAssertionRequest {
    type Error = DeviceKeyProtectionError;

    fn try_from(record: &WrappedDeviceIdentityV3) -> DeviceKeyProtectionResult<Self> {
        Ok(Self::new(
            WebAuthnCredentialId::try_from(record)?,
            WebAuthnPrfInput::try_from(record)?,
        ))
    }
}

impl WrappedDeviceIdentityV3 {
    pub fn unlock_passkey(
        &self,
        input: &PasskeyIdentityUnlock<'_>,
    ) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let record = self;
        let PasskeyIdentityUnlock {
            stored_device_id,
            prf_output,
        } = *input;

        let secret = match record {
            WrappedDeviceIdentity::WordPin(_) => {
                return Err(DeviceKeyProtectionError::InvalidField("protection"));
            }
            WrappedDeviceIdentity::PasskeyDerived(inner) => {
                if inner.version != PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION {
                    return Err(DeviceKeyProtectionError::UnsupportedVersion(inner.version));
                }
                let user_handle = WebAuthnUserHandle::try_from(record)?;
                user_handle.derive_identity(prf_output)?
            }
            WrappedDeviceIdentity::PasskeyWrappedLocal(inner) => inner.unwrap(prf_output)?,
        };
        let identity = AppKey::try_from(&secret)
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
        if identity.app_id().as_str() != stored_device_id {
            return Err(DeviceKeyProtectionError::DeviceIdentityMismatch);
        }
        Ok(secret)
    }
}
impl PasskeyRecoveryRequest {
    #[must_use]
    pub fn deterministic() -> Self {
        PasskeyRecoveryRequest {
            prf_input: WebAuthnPrfInput::deterministic(),
        }
    }
    pub fn recover(
        &self,
        input: &PasskeyRecoveryInput<'_>,
    ) -> DeviceKeyProtectionResult<PasskeyDeviceIdentityMaterial> {
        PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: input.credential_id,
            user_handle: input.user_handle,
            prf_input: &self.prf_input,
            mode: PasskeyDeviceProtectionMode::Standard,
        })
        .complete(input.prf_output)
    }
}
#[cfg(test)]
mod tests {
    use super::super::{DeviceKeyProtectionVersion, PasskeyMemberSigner};
    use super::*;

    #[test]
    fn unlock_retains_version_before_field_validation_and_stored_identity_check()
    -> anyhow::Result<()> {
        let credential_id = WebAuthnCredentialId::try_from(vec![7; 48])?;
        let user_handle = WebAuthnUserHandle::try_from(vec![8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
        let material = PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::Standard,
        })
        .complete(&output)?;
        let original = material.record().clone();
        assert!(matches!(
            material.record().unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: "different-device",
                prf_output: &output,
            }),
            Err(DeviceKeyProtectionError::DeviceIdentityMismatch)
        ));
        assert_eq!(material.record(), &original);
        let mut malformed = original;
        let WrappedDeviceIdentity::PasskeyDerived(inner) = &mut malformed else {
            anyhow::bail!("standard registration must produce a derived record");
        };
        inner.version = DeviceKeyProtectionVersion::PASSKEY_WRAPPED_LOCAL;
        inner.user_handle = "!".to_owned();
        assert!(matches!(
            malformed.unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: material.device_id(),
                prf_output: &output,
            }),
            Err(DeviceKeyProtectionError::UnsupportedVersion(_))
        ));
        let WrappedDeviceIdentity::PasskeyDerived(inner) = &mut malformed else {
            anyhow::bail!("record kind must remain derived");
        };
        inner.version = PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION;
        assert!(matches!(
            malformed.unlock_passkey(&PasskeyIdentityUnlock {
                stored_device_id: material.device_id(),
                prf_output: &output,
            }),
            Err(DeviceKeyProtectionError::InvalidField("userHandle"))
        ));
        Ok(())
    }

    #[test]
    fn a_synced_passkey_can_wrap_independent_invited_devices() -> anyhow::Result<()> {
        let input = PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_output: &WebAuthnPrfOutput::try_from(vec![10; 32])?,
        };
        let existing = PasskeyRecoveryRequest::deterministic().recover(&input)?;
        let phone = input.protect_invited_device()?;
        let tablet = input.protect_invited_device()?;
        assert_ne!(phone.device_id(), tablet.device_id());
        for invited in [&phone, &tablet] {
            assert_ne!(invited.device_id(), existing.device_id());
            assert!(matches!(
                invited.signer(),
                PasskeyMemberSigner::Installation
            ));
            assert!(matches!(
                invited.record(),
                WrappedDeviceIdentity::PasskeyWrappedLocal(_)
            ));
            let unlock = |output| {
                invited.record().unlock_passkey(&PasskeyIdentityUnlock {
                    stored_device_id: invited.device_id(),
                    prf_output: output,
                })
            };
            assert_eq!(&unlock(input.prf_output)?, invited.identity_secret());
            assert!(unlock(&WebAuthnPrfOutput::try_from(vec![11; 32])?).is_err());
        }
        let recovered = PasskeyRecoveryRequest::deterministic().recover(&input)?;
        assert_eq!(recovered.device_id(), existing.device_id());
        Ok(())
    }

    #[test]
    fn passkey_prf_derives_stable_age_identity() -> anyhow::Result<()> {
        let user_handle = WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_output = WebAuthnPrfOutput::try_from(vec![10u8; 32])?;
        let identity = user_handle.derive_identity(&prf_output)?;
        let same = user_handle.derive_identity(&prf_output)?;
        let different_user = WebAuthnUserHandle::try_from(vec![9u8; 32])?;
        let different_prf = WebAuthnPrfOutput::try_from(vec![11u8; 32])?;
        let different_user = different_user.derive_identity(&prf_output)?;
        let different_prf = user_handle.derive_identity(&different_prf)?;

        assert_eq!(identity, same);
        assert_ne!(identity, different_user);
        assert_ne!(identity, different_prf);
        assert!(identity.as_str().starts_with("AGE-SECRET-KEY-PQ-1"));
        Ok(())
    }

    /// One passkey's registration material, created with a fixed PRF output.
    fn registered(
        mode: PasskeyDeviceProtectionMode,
        prf_output: &WebAuthnPrfOutput,
    ) -> anyhow::Result<PasskeyDeviceIdentityMaterial> {
        Ok(PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_input: &WebAuthnPrfInput::deterministic(),
            mode,
        })
        .complete(prf_output)?)
    }

    #[test]
    fn a_passkey_re_derives_the_same_signer_it_created() -> anyhow::Result<()> {
        let prf_output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
        let created = registered(PasskeyDeviceProtectionMode::Standard, &prf_output)?;

        let recovered = PasskeyRecoveryRequest::deterministic().recover(&PasskeyRecoveryInput {
            credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
            user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
            prf_output: &prf_output,
        })?;
        let other = registered(
            PasskeyDeviceProtectionMode::Standard,
            &WebAuthnPrfOutput::try_from(vec![11; 32])?,
        )?;

        assert!(matches!(created.signer(), PasskeyMemberSigner::Derived(_)));
        assert_eq!(recovered.signer(), created.signer());
        assert_eq!(recovered.identity_secret(), created.identity_secret());
        assert_ne!(other.signer(), created.signer());
        Ok(())
    }

    #[test]
    fn the_signer_label_differs_from_the_app_key_label() -> anyhow::Result<()> {
        let prf_output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
        let created = registered(PasskeyDeviceProtectionMode::Standard, &prf_output)?;
        let PasskeyMemberSigner::Derived(seed) = created.signer() else {
            anyhow::bail!("a passkey-derived app key has a derived signer");
        };
        let encoded = Zeroizing::new(created.identity_secret().as_str().to_lowercase());
        let (_, app_key_bytes) = bech32::decode(&encoded)?;
        let app_key_bytes = Zeroizing::new(app_key_bytes);

        assert_ne!(
            DETERMINISTIC_SIGNER_HKDF_INFO,
            DETERMINISTIC_IDENTITY_HKDF_INFO
        );
        assert_ne!(Zeroizing::new(hex::decode(seed.as_str())?), app_key_bytes);
        Ok(())
    }

    #[test]
    fn a_passkey_that_wraps_a_random_app_key_leaves_the_signer_to_the_installation()
    -> anyhow::Result<()> {
        let prf_output = WebAuthnPrfOutput::try_from(vec![10; 32])?;

        let wrapped = registered(PasskeyDeviceProtectionMode::AntiHacker, &prf_output)?;

        assert_eq!(wrapped.signer(), &PasskeyMemberSigner::Installation);
        Ok(())
    }

    #[test]
    fn passkey_prf_identity_derivation_rejects_invalid_inputs() {
        assert!(matches!(
            WebAuthnUserHandle::try_from(Vec::new()),
            Err(DeviceKeyProtectionError::UserHandleInvalid)
        ));
        assert!(matches!(
            WebAuthnPrfOutput::try_from(vec![10u8; 31]),
            Err(DeviceKeyProtectionError::PrfOutputInvalid)
        ));
    }
}
