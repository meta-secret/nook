#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Parameter-admitted ciphertext is decrypted once, without persistence or browser claims.
use super::pin::{PinWrappingKeyInput, ValidatedPin};
use super::{
    AES_GCM_NONCE_LEN, AGE_SECRET_KEY_PREFIX, Aead, Aes256Gcm, Array, Bech32, DeviceIdentitySecret,
    DeviceKeyProtectionError, DeviceKeyProtectionResult, Hrp, KeyInit, PASSKEY_WRAPPED_AAD_CONTEXT,
    PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION, PASSKEY_WRAPPING_SALT_LEN,
    PIN_AAD_CONTEXT, PIN_DEVICE_KEY_PROTECTION_VERSION, PIN_SALT_LEN, PasskeyKeyInput,
    PasskeyWrappedLocalDeviceIdentity, Payload, PinKdf, WebAuthnPrfOutput, WrappedDeviceIdentity,
    WrappedDeviceIdentityV1, Zeroize, Zeroizing,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::str;

/// Authenticated labels use the same wire spelling as their Serde representation.
trait AuthenticatedLabel: Copy + Into<&'static str> {
    fn as_bytes(&self) -> &'static [u8] {
        let label: &'static str = (*self).into();
        label.as_bytes()
    }
}

impl AuthenticatedLabel for PinKdf {}
impl AuthenticatedLabel for super::PasskeyKdf {}
impl AuthenticatedLabel for super::DeviceCipher {}
impl AuthenticatedLabel for super::WrappedDeviceMode {}

struct PreparedIdentityDecryption {
    key: Zeroizing<[u8; 32]>,
    nonce: [u8; AES_GCM_NONCE_LEN],
    ciphertext: Vec<u8>,
    aad: Zeroizing<Vec<u8>>,
}
impl PreparedIdentityDecryption {
    fn decrypt(self) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let Self {
            key,
            nonce,
            ciphertext,
            aad,
        } = self;

        let cipher = Aes256Gcm::new_from_slice(key.as_ref())
            .map_err(|_| DeviceKeyProtectionError::KeyDerivation)?;
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    &Array(nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| DeviceKeyProtectionError::Decrypt)?,
        );
        let text = str::from_utf8(plaintext.as_ref())
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
        DeviceIdentitySecret::parse(text)
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)
    }
}
impl WrappedDeviceIdentityV1 {
    /// Validate framing before storage. Authentication still requires the owning credential.
    pub fn validate_for_storage(&self) -> DeviceKeyProtectionResult<()> {
        // The writer seals the 77-byte Bech32 age PQ identity and appends a 16-byte GCM tag.
        const SEALED_IDENTITY_LEN: usize = 77 + 16;
        self.validate_protection_metadata()?;
        if matches!(self, Self::PasskeyDerived(_) | Self::PasskeyWrappedLocal(_)) {
            self.credential_id()?;
            self.user_handle()?;
            self.prf_input()?;
        }
        let (nonce, ciphertext) = match self {
            Self::PasskeyDerived(_) => return Ok(()),
            Self::PasskeyWrappedLocal(record) => {
                ProtectionField {
                    name: "hkdfSalt",
                    encoded: &record.hkdf_salt,
                }
                .fixed::<PASSKEY_WRAPPING_SALT_LEN>()?;
                (&record.nonce, &record.ciphertext)
            }
            Self::Pin(record) => {
                ProtectionField {
                    name: "salt",
                    encoded: &record.salt,
                }
                .fixed::<PIN_SALT_LEN>()?;
                (&record.nonce, &record.ciphertext)
            }
        };
        ProtectionField {
            name: "nonce",
            encoded: nonce,
        }
        .fixed::<AES_GCM_NONCE_LEN>()?;
        ProtectionField {
            name: "ciphertext",
            encoded: ciphertext,
        }
        .fixed::<SEALED_IDENTITY_LEN>()?;
        Ok(())
    }

