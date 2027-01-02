//! Structural admission of the exact encrypted enrollment envelope.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{EnrollmentKeyDerivation, IV_LEN};
use crate::EnrollmentKeyDerivationIterations;
use crate::auth::enrollment::{
    DecryptedEnrollmentPayload, EnrollmentCipher, EnrollmentCodeEnvelope, EnrollmentEntryLabel,
    EnrollmentKdf, EnrollmentProviderPayload,
};
use crate::errors::{EnrollmentError, EnrollmentField, EnrollmentResult};
use aes_gcm::aead::{Aead, array::Array};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

/// Structurally checked encrypted input, consumed by decryption.
///
/// This proves structural admission only. Outer metadata is not authenticated;
/// this does not prove expiry, replay prevention, or vault/provider authorization.
/// Parsing the same code again remains possible.
///
/// Admission allows observation followed by consuming decryption:
/// ```
/// use nook_auth2::{CheckedEnrollmentEnvelope, DecryptedEnrollmentPayload, EnrollmentResult};
/// let decrypt = |code: &str, password: &str| -> EnrollmentResult<DecryptedEnrollmentPayload> {
///     let checked = CheckedEnrollmentEnvelope::parse(code)?;
///     assert!(!checked.envelope().entry_id.is_empty());
///     checked.decrypt(password)
/// };
/// ```
///
/// Public wire data cannot construct checked authority:
/// ```compile_fail,E0451
/// use nook_auth2::{CheckedEnrollmentEnvelope, EnrollmentCodeEnvelope};
/// let forge = |wire: EnrollmentCodeEnvelope| CheckedEnrollmentEnvelope { envelope: wire };
/// ```
///
/// Checked ownership cannot be cloned:
/// ```compile_fail,E0599
/// use nook_auth2::CheckedEnrollmentEnvelope;
/// let duplicate = |checked: CheckedEnrollmentEnvelope| checked.clone();
/// ```
///
/// Deserialization cannot bypass admission:
/// ```compile_fail,E0277
/// use nook_auth2::CheckedEnrollmentEnvelope;
/// let decode = |json: &str| serde_json::from_str::<CheckedEnrollmentEnvelope>(json);
/// ```
///
/// Observations cannot mutate the admitted input:
/// ```compile_fail,E0596
/// use nook_auth2::CheckedEnrollmentEnvelope;
/// let amend = |checked: CheckedEnrollmentEnvelope| checked.envelope().entry_id.clear();
/// ```
///
/// Decryption consumes the checked input even when it fails:
/// ```compile_fail,E0382
/// use nook_auth2::CheckedEnrollmentEnvelope;
/// let reuse = |checked: CheckedEnrollmentEnvelope| {
///     let first = checked.decrypt("password");
///     let second = checked.decrypt("password");
/// };
/// ```
pub struct CheckedEnrollmentEnvelope {
    envelope: EnrollmentCodeEnvelope,
}

impl CheckedEnrollmentEnvelope {
    /// Discovered files must use the issuer's work factor. An untrusted
    /// transport must not choose arbitrary CPU work on the receiving device.
    pub fn parse_current(code: &str) -> EnrollmentResult<Self> {
        let checked = Self::parse(code)?;
        match checked.envelope.iterations {
            EnrollmentKeyDerivationIterations::CURRENT => Ok(checked),
            _ => Err(crate::EnrollmentParameterError::WorkFactor.into()),
        }
    }

    /// Parse the wire envelope and check its structural parameters.
    pub fn parse(code: &str) -> EnrollmentResult<Self> {
        let cleaned = code.trim();
        if cleaned.is_empty() {
            return Err(crate::EnrollmentCodeError::Empty.into());
        }
        let bytes = Engine::decode(&URL_SAFE_NO_PAD, cleaned)
            .map_err(crate::Base64Failure::from)
            .map_err(crate::EnrollmentCodeError::Encoding)?;
        let envelope: EnrollmentCodeEnvelope = serde_json::from_slice(&bytes)
            .map_err(crate::JsonInputError::from)
            .map_err(crate::EnrollmentCodeError::Json)?;
        Self::validate(&envelope)?;
        Ok(Self { envelope })
    }

    /// Observe the admitted wire fields without changing the encrypted input.
    #[must_use]
    pub const fn envelope(&self) -> &EnrollmentCodeEnvelope {
        &self.envelope
    }

