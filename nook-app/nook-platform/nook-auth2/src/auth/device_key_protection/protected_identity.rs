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
    PASSKEY_WRAPPING_SALT_LEN, PIN_AAD_CONTEXT, PIN_DEVICE_KEY_PROTECTION_VERSION, PIN_MIN_LEN,
    PIN_SALT_LEN, PasskeyDeviceProtectionMode, Payload, Pbkdf2Sha256, Serialize, Sha256,
    URL_SAFE_NO_PAD, WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
    Zeroize, Zeroizing,
};
use crate::DeviceKeyDerivationIterations;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use strum::{EnumString, IntoStaticStr};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "protection", rename_all = "kebab-case")]
pub enum WrappedDeviceIdentityV1 {
    PasskeyWrappedLocal(PasskeyWrappedLocalDeviceIdentity),
    PasskeyDerived(PasskeyDerivedDeviceIdentity),
    Pin(PinWrappedDeviceIdentity),
}

pub type WrappedDeviceIdentity = Current<WrappedDeviceIdentityVersions>;

impl Versioned for WrappedDeviceIdentityV1 {
    type Family = WrappedDeviceIdentityVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum WrappedDeviceIdentityVersions {
    V1(WrappedDeviceIdentityV1),
}

impl From<WrappedDeviceIdentityV1> for WrappedDeviceIdentityVersions {
    fn from(value: WrappedDeviceIdentityV1) -> Self {
        Self::V1(value)
    }
}

impl VersionFamily for WrappedDeviceIdentityVersions {
    type Current = WrappedDeviceIdentityV1;
    const ID: ObjectId = ObjectId::WrappedDeviceIdentity;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceProtectionMode {
    Pin,
    Passkey,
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
pub enum PinKdf {
    #[strum(serialize = "pbkdf2-sha256")]
    Pbkdf2Sha256,
}

impl TryFrom<String> for PinKdf {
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PinWrappedDeviceIdentity {
    pub version: DeviceKeyProtectionVersion,
    pub kdf: PinKdf,
    pub iterations: DeviceKeyDerivationIterations,
    pub salt: String,
    pub cipher: DeviceCipher,
    pub nonce: String,
    pub ciphertext: String,
}

impl WrappedDeviceIdentityV1 {
    /// Check the stored protection discriminator before a keyring rewrite.
    /// This does not derive a key, decrypt a record or authenticate its owner.
    pub(crate) fn validate_protection_metadata(&self) -> DeviceKeyProtectionResult<()> {
        match self {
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
            Self::Pin(record) => {
                if record.version != PIN_DEVICE_KEY_PROTECTION_VERSION {
                    return Err(DeviceKeyProtectionError::UnsupportedVersion(record.version));
                }
                if u32::from(record.iterations) == 0 {
                    return Err(DeviceKeyProtectionError::UnsupportedParameters);
                }
            }
        }
        Ok(())
    }

    pub fn credential_id(&self) -> DeviceKeyProtectionResult<WebAuthnCredentialId> {
        let bytes = match self {
            Self::PasskeyDerived(record) => (ProtectionField {
                name: "credentialId",
                encoded: &record.credential_id,
            })
            .decode(),
            Self::PasskeyWrappedLocal(record) => (ProtectionField {
                name: "credentialId",
                encoded: &record.credential_id,
            })
            .decode(),
            Self::Pin(_) => Err(DeviceKeyProtectionError::UnsupportedParameters),
        }?;
        bytes.try_into()
    }

    pub fn user_handle(&self) -> DeviceKeyProtectionResult<WebAuthnUserHandle> {
        let bytes = match self {
            Self::PasskeyDerived(record) => (ProtectionField {
                name: "userHandle",
                encoded: &record.user_handle,
            })
            .decode(),
            Self::PasskeyWrappedLocal(record) => (ProtectionField {
                name: "userHandle",
                encoded: &record.user_handle,
            })
            .decode(),
            Self::Pin(_) => Err(DeviceKeyProtectionError::UnsupportedParameters),
        }?;
        bytes.try_into()
    }

    pub fn prf_input(&self) -> DeviceKeyProtectionResult<WebAuthnPrfInput> {
        let bytes = match self {
            Self::PasskeyDerived(record) => (ProtectionField {
                name: "prfInput",
                encoded: &record.prf_input,
            })
            .decode(),
            Self::PasskeyWrappedLocal(record) => (ProtectionField {
                name: "prfInput",
                encoded: &record.prf_input,
            })
            .decode(),
            Self::Pin(_) => Err(DeviceKeyProtectionError::UnsupportedParameters),
        }?;
        bytes.try_into()
    }

    #[must_use]
    pub fn protection_mode(&self) -> DeviceProtectionMode {
        match self {
            Self::PasskeyDerived(_) | Self::PasskeyWrappedLocal(_) => DeviceProtectionMode::Passkey,
            Self::Pin(_) => DeviceProtectionMode::Pin,
        }
    }

    /// Product `device_mode` for passkey-backed protection.
    ///
    /// Legacy PIN protection is not a `device_mode` value (`standard` / `anti-hacker`);
    /// callers that need the storage kind should use [`Self::protection_mode`].
    pub fn device_mode(&self) -> DeviceKeyProtectionResult<PasskeyDeviceProtectionMode> {
        match self {
            Self::PasskeyDerived(_) => Ok(PasskeyDeviceProtectionMode::Standard),
            Self::PasskeyWrappedLocal(_) => Ok(PasskeyDeviceProtectionMode::AntiHacker),
            Self::Pin(_) => Err(DeviceKeyProtectionError::UnsupportedParameters),
        }
    }
}

mod cipher;
mod pin;
use cipher::{DeviceIdentityAssociatedData, ProtectionField};

pub(super) use cipher::DeviceIdentitySecretEncoding;

/// Identity material selected for local protection, without a persistence claim.
/// Each operation borrows the caller's secret; a separate attempt can be constructed explicitly.
///
/// ```
/// use nook_auth2::{DeviceIdentityProtection, DeviceIdentitySecret, PasskeyProtectionInput};
/// let wrap = |identity: &DeviceIdentitySecret, input: &PasskeyProtectionInput<'_>| {
///     DeviceIdentityProtection::new(identity).with_passkey(input)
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
    #[must_use]
    pub fn new(identity: &'a DeviceIdentitySecret) -> Self {
        Self { identity }
    }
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
impl WrappedDeviceIdentityV1 {
    pub fn passkey_derived(input: &PasskeyRecordMetadata<'_>) -> DeviceKeyProtectionResult<Self> {
        let PasskeyRecordMetadata {
            credential_id,
            user_handle,
            prf_input,
        } = *input;

        Ok(WrappedDeviceIdentity::PasskeyDerived(
            PasskeyDerivedDeviceIdentity {
                version: PASSKEY_DERIVED_DEVICE_KEY_PROTECTION_VERSION,
                credential_id: Engine::encode(&URL_SAFE_NO_PAD, credential_id.as_ref()),
                user_handle: Engine::encode(&URL_SAFE_NO_PAD, user_handle.as_ref()),
                prf_input: Engine::encode(&URL_SAFE_NO_PAD, prf_input.as_ref()),
                kdf: PasskeyKdf::HkdfSha256,
            },
        ))
    }
    pub fn to_json(&self) -> DeviceKeyProtectionResult<String> {
        let record = self;

        serde_json::to_string(record).map_err(DeviceKeyProtectionError::Serialize)
    }
    pub fn parse(raw: &str) -> DeviceKeyProtectionResult<Self> {
        // Flattening requires an object. Read the enum first, then require its
        // buffered tag to be text because Serde also accepts variant indices.
        #[derive(Deserialize)]
        struct Object {
            #[serde(flatten)]
            record: WrappedDeviceIdentityV1,
            #[serde(flatten)]
            _tag: TextTag,
        }

        #[derive(Deserialize)]
        struct TextTag {
            #[serde(rename = "protection")]
            _text: String,
        }

        let Object { record, .. } =
            serde_json::from_str(raw).map_err(DeviceKeyProtectionError::Parse)?;
        record.validate_protection_metadata()?;
        Ok(WrappedDeviceIdentityVersions::V1(record).curr())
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

    struct ProtectedRecordFixture<'a> {
        record: &'a WrappedDeviceIdentity,
    }
    impl<'a> ProtectedRecordFixture<'a> {
        fn passkey_derived_record(&self) -> anyhow::Result<&'a PasskeyDerivedDeviceIdentity> {
            match self.record {
                WrappedDeviceIdentity::PasskeyDerived(inner) => Ok(inner),
                _ => Err(anyhow::anyhow!("expected passkey-derived record")),
            }
        }
        fn passkey_wrapped_record(&self) -> anyhow::Result<&'a PasskeyWrappedLocalDeviceIdentity> {
            match self.record {
                WrappedDeviceIdentity::PasskeyWrappedLocal(inner) => Ok(inner),
                _ => Err(anyhow::anyhow!("expected passkey-wrapped-local record")),
            }
        }
    }
    #[test]
    fn wrapped_identity_requires_named_fields_and_one_text_tag() {
        for invalid in [
            r#"["passkey-derived",3,"id","user","prf","hkdf-sha256"]"#,
            r#"{"version":1}"#,
            r#"{"protection":1,"version":3,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256"}"#,
            r#"{"protection":"passkey-derived","version":3,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","protection":"passkey-derived"}"#,
            r#"{"protection":"passkey-derived","version":3,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","version":3}"#,
        ] {
            assert!(matches!(
                WrappedDeviceIdentity::parse(invalid),
                Err(DeviceKeyProtectionError::Parse(_))
            ));
        }
    }

    #[test]
    fn malformed_identity_reports_the_json_error_location() -> anyhow::Result<()> {
        let Err(DeviceKeyProtectionError::Parse(error)) = WrappedDeviceIdentity::parse("\n  !")
        else {
            anyhow::bail!("expected a native JSON parse error")
        };
        assert!(error.is_syntax());
        assert_eq!(error.line(), 2);
        assert_eq!(error.column(), 3);
        Ok(())
    }

    #[test]
    fn identity_metadata_is_checked_after_decoding() {
        let mismatched = r#"{"version":2,"credentialId":"id","userHandle":"user","prfInput":"prf","kdf":"hkdf-sha256","protection":"passkey-derived"}"#;
        assert!(matches!(
            WrappedDeviceIdentity::parse(mismatched),
            Err(DeviceKeyProtectionError::UnsupportedVersion(
                DeviceKeyProtectionVersion::PIN
            ))
        ));
    }

    #[test]
    fn passkey_derived_record_stores_only_recovery_metadata() -> anyhow::Result<()> {
        let credential_id = WebAuthnCredentialId::try_from(vec![7u8; 48])?;
        let user_handle = WebAuthnUserHandle::try_from(vec![8u8; 32])?;
        let prf_input = WebAuthnPrfInput::deterministic();
        let record = WrappedDeviceIdentity::passkey_derived(&PasskeyRecordMetadata {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
        })?;
        let json = record.to_json()?;
        let parsed = WrappedDeviceIdentity::parse(&json)?;

        assert_eq!(parsed.protection_mode(), DeviceProtectionMode::Passkey);
        assert_eq!(parsed.credential_id()?, credential_id);
        assert_eq!(parsed.user_handle()?, user_handle);
        assert_eq!(parsed.prf_input()?, prf_input);
        assert_eq!(
            (ProtectedRecordFixture { record: &parsed })
                .passkey_derived_record()?
                .version,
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
        let material = PasskeyRegistration::new(PasskeyRegistrationInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_input: &prf_input,
            mode: PasskeyDeviceProtectionMode::AntiHacker,
        })
        .complete(&prf_output)?;
        let json = material.record().to_json()?;
        let parsed = WrappedDeviceIdentity::parse(&json)?;
        let record = (ProtectedRecordFixture { record: &parsed }).passkey_wrapped_record()?;

        assert_eq!(parsed.protection_mode(), DeviceProtectionMode::Passkey);
        assert_eq!(
            parsed.device_mode()?,
            PasskeyDeviceProtectionMode::AntiHacker
        );
        assert_eq!(
            record.version,
            PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION
        );
        assert_eq!(parsed.credential_id()?, credential_id);
        assert_eq!(parsed.user_handle()?, user_handle);
        assert_eq!(parsed.prf_input()?, prf_input);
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
        let material = PasskeyRegistration::new(PasskeyRegistrationInput {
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