    pub fn unwrap_pin(&self, pin: &str) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        self.prepare_pin(pin)?.decrypt()
    }
    fn prepare_pin(&self, pin: &str) -> DeviceKeyProtectionResult<PreparedIdentityDecryption> {
        let record = self;

        let WrappedDeviceIdentity::Pin(record) = record else {
            return Err(DeviceKeyProtectionError::UnsupportedParameters);
        };
        let pin = ValidatedPin::parse(pin)?;
        if record.version != PIN_DEVICE_KEY_PROTECTION_VERSION {
            return Err(DeviceKeyProtectionError::UnsupportedVersion(record.version));
        }
        if u32::from(record.iterations) == 0 {
            return Err(DeviceKeyProtectionError::UnsupportedParameters);
        }

        let salt = (ProtectionField {
            name: "salt",
            encoded: &record.salt,
        })
        .fixed::<PIN_SALT_LEN>()?;
        let nonce = (ProtectionField {
            name: "nonce",
            encoded: &record.nonce,
        })
        .fixed::<AES_GCM_NONCE_LEN>()?;
        let ciphertext = (ProtectionField {
            name: "ciphertext",
            encoded: &record.ciphertext,
        })
        .decode()?;
        let key = pin.wrapping_key(&PinWrappingKeyInput {
            salt: &salt,
            iterations: record.iterations.into(),
        })?;
        let aad = DeviceIdentityAssociatedData::pin(&PinAssociatedData {
            salt: &salt,
            nonce: &nonce,
            iterations: record.iterations.into(),
        });
        Ok(PreparedIdentityDecryption {
            key,
            nonce,
            ciphertext,
            aad,
        })
    }
}
impl PasskeyWrappedLocalDeviceIdentity {
    pub(in super::super) fn unwrap(
        &self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        self.prepare(prf_output)?.decrypt()
    }
    fn prepare(
        &self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<PreparedIdentityDecryption> {
        let record = self;

        if record.version != PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION {
            return Err(DeviceKeyProtectionError::UnsupportedVersion(record.version));
        }
        let salt = (ProtectionField {
            name: "hkdfSalt",
            encoded: &record.hkdf_salt,
        })
        .fixed::<PASSKEY_WRAPPING_SALT_LEN>()?;
        let nonce = (ProtectionField {
            name: "nonce",
            encoded: &record.nonce,
        })
        .fixed::<AES_GCM_NONCE_LEN>()?;
        let ciphertext = (ProtectionField {
            name: "ciphertext",
            encoded: &record.ciphertext,
        })
        .decode()?;
        let key = (PasskeyKeyInput {
            prf_output,
            salt: &salt,
        })
        .derive()?;
        let aad = DeviceIdentityAssociatedData::passkey(record);
        Ok(PreparedIdentityDecryption {
            key,
            nonce,
            ciphertext,
            aad,
        })
    }
}
pub(super) struct ProtectionField<'a> {
    pub(super) name: &'static str,
    pub(super) encoded: &'a str,
}
impl ProtectionField<'_> {
    pub(super) fn decode(&self) -> DeviceKeyProtectionResult<Vec<u8>> {
        let Self { name, encoded } = *self;

        URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| DeviceKeyProtectionError::InvalidField(name))
    }
    pub(super) fn fixed<const N: usize>(&self) -> DeviceKeyProtectionResult<[u8; N]> {
        let Self { name, encoded } = *self;

        let mut fixed = [0u8; N];
        match URL_SAFE_NO_PAD.decode_slice(encoded, &mut fixed) {
            Ok(length) if length == N => Ok(fixed),
            Ok(_) | Err(_) => {
                fixed.zeroize();
                Err(DeviceKeyProtectionError::InvalidField(name))
            }
        }
    }
}
pub(super) struct DeviceIdentityAssociatedData(Zeroizing<Vec<u8>>);
pub(super) struct PinAssociatedData<'a> {
    pub(super) salt: &'a [u8],
    pub(super) nonce: &'a [u8],
    pub(super) iterations: u32,
}
impl DeviceIdentityAssociatedData {
    pub(super) fn pin(input: &PinAssociatedData<'_>) -> Zeroizing<Vec<u8>> {
        let PinAssociatedData {
            salt,
            nonce,
            iterations,
        } = *input;

        let mut aad = Self(Zeroizing::new(Vec::with_capacity(
            PIN_AAD_CONTEXT.len() + salt.len() + nonce.len() + 16,
        )));
        aad.0.extend_from_slice(PIN_AAD_CONTEXT);
        aad = aad.append(&PIN_DEVICE_KEY_PROTECTION_VERSION.to_be_bytes());
        aad = aad.append(PinKdf::Pbkdf2Sha256.as_bytes());
        aad = aad.append(&iterations.to_be_bytes());
        aad = aad.append(salt);
        aad = aad.append(nonce);
        aad.0
    }
    pub(super) fn passkey(record: &PasskeyWrappedLocalDeviceIdentity) -> Zeroizing<Vec<u8>> {
        let mut aad = Self(Zeroizing::new(Vec::new()));
        aad.0.extend_from_slice(PASSKEY_WRAPPED_AAD_CONTEXT);
        aad = aad.append(&record.version.to_be_bytes());
        // Frozen AAD includes the parent variant tag, without JSON quoting.
        aad = aad.append(b"passkey-wrapped-local");
        aad = aad.append(record.device_mode.as_bytes());
        aad = aad.append(record.credential_id.as_bytes());
        aad = aad.append(record.user_handle.as_bytes());
        aad = aad.append(record.prf_input.as_bytes());
        aad = aad.append(record.kdf.as_bytes());
        aad = aad.append(record.hkdf_salt.as_bytes());
        aad = aad.append(record.cipher.as_bytes());
        aad = aad.append(record.nonce.as_bytes());
        aad.0
    }
    fn append(mut self, value: &[u8]) -> Self {
        let target = &mut self.0;

        let length = u32::try_from(value.len()).unwrap_or(u32::MAX);
        target.extend_from_slice(&length.to_be_bytes());
        target.extend_from_slice(value);
        self
    }
}
pub(in super::super) struct DeviceIdentitySecretEncoding<'a> {
    pub(in super::super) bytes: &'a [u8],
}
impl DeviceIdentitySecretEncoding<'_> {
    pub(in super::super) fn encode(&self) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let secret_bytes = self.bytes;

        let hrp = Hrp::parse(AGE_SECRET_KEY_PREFIX)
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
        let mut encoded = bech32::encode::<Bech32>(hrp, secret_bytes)
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)?;
        encoded.make_ascii_uppercase();
        DeviceIdentitySecret::try_from(encoded)
            .map_err(|_| DeviceKeyProtectionError::InvalidDeviceIdentity)
    }
}
#[cfg(test)]
mod tests {
    use super::super::{
        DeviceIdentityProtection, PasskeyProtectionInput, WebAuthnCredentialId, WebAuthnPrfInput,
        WebAuthnUserHandle,
    };
    use super::*;
    use crate::DeviceIdentity;

