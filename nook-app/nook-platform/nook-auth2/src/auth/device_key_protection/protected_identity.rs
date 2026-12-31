#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    AES_GCM_NONCE_LEN, AES_KEY_LEN, AGE_SECRET_KEY_PREFIX, Aead, Aes256Gcm, Array, Bech32,
    Deserialize, DeviceIdentitySecret, DeviceKeyProtectionError, DeviceKeyProtectionResult,
    DeviceKeyProtectionVersion, Engine, Hkdf, Hrp, KeyInit,
    PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION, PASSKEY_WRAPPED_AAD_CONTEXT,
    PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION, PASSKEY_WRAPPING_HKDF_INFO,
    PASSKEY_WRAPPING_SALT_LEN, PasskeyDeviceProtectionMode, Payload, Serialize, Sha256,
    URL_SAFE_NO_PAD, WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
    Zeroize, Zeroizing,
};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use strum::{EnumString, IntoStaticStr};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "protection", rename_all = "kebab-case")]
pub enum WrappedDeviceIdentityV2 {
    PasskeyWrappedLocal(PasskeyWrappedLocalDeviceIdentity),
    PasskeyDerived(PasskeyDerivedDeviceIdentity),
}

// The V3 format registry archives the `word_pin` module path, the `WordPin`
// variant, its `word-pin` tag and `WordPinEnvelope`, and the sealing purpose
// binds stored ciphertexts. Renaming them requires a new
// `WrappedDeviceIdentity` revision.
mod word_pin;
pub use word_pin::{
    ConfirmedDevicePassphrase, DevicePassphraseEntry, DevicePassphraseUnlock,
    GeneratedDevicePassphrase, WordPinEnvelope,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "protection", rename_all = "kebab-case")]
pub enum WrappedDeviceIdentityV3 {
    PasskeyWrappedLocal(PasskeyWrappedLocalDeviceIdentity),
    PasskeyDerived(PasskeyDerivedDeviceIdentity),
    WordPin(WordPinEnvelope),
}

impl Versioned for WrappedDeviceIdentityV3 {
    type Family = WrappedDeviceIdentityVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(3);
}

impl From<WrappedDeviceIdentityV2> for WrappedDeviceIdentityV3 {
    fn from(record: WrappedDeviceIdentityV2) -> Self {
        match record {
            WrappedDeviceIdentityV2::PasskeyWrappedLocal(value) => Self::PasskeyWrappedLocal(value),
            WrappedDeviceIdentityV2::PasskeyDerived(value) => Self::PasskeyDerived(value),
        }
    }
}

pub type WrappedDeviceIdentity = Current<WrappedDeviceIdentityVersions>;