    /// Decrypt this exact envelope with the existing password and provider checks.
    pub fn decrypt(self, password: &str) -> EnrollmentResult<DecryptedEnrollmentPayload> {
        let envelope = self.envelope;
        let password = password.trim();
        if password.is_empty() {
            return Err(EnrollmentError::DecryptPasswordRequired);
        }

        let salt = Engine::decode(&URL_SAFE_NO_PAD, envelope.salt.as_str())
            .map_err(crate::Base64Failure::from)
            .map_err(crate::EnrollmentCodeError::Encoding)?;
        let iv: [u8; IV_LEN] = Engine::decode(&URL_SAFE_NO_PAD, envelope.iv.as_str())
            .map_err(crate::Base64Failure::from)
            .map_err(crate::EnrollmentCodeError::Encoding)?
            .try_into()
            .map_err(|_iv_bytes| crate::EnrollmentCodeError::IvLength)?;
        let ciphertext = Engine::decode(&URL_SAFE_NO_PAD, envelope.ct.as_str())
            .map_err(crate::Base64Failure::from)
            .map_err(crate::EnrollmentCodeError::Encoding)?;
        let cipher = envelope.iterations.cipher(EnrollmentKeyDerivation {
            password,
            salt: &salt,
        });
        // The payload holds vault DEKs and the invite seed: wipe it once parsed.
        let plaintext = zeroize::Zeroizing::new(
            cipher
                .decrypt(&Array(iv), ciphertext.as_slice())
                .map_err(crate::EnrollmentDecryptionError::Decrypt)?,
        );
        let provider_payload: EnrollmentProviderPayload = serde_json::from_slice(&plaintext)
            .map_err(crate::JsonInputError::from)
            .map_err(crate::EnrollmentDecryptionError::Decode)?;
        let EnrollmentProviderPayload {
            providers,
            keyring,
            invite,
        } = provider_payload;
        providers.validate()?;
        keyring
            .check()
            .map_err(crate::EnrollmentDecryptionError::Keyring)?;
        invite.check()?;

        Ok(DecryptedEnrollmentPayload {
            providers,
            keyring,
            invite,
            entry_id: envelope.entry_id,
            issued_at: envelope.issued_at,
        })
    }

