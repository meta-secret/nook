#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Parameter-admitted ciphertext is decrypted once, without persistence or browser claims.
use super::{
    AES_GCM_NONCE_LEN, AGE_SECRET_KEY_PREFIX, Aead, Aes256Gcm, Array, Bech32,
    DeviceKeyProtectionError, DeviceKeyProtectionResult, Hrp, KeyInit, PASSKEY_WRAPPED_AAD_CONTEXT,
    PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION, PASSKEY_WRAPPING_SALT_LEN,
    PasskeyKeyInput, PasskeyWrappedLocalDeviceIdentity, Payload, WebAuthnPrfOutput,
    WrappedDeviceIdentityV3, Zeroize, Zeroizing,
};
use crate::wire::{DecryptedBytes, UnlockedDeviceIdentity};
use crate::{
    DeviceIdentityError, DeviceKeyDecryptionError, DeviceKeyProtectionField::Encoded,
    EncodedDeviceKeyProtectionField, ProtectionFieldError,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

/// Authenticated labels use the same wire spelling as their Serde representation.
trait AuthenticatedLabel: Copy + Into<&'static str> {
    fn as_bytes(&self) -> &'static [u8] {
        let label: &'static str = (*self).into();
        label.as_bytes()
    }
}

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
    fn decrypt(self) -> DeviceKeyProtectionResult<UnlockedDeviceIdentity> {
        let Self {
            key,
            nonce,
            ciphertext,
            aad,
        } = self;

        let cipher = Aes256Gcm::new((&*key).into());
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    &Array(nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(DeviceKeyDecryptionError::Authentication)?,
        );
        Ok(UnlockedDeviceIdentity::try_from(DecryptedBytes(plaintext))?)
    }
}
impl WrappedDeviceIdentityV3 {
    /// Validate framing before storage. Authentication still requires the owning credential.
    pub fn validate_for_storage(&self) -> DeviceKeyProtectionResult<()> {
        // The writer seals the 77-byte Bech32 age PQ identity and appends a 16-byte GCM tag.
        const SEALED_IDENTITY_LEN: usize = 77 + 16;
        self.validate_protection_metadata()?;
        let record = match self {
            Self::PasskeyDerived(_) | Self::WordPin(_) => return Ok(()),
            Self::PasskeyWrappedLocal(record) => record,
        };
        ProtectionField {
            name: EncodedDeviceKeyProtectionField::HkdfSalt,
            encoded: &record.hkdf_salt,
        }
        .fixed::<PASSKEY_WRAPPING_SALT_LEN>()?;
        ProtectionField {
            name: EncodedDeviceKeyProtectionField::Nonce,
            encoded: &record.nonce,
        }
        .fixed::<AES_GCM_NONCE_LEN>()?;
        ProtectionField {
            name: EncodedDeviceKeyProtectionField::Ciphertext,
            encoded: &record.ciphertext,
        }
        .fixed::<SEALED_IDENTITY_LEN>()?;
        Ok(())
    }
}
impl PasskeyWrappedLocalDeviceIdentity {
    pub(in super::super) fn unwrap(
        &self,
        prf_output: &WebAuthnPrfOutput,
    ) -> DeviceKeyProtectionResult<UnlockedDeviceIdentity> {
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
            name: EncodedDeviceKeyProtectionField::HkdfSalt,
            encoded: &record.hkdf_salt,
        })
        .fixed::<PASSKEY_WRAPPING_SALT_LEN>()?;
        let nonce = (ProtectionField {
            name: EncodedDeviceKeyProtectionField::Nonce,
            encoded: &record.nonce,
        })
        .fixed::<AES_GCM_NONCE_LEN>()?;
        let ciphertext = (ProtectionField {
            name: EncodedDeviceKeyProtectionField::Ciphertext,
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
    pub(super) name: EncodedDeviceKeyProtectionField,
    pub(super) encoded: &'a str,
}
impl ProtectionField<'_> {
    pub(super) fn decode(&self) -> DeviceKeyProtectionResult<Vec<u8>> {
        let Self { name, encoded } = *self;

        URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|error| DeviceKeyProtectionError::InvalidField(Encoded(name, error.into())))
    }
    pub(super) fn fixed<const N: usize>(&self) -> DeviceKeyProtectionResult<[u8; N]> {
        let Self { name, encoded } = *self;

        let mut fixed = [0u8; N];
        let cause = match URL_SAFE_NO_PAD.decode_slice(encoded, &mut fixed) {
            Ok(length) if length == N => return Ok(fixed),
            Ok(_) => ProtectionFieldError::TooShort,
            Err(error) => error.into(),
        };
        fixed.zeroize();
        Err(DeviceKeyProtectionError::InvalidField(Encoded(name, cause)))
    }
}
pub(super) struct DeviceIdentityAssociatedData(Zeroizing<Vec<u8>>);
impl DeviceIdentityAssociatedData {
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
    pub(in super::super) fn encode(&self) -> Result<UnlockedDeviceIdentity, DeviceIdentityError> {
        let secret_bytes = self.bytes;

        let hrp = Hrp::parse(AGE_SECRET_KEY_PREFIX).map_err(DeviceIdentityError::Prefix)?;
        let mut encoded = Zeroizing::new(bech32::encode::<Bech32>(hrp, secret_bytes)?);
        encoded.make_ascii_uppercase();
        UnlockedDeviceIdentity::try_from(encoded)
    }
}
#[cfg(test)]
mod tests {
    use super::super::{
        DeviceIdentityProtection, PasskeyProtectionInput, WebAuthnCredentialId, WebAuthnPrfInput,
        WebAuthnUserHandle,
    };
    use super::*;
    use crate::EncodedDeviceKeyProtectionField::{Ciphertext, HkdfSalt, Nonce};
    use crate::{AppKey, DeviceIdentitySecret, WrappedDeviceIdentity};
    use base64::{DecodeError, DecodeSliceError};
    use std::error::Error;