    struct EncryptedIdentityFixture {
        identity: DeviceIdentitySecret,
        record: PasskeyWrappedLocalDeviceIdentity,
        output: WebAuthnPrfOutput,
    }
    impl EncryptedIdentityFixture {
        fn new() -> anyhow::Result<Self> {
            let identity = DeviceIdentity::generate()?.secret_string();
            let credential_id = WebAuthnCredentialId::try_from(vec![7; 48])?;
            let user_handle = WebAuthnUserHandle::try_from(vec![8; 32])?;
            let prf_input = WebAuthnPrfInput::deterministic();
            let output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
            let wrapped =
                DeviceIdentityProtection::new(&identity).with_passkey(&PasskeyProtectionInput {
                    credential_id: &credential_id,
                    user_handle: &user_handle,
                    prf_input: &prf_input,
                    prf_output: &output,
                })?;
            let WrappedDeviceIdentity::PasskeyWrappedLocal(record) = wrapped else {
                anyhow::bail!("expected passkey-wrapped record");
            };
            Ok(Self {
                identity,
                record,
                output,
            })
        }
    }

    enum AuthenticatedMetadata {
        Credential,
        UserHandle,
        PrfInput,
        Salt,
        Nonce,
    }
    impl AuthenticatedMetadata {
        fn tamper(
            &self,
            mut record: PasskeyWrappedLocalDeviceIdentity,
        ) -> anyhow::Result<PasskeyWrappedLocalDeviceIdentity> {
            let encoded = match self {
                Self::Credential => &record.credential_id,
                Self::UserHandle => &record.user_handle,
                Self::PrfInput => &record.prf_input,
                Self::Salt => &record.hkdf_salt,
                Self::Nonce => &record.nonce,
            };
            let mut bytes = Engine::decode(&URL_SAFE_NO_PAD, encoded)?;
            let first = bytes
                .first_mut()
                .ok_or_else(|| anyhow::anyhow!("authenticated metadata must not be empty"))?;
            *first ^= 0x80;
            let encoded = match self {
                Self::Credential => &mut record.credential_id,
                Self::UserHandle => &mut record.user_handle,
                Self::PrfInput => &mut record.prf_input,
                Self::Salt => &mut record.hkdf_salt,
                Self::Nonce => &mut record.nonce,
            };
            *encoded = Engine::encode(&URL_SAFE_NO_PAD, &bytes);
            Ok(record)
        }
    }