impl Versioned for WrappedDeviceIdentityV2 {
    type Family = WrappedDeviceIdentityVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum WrappedDeviceIdentityVersions {
    V2(WrappedDeviceIdentityV2),
    V3(WrappedDeviceIdentityV3),
}

impl From<WrappedDeviceIdentityV2> for WrappedDeviceIdentityVersions {
    fn from(value: WrappedDeviceIdentityV2) -> Self {
        Self::V2(value)
    }
}

impl From<WrappedDeviceIdentityV3> for WrappedDeviceIdentityVersions {
    fn from(value: WrappedDeviceIdentityV3) -> Self {
        Self::V3(value)
    }
}

impl VersionFamily for WrappedDeviceIdentityVersions {
    type Current = WrappedDeviceIdentityV3;
    const ID: ObjectId = ObjectId::WrappedDeviceIdentity;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
            Self::V3(value) => VersionedObject::version_of(value),
        }
    }

    fn advance(self) -> Self {
        Self::V3(self.curr())
    }

    fn curr(self) -> Current<Self> {
        match self {
            Self::V2(value) => value.into(),
            Self::V3(value) => value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum PasskeyKdf {
    #[strum(serialize = "hkdf-sha256")]
    HkdfSha256,
}

impl TryFrom<String> for PasskeyKdf {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum DeviceCipher {
    #[strum(serialize = "aes-256-gcm")]
    Aes256Gcm,
}

impl TryFrom<String> for DeviceCipher {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, IntoStaticStr)]
#[serde(try_from = "String", into = "&'static str")]
pub enum WrappedDeviceMode {
    #[strum(serialize = "anti-hacker")]
    AntiHacker,
}

impl TryFrom<String> for WrappedDeviceMode {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyDerivedDeviceIdentity {
    pub version: DeviceKeyProtectionVersion,
    pub credential_id: String,
    pub user_handle: String,
    pub prf_input: String,
    pub kdf: PasskeyKdf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyWrappedLocalDeviceIdentity {
    pub version: DeviceKeyProtectionVersion,
    pub device_mode: WrappedDeviceMode,
    pub credential_id: String,
    pub user_handle: String,
    pub prf_input: String,
    pub kdf: PasskeyKdf,
    pub hkdf_salt: String,
    pub cipher: DeviceCipher,
    pub nonce: String,
    pub ciphertext: String,
}

impl WrappedDeviceIdentityV3 {
    /// Check the stored protection discriminator before a keyring rewrite.
    /// This does not derive a key, decrypt a record or authenticate its owner.
    fn validate_protection_metadata(&self) -> DeviceKeyProtectionResult<()> {
        match self {
            Self::WordPin(record) => return record.validate(),
            Self::PasskeyDerived(record) => {
                if record.version != PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION {
                    return Err(DeviceKeyProtectionError::UnsupportedVersion(record.version));
                }
            }
            Self::PasskeyWrappedLocal(record) => {
                if record.version != PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION {
                    return Err(DeviceKeyProtectionError::UnsupportedVersion(record.version));
                }
            }
        }
        WebAuthnCredentialId::try_from(self)?;
        WebAuthnUserHandle::try_from(self)?;
        WebAuthnPrfInput::try_from(self)?;
        Ok(())
    }
}

impl TryFrom<&WrappedDeviceIdentityV3> for WebAuthnCredentialId {
    type Error = DeviceKeyProtectionError;

    fn try_from(identity: &WrappedDeviceIdentityV3) -> DeviceKeyProtectionResult<Self> {
        let encoded = match identity {
            WrappedDeviceIdentityV3::WordPin(_) => {
                return Err(DeviceKeyProtectionError::InvalidField("protection"));
            }
            WrappedDeviceIdentityV3::PasskeyDerived(record) => &record.credential_id,
            WrappedDeviceIdentityV3::PasskeyWrappedLocal(record) => &record.credential_id,
        };
        ProtectionField {
            name: "credentialId",
            encoded,
        }
        .decode()?
        .try_into()
    }
}

impl TryFrom<&WrappedDeviceIdentityV3> for WebAuthnUserHandle {
    type Error = DeviceKeyProtectionError;

    fn try_from(identity: &WrappedDeviceIdentityV3) -> DeviceKeyProtectionResult<Self> {
        let encoded = match identity {
            WrappedDeviceIdentityV3::WordPin(_) => {
                return Err(DeviceKeyProtectionError::InvalidField("protection"));
            }
            WrappedDeviceIdentityV3::PasskeyDerived(record) => &record.user_handle,
            WrappedDeviceIdentityV3::PasskeyWrappedLocal(record) => &record.user_handle,
        };
        ProtectionField {
            name: "userHandle",
            encoded,
        }
        .decode()?
        .try_into()
    }
}

impl TryFrom<&WrappedDeviceIdentityV3> for WebAuthnPrfInput {
    type Error = DeviceKeyProtectionError;

    fn try_from(identity: &WrappedDeviceIdentityV3) -> DeviceKeyProtectionResult<Self> {
        let encoded = match identity {
            WrappedDeviceIdentityV3::WordPin(_) => {
                return Err(DeviceKeyProtectionError::InvalidField("protection"));
            }
            WrappedDeviceIdentityV3::PasskeyDerived(record) => &record.prf_input,
            WrappedDeviceIdentityV3::PasskeyWrappedLocal(record) => &record.prf_input,
        };
        ProtectionField {
            name: "prfInput",
            encoded,
        }
        .decode()?
        .try_into()
    }
}

impl From<&WrappedDeviceIdentityV3> for Option<PasskeyDeviceProtectionMode> {
    fn from(identity: &WrappedDeviceIdentityV3) -> Self {
        match identity {
            WrappedDeviceIdentityV3::WordPin(_) => None,
            WrappedDeviceIdentityV3::PasskeyDerived(_) => {
                Some(PasskeyDeviceProtectionMode::Standard)
            }
            WrappedDeviceIdentityV3::PasskeyWrappedLocal(_) => {
                Some(PasskeyDeviceProtectionMode::AntiHacker)
            }
        }
    }
}

mod cipher;
use cipher::{DeviceIdentityAssociatedData, ProtectionField};

pub(super) use cipher::DeviceIdentitySecretEncoding;

/// Identity material selected for local protection, without a persistence claim.
/// Each operation borrows the caller's secret; a separate attempt can be constructed explicitly.
///
/// ```
/// use nook_auth2::{DeviceIdentityProtection, DeviceIdentitySecret, PasskeyProtectionInput};
/// let wrap = |identity: &DeviceIdentitySecret, input: &PasskeyProtectionInput<'_>| {
///     DeviceIdentityProtection::from(identity).with_passkey(input)
/// };
/// ```
///
/// ```compile_fail,E0382
/// use nook_auth2::{DeviceIdentityProtection, PasskeyProtectionInput};
/// let twice = |protection: DeviceIdentityProtection<'_>, input: &PasskeyProtectionInput<'_>| -> anyhow::Result<_> {
///     protection.with_passkey(input)?;
///     Ok(protection.with_passkey(input)?)
/// };
/// ```
///
/// ```compile_fail,E0451
/// use nook_auth2::{DeviceIdentityProtection, DeviceIdentitySecret};
/// let fabricate = |identity: &DeviceIdentitySecret| {
///     let _ = DeviceIdentityProtection { identity };
/// };
/// ```
///
/// Cipher preparation is an internal operation, unavailable to external callers.
/// ```compile_fail,E0603
/// use nook_auth2::auth::device_key_protection::protected_identity::cipher::PreparedIdentityDecryption;
/// ```
#[derive(derive_more::From)]
pub struct DeviceIdentityProtection<'a> {
    identity: &'a DeviceIdentitySecret,
}
pub struct PasskeyRecordMetadata<'a> {
    pub credential_id: &'a WebAuthnCredentialId,
    pub user_handle: &'a WebAuthnUserHandle,
    pub prf_input: &'a WebAuthnPrfInput,
}
pub struct PasskeyProtectionInput<'a> {
    pub credential_id: &'a WebAuthnCredentialId,
    pub user_handle: &'a WebAuthnUserHandle,
    pub prf_input: &'a WebAuthnPrfInput,
    pub prf_output: &'a WebAuthnPrfOutput,
}

impl<'a> DeviceIdentityProtection<'a> {
    pub fn with_passkey(
        self,
        input: &PasskeyProtectionInput<'_>,
    ) -> DeviceKeyProtectionResult<WrappedDeviceIdentity> {
        let identity = self.identity;
        let PasskeyProtectionInput {
            credential_id,
            user_handle,
            prf_input,
            prf_output,
        } = *input;

        let mut salt = [0u8; PASSKEY_WRAPPING_SALT_LEN];
        let mut nonce = [0u8; AES_GCM_NONCE_LEN];
        getrandom::fill(&mut salt)
            .map_err(|error| DeviceKeyProtectionError::RandomBytes(error.to_string()))?;
        getrandom::fill(&mut nonce)
            .map_err(|error| DeviceKeyProtectionError::RandomBytes(error.to_string()))?;

        let mut record = PasskeyWrappedLocalDeviceIdentity {
            version: PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION,
            device_mode: WrappedDeviceMode::AntiHacker,
            credential_id: Engine::encode(&URL_SAFE_NO_PAD, credential_id.as_ref()),
            user_handle: Engine::encode(&URL_SAFE_NO_PAD, user_handle.as_ref()),
            prf_input: Engine::encode(&URL_SAFE_NO_PAD, prf_input.as_ref()),
            kdf: PasskeyKdf::HkdfSha256,
            hkdf_salt: Engine::encode(&URL_SAFE_NO_PAD, salt.as_slice()),
            cipher: DeviceCipher::Aes256Gcm,
            nonce: Engine::encode(&URL_SAFE_NO_PAD, nonce.as_slice()),
            ciphertext: String::new(),
        };
        let key = (PasskeyKeyInput {
            prf_output,
            salt: &salt,
        })
        .derive()?;
        let cipher = Aes256Gcm::new_from_slice(key.as_ref())
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)?;
        let aad = DeviceIdentityAssociatedData::passkey(&record);
        let ciphertext = cipher
            .encrypt(
                &Array(nonce),
                Payload {
                    msg: identity.as_str().as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| DeviceKeyProtectionError::Encrypt)?;
        record.ciphertext = Engine::encode(&URL_SAFE_NO_PAD, &ciphertext);
        Ok(WrappedDeviceIdentity::PasskeyWrappedLocal(record))
    }
}
impl From<PasskeyRecordMetadata<'_>> for WrappedDeviceIdentityV3 {
    fn from(input: PasskeyRecordMetadata<'_>) -> Self {
        let PasskeyRecordMetadata {
            credential_id,
            user_handle,
            prf_input,
        } = input;

        Self::PasskeyDerived(PasskeyDerivedDeviceIdentity {
            version: PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION,
            credential_id: Engine::encode(&URL_SAFE_NO_PAD, credential_id.as_ref()),
            user_handle: Engine::encode(&URL_SAFE_NO_PAD, user_handle.as_ref()),
            prf_input: Engine::encode(&URL_SAFE_NO_PAD, prf_input.as_ref()),
            kdf: PasskeyKdf::HkdfSha256,
        })
    }
}
impl PasskeyKeyInput<'_> {
    fn derive(&self) -> DeviceKeyProtectionResult<Zeroizing<[u8; AES_KEY_LEN]>> {
        let PasskeyKeyInput { prf_output, salt } = *self;

        if salt.len() != PASSKEY_WRAPPING_SALT_LEN {
            return Err(DeviceKeyProtectionError::KeyDerivation);
        }
        let hkdf = Hkdf::<Sha256>::new(Some(salt), prf_output.as_ref());
        let mut key = Zeroizing::new([0u8; AES_KEY_LEN]);
        hkdf.expand(PASSKEY_WRAPPING_HKDF_INFO, key.as_mut())
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)?;
        Ok(key)
    }
}
struct PasskeyKeyInput<'a> {
    prf_output: &'a WebAuthnPrfOutput,
    salt: &'a [u8],
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PasskeyRecoveryRequest, PasskeyRegistration, PasskeyRegistrationInput};

    #[derive(Debug, thiserror::Error)]
    enum ProtectedRecordMismatch {
        #[error("expected passkey-derived record")]
        ExpectedDerived,
        #[error("expected passkey-wrapped-local record")]
        ExpectedWrappedLocal,
    }

    struct ProtectedRecordFixture<'a> {
        record: &'a WrappedDeviceIdentity,
    }
    impl<'a> ProtectedRecordFixture<'a> {
        fn passkey_derived_record(
            &self,
        ) -> Result<&'a PasskeyDerivedDeviceIdentity, ProtectedRecordMismatch> {
            match self.record {
                WrappedDeviceIdentity::PasskeyDerived(inner) => Ok(inner),
                WrappedDeviceIdentity::WordPin(_)
                | WrappedDeviceIdentity::PasskeyWrappedLocal(_) => {
                    Err(ProtectedRecordMismatch::ExpectedDerived)
                }
            }
        }
        fn passkey_wrapped_record(
            &self,
        ) -> Result<&'a PasskeyWrappedLocalDeviceIdentity, ProtectedRecordMismatch> {
            match self.record {
                WrappedDeviceIdentity::PasskeyWrappedLocal(inner) => Ok(inner),
                WrappedDeviceIdentity::WordPin(_) | WrappedDeviceIdentity::PasskeyDerived(_) => {
                    Err(ProtectedRecordMismatch::ExpectedWrappedLocal)
                }
            }
        }
    }
    #[test]
    fn wrapped_identity_rejects_retired_versions_and_duplicate_fields() {
        for invalid in [
            r#"{"version":1}"#,
            r#"{"protection":"passkey-derived","version":2,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256"}"#,
            r#"{"protection":"passkey-derived","version":3,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","protection":"passkey-derived"}"#,
            r#"{"protection":"passkey-derived","version":3,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","version":3}"#,
        ] {
            assert!(serde_json::from_str::<WrappedDeviceIdentity>(invalid).is_err());
        }
    }

    #[test]
    fn identity_metadata_is_checked_after_decoding() -> anyhow::Result<()> {
        let mismatched = r#"{"version":4,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","protection":"passkey-derived"}"#;
        let record: WrappedDeviceIdentity = serde_json::from_str(mismatched)?;
        assert!(matches!(
            record.validate_for_storage(),
            Err(DeviceKeyProtectionError::UnsupportedVersion(
                DeviceKeyProtectionVersion::PASSKEY_WRAPPED_LOCAL
            ))
        ));
        Ok(())
    }

    #[test]
    fn passkey_derived_record_stores_only_recovery_metadata() -> anyhow::Result<()> {
        let credential_id = WebAuthnCredentialId::try_from(vec![7u8; 48])?;
        let user_handle = WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let record = WrappedDeviceIdentity::from(PasskeyRecordMetadata {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
        });
        let json = serde_json::to_string(&WrappedDeviceIdentityVersions::from(record))?;
        let parsed = serde_json::from_str::<WrappedDeviceIdentityVersions>(&json)?.curr();
        parsed.validate_for_storage()?;

        assert_eq!(
            Option::<PasskeyDeviceProtectionMode>::from(&parsed),
            Some(PasskeyDeviceProtectionMode::Standard)
        );
        assert_eq!(WebAuthnCredentialId::try_from(&parsed)?, credential_id);
        assert_eq!(WebAuthnUserHandle::try_from(&parsed)?, user_handle);
        assert_eq!(WebAuthnPrfInput::try_from(&parsed)?, prf_input);
        let fixture = ProtectedRecordFixture { record: &parsed };
        assert!(matches!(
            fixture.passkey_wrapped_record(),
            Err(ProtectedRecordMismatch::ExpectedWrappedLocal)
        ));
        assert_eq!(
            fixture.passkey_derived_record()?.version,
            PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION
        );
        assert!(!json.contains("ciphertext"));
        assert!(!json.contains("AGE-SECRET-KEY-"));
        Ok(())
    }
    #[test]
    fn anti_hacker_record_wraps_random_identity_locally() -> anyhow::Result<()> {
        let credential_id = WebAuthnCredentialId::try_from(vec![7u8; 48])?;
        let user_handle = WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let prf_output = WebAuthnPrfOutput::try_from(vec![10u8; 32])?;
        let material = PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&prf_output)?;
        let json = serde_json::to_string(&WrappedDeviceIdentityVersions::from(
            material.record().clone(),
        ))?;
        let parsed = serde_json::from_str::<WrappedDeviceIdentityVersions>(&json)?.curr();
        parsed.validate_for_storage()?;
        let fixture = ProtectedRecordFixture { record: &parsed };
        assert!(matches!(
            fixture.passkey_derived_record(),
            Err(ProtectedRecordMismatch::ExpectedDerived)
        ));
        let record = fixture.passkey_wrapped_record()?;

        assert_eq!(
            Option::<PasskeyDeviceProtectionMode>::from(&parsed),
            Some(PasskeyDeviceProtectionMode::AntiHacker)
        );
        assert_eq!(
            record.version,
            PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION
        );
        assert_eq!(WebAuthnCredentialId::try_from(&parsed)?, credential_id);
        assert_eq!(WebAuthnUserHandle::try_from(&parsed)?, user_handle);
        assert_eq!(WebAuthnPrfInput::try_from(&parsed)?, prf_input);
        assert!(json.contains("ciphertext"));
        assert!(json.contains("nonce"));
        assert!(!json.contains("AGE-SECRET-KEY-"));
        assert_ne!(
            material.identity_secret(),
            &user_handle.derive_identity(&prf_output)?
        );
        Ok(())
    }
    #[test]
    fn anti_hacker_unlock_requires_local_wrapper_and_matching_prf() -> anyhow::Result<()> {
        let credential_id = WebAuthnCredentialId::try_from(vec![7u8; 48])?;
        let user_handle = WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let prf_output = WebAuthnPrfOutput::try_from(vec![10u8; 32])?;
        let material = PasskeyRegistration::from(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&prf_output)?;

        let unlocked = material
            .record()
            .unlock_passkey(&crate::PasskeyIdentityUnlock {
                stored_device_id: material.device_id(),
                prf_output: &prf_output,
            })?;
        assert_eq!(&unlocked, material.identity_secret());
        let wrong_output = WebAuthnPrfOutput::try_from(vec![11u8; 32])?;
        assert!(
            (material.record())
                .unlock_passkey(&crate::PasskeyIdentityUnlock {
                    stored_device_id: material.device_id(),
                    prf_output: &wrong_output
                })
                .is_err()
        );

        let recovered =
            PasskeyRecoveryRequest::deterministic().recover(&crate::PasskeyRecoveryInput {
                credential_id: &credential_id,
                user_handle: &user_handle,
                prf_output: &prf_output,
            })?;
        assert_ne!(recovered.device_id(), material.device_id());
        Ok(())
    }
    #[test]
    fn storage_checks_the_first_invalid_passkey_field_in_wire_order() {
        for (credential, handle, expected) in [
            ("!", "!", "credentialId"),
            ("AQ", "!", "userHandle"),
            ("AQ", "AQ", "prfInput"),
        ] {
            let record = WrappedDeviceIdentity::PasskeyDerived(PasskeyDerivedDeviceIdentity {
                version: PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION,
                credential_id: credential.to_owned(),
                user_handle: handle.to_owned(),
                prf_input: "!".to_owned(),
                kdf: PasskeyKdf::HkdfSha256,
            });
            assert!(
                matches!(record.validate_for_storage(), Err(DeviceKeyProtectionError::InvalidField(name)) if name == expected)
            );
        }
    }

    #[test]
    fn passkey_derived_record_rejects_invalid_metadata() {
        assert!(matches!(
            WebAuthnCredentialId::try_from(Vec::new()),
            Err(DeviceKeyProtectionError::CredentialIdEmpty)
        ));
        assert!(matches!(
            WebAuthnUserHandle::try_from(vec![1u8; 65]),
            Err(DeviceKeyProtectionError::UserHandleInvalid)
        ));
        assert!(matches!(
            WebAuthnPrfInput::try_from(vec![1u8; 31]),
            Err(DeviceKeyProtectionError::PrfInputInvalid)
        ));
    }
}