    struct EncryptedIdentityFixture {
        identity: DeviceIdentitySecret,
        record: PasskeyWrappedLocalDeviceIdentity,
        output: WebAuthnPrfOutput,
    }
    impl EncryptedIdentityFixture {
        fn new() -> anyhow::Result<Self> {
            let identity = AppKey::generate().secret_string();
            let credential_id = WebAuthnCredentialId::try_from(vec![7; 48])?;
            let user_handle = WebAuthnUserHandle::try_from(vec![8; 32])?;
            let prf_input = WebAuthnPrfInput::deterministic();
            let output = WebAuthnPrfOutput::try_from(vec![10; 32])?;
            let wrapped = DeviceIdentityProtection::from(&identity).with_passkey(
                &PasskeyProtectionInput {
                    credential_id: &credential_id,
                    user_handle: &user_handle,
                    prf_input: &prf_input,
                    prf_output: &output,
                },
            )?;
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
    }

    #[test]
    fn field_decoders_retain_length_causes_and_redact_rejected_symbols() -> anyhow::Result<()> {
        let field = ProtectionField {
            name: HkdfSalt,
            encoded: "A",
        };
        let Err(DeviceKeyProtectionError::InvalidField(Encoded(HkdfSalt, direct))) = field.decode()
        else {
            anyhow::bail!("expected a salt length error");
        };
        let Err(DeviceKeyProtectionError::InvalidField(Encoded(HkdfSalt, fixed))) =
            field.fixed::<32>()
        else {
            anyhow::bail!("expected a fixed salt length error");
        };
        assert_eq!(direct.to_string(), "Invalid base64url length.");
        assert_eq!(fixed.to_string(), direct.to_string());
        assert_eq!(
            direct
                .source()
                .and_then(|cause| cause.downcast_ref::<DecodeError>()),
            Some(&DecodeError::InvalidLength(1))
        );
        let slice = fixed
            .source()
            .and_then(|cause| cause.downcast_ref::<DecodeSliceError>())
            .ok_or_else(|| anyhow::anyhow!("missing slice decoder error"))?;
        assert_eq!(
            slice
                .source()
                .and_then(|cause| cause.downcast_ref::<DecodeError>()),
            Some(&DecodeError::InvalidLength(1))
        );
        let noncanonical = ProtectionField {
            encoded: "AB",
            ..field
        };
        let Err(DeviceKeyProtectionError::InvalidField(Encoded(HkdfSalt, rejected))) =
            noncanonical.fixed::<32>()
        else {
            anyhow::bail!("expected a rejected final symbol");
        };
        assert_eq!(rejected, ProtectionFieldError::InvalidLastSymbol);
        assert!(rejected.source().is_none());
        Ok(())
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
            Err(DeviceKeyProtectionError::InvalidField(Encoded(
                Ciphertext,
                ProtectionFieldError::TooShort
            )))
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
        fixture.record.version = crate::DeviceKeyProtectionVersion::PASSKEY_DERIVED;
        assert_eq!(
            DeviceIdentitySecret::from(prepared.decrypt()?),
            fixture.identity
        );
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
        let Err(error) = prepared.decrypt() else {
            anyhow::bail!("wrong PRF output decrypted the device identity");
        };
        let cause = error
            .source()
            .and_then(|source| source.downcast_ref::<DeviceKeyDecryptionError>())
            .ok_or_else(|| anyhow::anyhow!("missing device decryption cause"))?;
        assert!(
            cause
                .source()
                .is_some_and(<dyn Error + 'static>::is::<aes_gcm::Error>)
        );
        assert_eq!(
            error.to_string(),
            "Device-key authorization did not decrypt the device identity."
        );
        assert_eq!(
            serde_json::to_value(crate::DeviceKeyProtectionErrorKind::from(&error))?,
            "decrypt"
        );
        assert_eq!(
            DeviceIdentitySecret::from(fixture.record.prepare(&fixture.output)?.decrypt()?),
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
                Err(DeviceKeyProtectionError::Decrypt(
                    DeviceKeyDecryptionError::Authentication(_)
                ))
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
            assert!(serde_json::from_str::<WrappedDeviceIdentity>(&raw).is_err());
        }
        Ok(())
    }

    #[test]
    fn passkey_admission_retains_parameter_and_field_error_precedence() -> anyhow::Result<()> {
        let fixture = EncryptedIdentityFixture::new()?;
        let mut record = fixture.record.clone();
        record.version = crate::DeviceKeyProtectionVersion::PASSKEY_DERIVED;
        record.hkdf_salt = "!".to_owned();
        record.nonce = "!".to_owned();
        record.ciphertext = "!".to_owned();
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::UnsupportedVersion(_))
        ));
        record.version = PASSKEY_WRAPPED_LOCAL_DEVICE_KEY_PROTECTION_VERSION;
        let Err(error) = record.prepare(&fixture.output) else {
            anyhow::bail!("accepted invalid passkey salt");
        };
        assert!(matches!(
            error,
            DeviceKeyProtectionError::InvalidField(Encoded(
                HkdfSalt,
                ProtectionFieldError::InvalidByte
            ))
        ));
        assert_eq!(
            error.to_string(),
            "Invalid device-key protection field: hkdfSalt."
        );
        assert_eq!(
            serde_json::to_value(crate::DeviceKeyProtectionErrorKind::from(&error))?,
            "invalidField"
        );
        record.hkdf_salt = Engine::encode(&URL_SAFE_NO_PAD, [0u8; PASSKEY_WRAPPING_SALT_LEN - 1]);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField(Encoded(
                HkdfSalt,
                ProtectionFieldError::TooShort
            )))
        ));
        record.hkdf_salt.clone_from(&fixture.record.hkdf_salt);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField(Encoded(Nonce, _)))
        ));
        record.nonce.clone_from(&fixture.record.nonce);
        assert!(matches!(
            record.prepare(&fixture.output),
            Err(DeviceKeyProtectionError::InvalidField(Encoded(
                Ciphertext,
                _
            )))
        ));
        let wrapped = WrappedDeviceIdentity::PasskeyWrappedLocal(record);
        assert!(matches!(
            wrapped.validate_for_storage(),
            Err(DeviceKeyProtectionError::InvalidField(Encoded(
                Ciphertext,
                _
            )))
        ));
        Ok(())
    }

    #[test]
    fn age_identity_encoding_matches_the_age_pq_test_vector() -> anyhow::Result<()> {
        let secret_bytes = [
            49, 189, 169, 15, 191, 159, 204, 221, 229, 207, 192, 237, 90, 3, 120, 197, 234, 103,
            234, 25, 61, 121, 56, 176, 59, 140, 93, 171, 185, 166, 125, 227,
        ];
        assert_eq!(
            DeviceIdentitySecret::from(
                (DeviceIdentitySecretEncoding {
                    bytes: &secret_bytes
                })
                .encode()?
            ),
            DeviceIdentitySecret::parse(
                "AGE-SECRET-KEY-PQ-1XX76JRALNLXDMEW0CRK45QMCCH4X06SE84UN3VPM33W6HWDX0H3SK3ZQFR"
            )?
        );
        Ok(())
    }
}