    #[test]
    fn protected_key_aad_keeps_the_released_length_prefixed_labels() {
        let record = PasskeyWrappedLocalDeviceIdentity {
            version: PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION,
            device_mode: crate::WrappedDeviceMode::AntiHacker,
            credential_id: "a".into(),
            user_handle: "b".into(),
            prf_input: "c".into(),
            kdf: crate::PasskeyKdf::HkdfSha256,
            hkdf_salt: "d".into(),
            cipher: crate::DeviceCipher::Aes256Gcm,
            nonce: "e".into(),
            ciphertext: String::new(),
        };
        assert_eq!(
            DeviceIdentityAssociatedData::passkey(&record).as_slice(),
            b"nook/device-identity-passkey-wrapped-local/v1\0\0\0\x04\0\0\0\x04\
              \0\0\0\x15passkey-wrapped-local\0\0\0\x0banti-hacker\
              \0\0\0\x01a\0\0\0\x01b\0\0\0\x01c\0\0\0\x0bhkdf-sha256\
              \0\0\0\x01d\0\0\0\x0baes-256-gcm\0\0\0\x01e"
        );
        let pin = PinAssociatedData {
            iterations: 1,
            salt: b"s",
            nonce: b"n",
        };
        assert_eq!(
            DeviceIdentityAssociatedData::pin(&pin).as_slice(),
            b"nook/device-identity-pin-record/v2\0\0\0\x04\0\0\0\x02\
              \0\0\0\x0dpbkdf2-sha256\0\0\0\x04\0\0\0\x01\
              \0\0\0\x01s\0\0\0\x01n"
        );
    }