    fn validate(envelope: &EnrollmentCodeEnvelope) -> EnrollmentResult<()> {
        match (envelope.kdf, envelope.cipher) {
            (EnrollmentKdf::Pbkdf2Sha256, EnrollmentCipher::AesGcm256) => {}
            (EnrollmentKdf::Unsupported(error), _) => {
                return Err(crate::EnrollmentParameterError::Kdf(error).into());
            }
            (_, EnrollmentCipher::Unsupported(error)) => {
                return Err(crate::EnrollmentParameterError::Cipher(error).into());
            }
        }
        if envelope.iterations == EnrollmentKeyDerivationIterations::from(0) {
            return Err(EnrollmentError::MissingKdfParameters);
        }
        if envelope.entry_id.is_empty() {
            return Err(EnrollmentError::MissingEntryId);
        }
        if matches!(&envelope.entry_label, EnrollmentEntryLabel::Labeled(label) if label.is_empty())
        {
            return Err(EnrollmentError::InvalidEntryLabel);
        }
        for (field, value) in [
            (EnrollmentField::Salt, &envelope.salt),
            (EnrollmentField::InitializationVector, &envelope.iv),
            (EnrollmentField::Ciphertext, &envelope.ct),
            (EnrollmentField::IssuedAt, &envelope.issued_at),
        ] {
            if value.is_empty() {
                return Err(EnrollmentError::MissingField { field });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CheckedEnrollmentEnvelope, EnrollmentCipher, EnrollmentCodeEnvelope, EnrollmentEntryLabel,
        EnrollmentKdf,
    };
    use crate::errors::{EnrollmentError, EnrollmentErrorKind, EnrollmentField};
    use base64::{DecodeError, Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use std::error::Error;

    struct EnrollmentDecryptionRejection<'a> {
        password: &'a str,
        expected: &'a EnrollmentError,
    }

    impl EnrollmentCodeEnvelope {
        fn admission_fixture() -> Self {
            Self {
                entry_id: "entry-1".to_owned(),
                entry_label: EnrollmentEntryLabel::Unlabeled,
                issued_at: "2026-06-23T12:00:00Z".to_owned(),
                kdf: EnrollmentKdf::Pbkdf2Sha256,
                iterations: 1.into(),
                salt: "AA".to_owned(),
                cipher: EnrollmentCipher::AesGcm256,
                iv: "AA".to_owned(),
                ct: "AA".to_owned(),
            }
        }

        fn expect_decryption_error(
            &self,
            rejection: &EnrollmentDecryptionRejection<'_>,
        ) -> anyhow::Result<()> {
            let EnrollmentDecryptionRejection { password, expected } = *rejection;
            let encoded = Engine::encode(&URL_SAFE_NO_PAD, serde_json::to_vec(self)?.as_slice());
            match CheckedEnrollmentEnvelope::parse(&encoded)
                .and_then(|checked| checked.decrypt(password))
            {
                Err(actual) => actual.assert_rejection(expected),
                Ok(_) => anyhow::bail!("expected enrollment rejection"),
            }
            Ok(())
        }
    }

    #[test]
    fn invalid_padding_preserves_the_decoder_error_without_exposing_rejected_bytes()
    -> anyhow::Result<()> {
        let Err(error) = CheckedEnrollmentEnvelope::parse("AA==") else {
            anyhow::bail!("accepted a padded enrollment code");
        };
        assert_eq!(
            EnrollmentErrorKind::from(&error),
            EnrollmentErrorKind::InvalidCode
        );
        assert_eq!(
            error
                .source()
                .and_then(Error::source)
                .and_then(Error::source)
                .and_then(|cause| cause.downcast_ref::<DecodeError>()),
            Some(&DecodeError::InvalidPadding)
        );
        let Err(rejected) = CheckedEnrollmentEnvelope::parse("!AAA") else {
            anyhow::bail!("accepted a non-alphabet byte");
        };
        let reason = rejected
            .source()
            .and_then(Error::source)
            .ok_or_else(|| anyhow::anyhow!("missing enrollment encoding failure"))?;
        assert_eq!(
            reason.downcast_ref::<crate::Base64Failure>(),
            Some(&crate::Base64Failure::InvalidByte)
        );
        assert!(reason.source().is_none());
        Ok(())
    }

    #[test]
    fn discovery_refuses_foreign_work_factors_before_derivation() -> anyhow::Result<()> {
        let mut wire = EnrollmentCodeEnvelope::admission_fixture();
        for rounds in [1, u32::MAX] {
            wire.iterations = rounds.into();
            assert!(matches!(
                CheckedEnrollmentEnvelope::parse_current(&wire.encode()?),
                Err(EnrollmentError::UnsupportedEncryptionParameters(_))
            ));
        }
        Ok(())
    }

    #[test]
    fn structural_errors_precede_empty_password_in_existing_order() -> anyhow::Result<()> {
        let mut wire = EnrollmentCodeEnvelope::admission_fixture();
        wire.iterations = 0.into();
        wire.entry_id.clear();
        wire.entry_label = EnrollmentEntryLabel::Labeled(String::new());
        wire.salt.clear();
        wire.iv.clear();
        wire.ct.clear();
        wire.issued_at.clear();
        for field in ["kdf", "cipher"] {
            let mut invalid = serde_json::to_value(&wire)?;
            *invalid
                .get_mut(field)
                .ok_or_else(|| anyhow::anyhow!("missing parameter"))? = "unsupported".into();
            let code = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&invalid)?);
            assert!(matches!(
                CheckedEnrollmentEnvelope::parse(&code),
                Err(EnrollmentError::UnsupportedEncryptionParameters(_))
            ));
            let unchecked: EnrollmentCodeEnvelope = serde_json::from_value(invalid)?;
            assert!(serde_json::to_string(&unchecked).is_err());
        }
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::MissingKdfParameters,
        })?;
        wire.iterations = 1.into();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::MissingEntryId,
        })?;
        wire.entry_id = "entry-1".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::InvalidEntryLabel,
        })?;
        wire.entry_label = EnrollmentEntryLabel::Unlabeled;
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::MissingField {
                field: EnrollmentField::Salt,
            },
        })?;
        wire.salt = "AA".to_owned();
        let Err(error) = CheckedEnrollmentEnvelope::parse(&wire.encode()?)
            .and_then(|checked| checked.decrypt(" "))
        else {
            anyhow::bail!("accepted enrollment without an initialization vector");
        };
        assert!(matches!(
            error,
            EnrollmentError::MissingField {
                field: EnrollmentField::InitializationVector,
            }
        ));
        assert_eq!(error.to_string(), "Enrollment code is missing iv.");
        assert_eq!(
            serde_json::to_value(EnrollmentErrorKind::from(&error))?,
            "missingField"
        );
        wire.iv = "AA".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::MissingField {
                field: EnrollmentField::Ciphertext,
            },
        })?;
        wire.ct = "AA".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::MissingField {
                field: EnrollmentField::IssuedAt,
            },
        })?;
        wire.issued_at = "present".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::DecryptPasswordRequired,
        })?;
        Ok(())
    }

    #[test]
    fn password_check_precedes_byte_decoding_and_iv_keeps_fixed_length() -> anyhow::Result<()> {
        let mut wire = EnrollmentCodeEnvelope::admission_fixture();
        wire.salt = "!".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: " ",
            expected: &EnrollmentError::DecryptPasswordRequired,
        })?;
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: "pw",
            expected: &EnrollmentError::InvalidCode(crate::EnrollmentCodeError::Encoding(
                crate::Base64Failure::InvalidByte,
            )),
        })?;
        wire.salt = "AA".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: "pw",
            expected: &EnrollmentError::InvalidCode(crate::EnrollmentCodeError::IvLength),
        })?;
        wire.iv = Engine::encode(&URL_SAFE_NO_PAD, [0; 12].as_slice());
        wire.ct = "!".to_owned();
        wire.expect_decryption_error(&EnrollmentDecryptionRejection {
            password: "pw",
            expected: &EnrollmentError::InvalidCode(crate::EnrollmentCodeError::Encoding(
                crate::Base64Failure::InvalidByte,
            )),
        })?;
        Ok(())
    }
}