    #[test]
    fn storage_requires_framed_ciphertext_without_deriving_a_key() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        let mut protected = WrappedDeviceIdentity::PasskeyWrappedLocal(fixture.record);
        protected.validate_for_storage()?;
        let WrappedDeviceIdentity::PasskeyWrappedLocal(record) = &mut protected else {
            anyhow::bail!("expected wrapped identity")
        };
        record.ciphertext = URL_SAFE_NO_PAD.encode([42; 32]);
        assert!(matches!(
            protected.validate_for_storage(),
            Err(DeviceKeyProtectionError::InvalidField("ciphertext"))
        ));
        Ok(())
    }

    #[test]
    fn prepared_decryption_retains_exact_ciphertext_and_survives_source_changes()
    -> anyhow::Result<()> {
        let mut fixture = EncryptedIdentityFixture::new()?;
        let original = fixture.record.clone();
        {
            let prepared = fixture.record.prepare(&fixture.output)?;
            assert_eq!(
                prepared.ciphertext,
                Engine::decode(&URL_SAFE_NO_PAD, &original.ciphertext)?
            );
            assert_eq!(
                prepared.nonce.as_slice(),
                Engine::decode(&URL_SAFE_NO_PAD, &original.nonce)?
            );
            assert_eq!(
                prepared.aad.as_slice(),
                DeviceIdentityAssociatedData::passkey(&original).as_slice()
            );
        }
        assert_eq!(fixture.record, original);
        let prepared = fixture.record.prepare(&fixture.output)?;
        fixture.record.ciphertext.clear();
        fixture.record.version = PIN_DEVICE_KEY_PROTECTION_VERSION;
        assert_eq!(prepared.decrypt()?, fixture.identity);
        assert!(matches!(
            fixture.record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::UnsupportedVersion(_))
        ));
        Ok(())
    }

    #[test]
    fn preparation_does_not_claim_prf_authentication() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        let wrong_output = WebAuthnPrfOutput::try_from(vec![11; 32])?;
        let prepared = fixture.record.prepare(&wrong_output)?;
        assert!(matches!(
            prepared.decrypt(),
            Err(DeviceKeyProtectionError::Decrypt)
        ));
        assert_eq!(
            fixture.record.prepare(&fixture.output)?.decrypt()?,
            fixture.identity
        );
        Ok(())
    }

    #[test]
    fn passkey_ciphertext_binds_credential_user_prf_salt_and_nonce() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        for field in [
            AuthenticatedMetadata::Credential,
            AuthenticatedMetadata::UserHandle,
            AuthenticatedMetadata::PrfInput,
            AuthenticatedMetadata::Salt,
            AuthenticatedMetadata::Nonce,
        ] {
            let tampered = field.tamper(fixture.record.clone())?;
            assert!(matches!(
                tampered.prepare(&fixture.output)?.decrypt(),
                Err(DeviceKeyProtectionError::Decrypt)
            ));
        }
        Ok(())
    }

    #[test]
    fn passkey_record_rejects_mixed_protection_bodies_and_algorithm_names() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        let record = WrappedDeviceIdentity::PasskeyWrappedLocal(fixture.record);
        for (field, invalid) in [
            ("protection", serde_json::json!("passkey-derived")),
            ("protection", serde_json::json!("pin")),
            ("protection", serde_json::json!("unexpected")),
            ("protection", serde_json::json!(0)),
            ("deviceMode", serde_json::json!("standard")),
            ("deviceMode", serde_json::json!({"anti-hacker":null})),
            ("kdf", serde_json::json!("pbkdf2-sha256")),
            ("kdf", serde_json::json!({"hkdf-sha256":null})),
            ("cipher", serde_json::json!("aes-gcm-256")),
            ("cipher", serde_json::json!(0)),
        ] {
            let mut wire = serde_json::to_value(&record)?;
            *wire
                .get_mut(field)
                .ok_or_else(|| anyhow::anyhow!("missing field"))? = invalid;
            let raw = serde_json::to_string(&wire)?;
            assert!(WrappedDeviceIdentity::parse(&raw).is_err());
        }
        Ok(())
    }

    #[test]
    fn passkey_admission_retains_parameter_and_field_error_precedence() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        let mut record = fixture.record.clone();
        record.version = PIN_DEVICE_KEY_PROTECTION_VERSION;
        record.hkdf_salt = "!".to_owned();
        record.nonce = "!".to_owned();
        record.ciphertext = "!".to_owned();
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::UnsupportedVersion(_))
        ));
        record.version = PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION;
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField("hkdfSalt"))
        ));
        record.hkdf_salt = Engine::encode(&URL_SAFE_NO_PAD, [0u8; PASSKEY_WRAPPING_SALT_LEN - 1]);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField("hkdfSalt"))
        ));
        record.hkdf_salt.clone_from(&fixture.record.hkdf_salt);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField("nonce"))
        ));
        record.nonce.clone_from(&fixture.record.nonce);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField("ciphertext"))
        ));
        let wrapped = WrappedDeviceIdentity::PasskeyWrappedLocal(record);
        assert_eq!(WrappedDeviceIdentity::parse(&wrapped.to_json()?)?, wrapped);
        Ok(())
    }

    #[test]
    fn pin_preparation_can_end_without_changing_the_record() -> anyhow::Result<()> {
        let identity = DeviceIdentity::generate()?.secret_string();
        let record = DeviceIdentityProtection::new(&identity).with_pin("123456")?;
        let before = record.clone();
        {
            let _prepared = record.prepare_pin("123456")?;
        }
        assert_eq!(record, before);
        assert_eq!(record.prepare_pin("123456")?.decrypt()?, identity);
        Ok(())
    }

    #[test]
    fn age_identity_encoding_matches_the_age_pq_test_vector() -> anyhow::Result<()> {
        let secret_bytes = [
            49, 189, 169, 15, 191, 159, 204, 221, 229, 207, 192, 237, 90, 3, 120, 197, 234, 103,
            234, 25, 61, 121, 56, 176, 59, 140, 93, 171, 185, 166, 125, 227,
        ];
        assert_eq!(
            (DeviceIdentitySecretEncoding {
                bytes: &secret_bytes
            })
            .encode()?,
            DeviceIdentitySecret::parse(
                "AGE-SECRET-KEY-PQ-1XX76JRALNLXDMEW0CRK45QMCCH4X06SE84UN3VPM33W6HWDX0H3SK3ZQFR"
            )?
        );
        Ok(())
    }
}
