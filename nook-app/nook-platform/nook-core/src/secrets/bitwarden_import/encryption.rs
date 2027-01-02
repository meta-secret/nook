#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Password-bound encrypted export admission and authenticated payload decryption.
use super::items::BitwardenItems;
use super::{BitwardenExportAccess, BitwardenImportError, BitwardenImportPlan};
use aes::cipher::{
    BlockModeDecrypt, KeyIvInit,
    block_padding::{self, Pkcs7},
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac, digest};
use kdf::BitwardenKdf;
pub use kdf::UnsupportedBitwardenKdf;
use nook_auth2::{Base64Failure, JsonInputError};
use pbkdf2::{pbkdf2_hmac, sha2::Sha256 as Pbkdf2Sha256};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fmt, str};
use thiserror::Error;
use zeroize::Zeroizing;

/// Safe failures from checking a password-protected export.
#[derive(Debug, Eq, PartialEq, Error)]
pub enum BitwardenEncryptedExportError {
    #[error("{} is missing.", BitwardenKdfRange::from(.0))]
    MissingArgonField(BitwardenArgonField),
    #[error("{0} must be between {limits}.", limits = BitwardenKdfLimits::from(.0))]
    OutsideKdfRange(BitwardenKdfRange),
    #[error("{} is too large.", BitwardenKdfRange::ArgonMemory)]
    ArgonMemoryOverflow,
    #[error("invalid Argon2 settings: {0}")]
    InvalidArgonSettings(#[source] argon2::Error),
    #[error("{0}")]
    UnsupportedKdf(#[from] UnsupportedBitwardenKdf),
    #[error("Argon2 failed: {0}")]
    ArgonDerivation(#[source] argon2::Error),
    #[error("encrypted data must use Bitwarden type 2.")]
    UnsupportedEncryptionType,
    #[error("encrypted data has an invalid IV.")]
    InvalidIv(#[source] EncryptedPartError),
    #[error("encrypted data has invalid ciphertext.")]
    InvalidCiphertext(#[source] EncryptedPartError),
    #[error("encrypted data has an invalid MAC.")]
    InvalidMac(#[source] EncryptedPartError),
    #[error("encrypted data has too many fields.")]
    ExtraFields,
}

#[derive(Debug, Eq, PartialEq, Error)]
pub enum EncryptedPartError {
    #[error("missing component")]
    Missing,
    #[error("invalid component length")]
    Length,
    #[error("invalid component encoding")]
    Encoding(#[from] Base64Failure),
}

#[derive(Debug, Error)]
pub enum BitwardenKeyDerivationError {
    #[error("derived key has the wrong length.")]
    InvalidDerivedKeyLength(#[from] hkdf::InvalidPrkLength),
    #[error("could not derive the encryption key.")]
    EncryptionKeyDerivation(#[source] hkdf::InvalidLength),
    #[error("could not derive the authentication key.")]
    AuthenticationKeyDerivation(#[source] hkdf::InvalidLength),
    #[error("authentication key has the wrong length.")]
    InvalidAuthenticationKeyLength(#[from] digest::InvalidLength),
}

#[derive(Debug, Error)]
pub enum BitwardenPasswordError {
    #[error("export authentication failed")]
    Authentication(#[from] digest::MacError),
    #[error("invalid authenticated export padding")]
    Padding(#[from] block_padding::Error),
    #[error("invalid authenticated export text")]
    Text(#[from] str::Utf8Error),
    #[error("invalid authenticated export payload")]
    Payload(#[source] Box<BitwardenImportError>),
}

// Raw Argon2-only declarations are admitted after export restriction and password checks.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BitwardenArgonParameter {
    Declared(u32),
    NotExported(()),
}
impl Default for BitwardenArgonParameter {
    fn default() -> Self {
        Self::NotExported(())
    }
}

/// Settings required only for an Argon2 export.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BitwardenArgonField {
    Memory,
    Parallelism,
}

impl BitwardenArgonField {
    fn validate(self, export: &EncryptedBitwardenExport) -> Result<u32, BitwardenImportError> {
        let parameter = match self {
            Self::Memory => &export.kdf_memory,
            Self::Parallelism => &export.kdf_parallelism,
        };
        match parameter {
            BitwardenArgonParameter::Declared(value) => {
                BitwardenKdfRange::from(&self).validate(*value)
            }
            BitwardenArgonParameter::NotExported(()) => {
                Err(BitwardenEncryptedExportError::MissingArgonField(self).into())
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EncryptedBitwardenExport {
    password_protected: bool,
    salt: String,
    kdf_type: BitwardenKdf,
    kdf_iterations: u32,
    #[serde(default)]
    kdf_memory: BitwardenArgonParameter,
    #[serde(default)]
    kdf_parallelism: BitwardenArgonParameter,
    #[serde(rename = "encKeyValidation_DO_NOT_EDIT")]
    enc_key_validation: String,
    data: String,
}

mod kdf {
    use serde::Deserialize;
    use thiserror::Error;

    /// A wire code that the export reader does not support.
    #[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
    #[error("unsupported KDF type {0}.")]
    pub struct UnsupportedBitwardenKdf(u32);

    #[derive(Debug, Clone, Copy, Deserialize)]
    #[serde(from = "u32")]
    pub(super) enum BitwardenKdf {
        Pbkdf2,
        Argon2,
        Unsupported(UnsupportedBitwardenKdf),
    }

    impl From<u32> for BitwardenKdf {
        fn from(code: u32) -> Self {
            match code {
                0 => Self::Pbkdf2,
                1 => Self::Argon2,
                other => Self::Unsupported(UnsupportedBitwardenKdf(other)),
            }
        }
    }
}

enum CheckedBitwardenKdf {
    Pbkdf2(u32),
    Argon2(Params),
}

struct BitwardenEncryptionKey {
    encryption: Zeroizing<[u8; 32]>,
    authentication: Zeroizing<[u8; 32]>,
}

struct EncStringParts {
    iv: [u8; 16],
    ciphertext: Zeroizing<Vec<u8>>,
    mac: [u8; 32],
}

impl TryFrom<&str> for EncryptedBitwardenExport {
    type Error = BitwardenImportError;

    fn try_from(json: &str) -> Result<Self, Self::Error> {
        serde_json::from_str(json).map_err(|error| {
            // Metadata type errors can quote imported values. This public refusal
            // must remain source-free, including in debug diagnostics.
            if error.is_data() {
                BitwardenImportError::InvalidMetadata
            } else {
                BitwardenImportError::MalformedMetadata(JsonInputError::from(error))
            }
        })
    }
}

impl EncryptedBitwardenExport {
    pub(super) fn check(
        self,
        password: BitwardenExportAccess<'_>,
    ) -> Result<CheckedBitwardenDecryption, BitwardenImportError> {
        if !self.password_protected {
            return Err(BitwardenImportError::AccountRestrictedExport);
        }
        let password = match password {
            BitwardenExportAccess::PasswordProvided(password) if !password.is_empty() => password,
            BitwardenExportAccess::PasswordProvided(_) | BitwardenExportAccess::WithoutPassword => {
                return Err(BitwardenImportError::PasswordRequired);
            }
        };
        let key = self.derive_key(password)?;
        key.decrypt(&self.enc_key_validation)?;
        Ok(CheckedBitwardenDecryption { export: self, key })
    }
}
impl TryFrom<&EncryptedBitwardenExport> for CheckedBitwardenKdf {
    type Error = BitwardenImportError;
    fn try_from(export: &EncryptedBitwardenExport) -> Result<Self, Self::Error> {
        match export.kdf_type {
            BitwardenKdf::Pbkdf2 => {
                let iterations =
                    BitwardenKdfRange::Pbkdf2Iterations.validate(export.kdf_iterations)?;
                Ok(Self::Pbkdf2(iterations))
            }
            BitwardenKdf::Argon2 => {
                let memory_mib = BitwardenArgonField::Memory.validate(export)?;
                let iterations =
                    BitwardenKdfRange::ArgonIterations.validate(export.kdf_iterations)?;
                let parallelism = BitwardenArgonField::Parallelism.validate(export)?;
                let memory_cost_kib = memory_mib
                    .checked_mul(1_024)
                    .ok_or(BitwardenEncryptedExportError::ArgonMemoryOverflow)?;
                let params = Params::new(memory_cost_kib, iterations, parallelism, Some(32))
                    .map_err(BitwardenEncryptedExportError::InvalidArgonSettings)?;
                Ok(Self::Argon2(params))
            }
            BitwardenKdf::Unsupported(other) => {
                Err(BitwardenEncryptedExportError::UnsupportedKdf(other).into())
            }
        }
    }
}
impl EncryptedBitwardenExport {
    fn derive_key(&self, password: &str) -> Result<BitwardenEncryptionKey, BitwardenImportError> {
        let mut derived = Zeroizing::new([0_u8; 32]);
        match CheckedBitwardenKdf::try_from(self)? {
            CheckedBitwardenKdf::Pbkdf2(iterations) => {
                pbkdf2_hmac::<Pbkdf2Sha256>(
                    password.as_bytes(),
                    self.salt.as_bytes(),
                    iterations,
                    derived.as_mut(),
                );
            }
            CheckedBitwardenKdf::Argon2(params) => {
                let salt_hash = Sha256::digest(self.salt.as_bytes());
                Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                    .hash_password_into(password.as_bytes(), &salt_hash, derived.as_mut())
                    .map_err(BitwardenEncryptedExportError::ArgonDerivation)?;
            }
        }

        let hkdf = Hkdf::<Sha256>::from_prk(derived.as_ref())
            .map_err(BitwardenKeyDerivationError::from)?;
        let mut encryption = Zeroizing::new([0_u8; 32]);
        let mut authentication = Zeroizing::new([0_u8; 32]);
        hkdf.expand(b"enc", encryption.as_mut())
            .map_err(BitwardenKeyDerivationError::EncryptionKeyDerivation)?;
        hkdf.expand(b"mac", authentication.as_mut())
            .map_err(BitwardenKeyDerivationError::AuthenticationKeyDerivation)?;
        Ok(BitwardenEncryptionKey {
            encryption,
            authentication,
        })
    }
}

/// Validation of one export never authorizes a substituted payload or key.
/// ```compile_fail,E0603
/// use nook_core::bitwarden_import::encryption::CheckedBitwardenDecryption;
/// ```
pub(super) struct CheckedBitwardenDecryption {
    export: EncryptedBitwardenExport,
    key: BitwardenEncryptionKey,
}
impl CheckedBitwardenDecryption {
    pub(super) fn plan(self) -> Result<BitwardenImportPlan, BitwardenImportError> {
        let decrypted = self.key.decrypt(&self.export.data)?;
        let items = BitwardenItems::try_from(decrypted.as_str())
            .map_err(|error| BitwardenPasswordError::Payload(Box::new(error)))?;
        Ok(items.plan())
    }
}

/// The bounded KDF setting named in encrypted export diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::Display)]
pub enum BitwardenKdfRange {
    #[strum(serialize = "PBKDF2 iterations")]
    Pbkdf2Iterations,
    #[strum(serialize = "Argon2 memory")]
    ArgonMemory,
    #[strum(serialize = "Argon2 iterations")]
    ArgonIterations,
    #[strum(serialize = "Argon2 parallelism")]
    ArgonParallelism,
}

impl From<&BitwardenArgonField> for BitwardenKdfRange {
    fn from(field: &BitwardenArgonField) -> Self {
        match field {
            BitwardenArgonField::Memory => Self::ArgonMemory,
            BitwardenArgonField::Parallelism => Self::ArgonParallelism,
        }
    }
}

struct BitwardenKdfLimits {
    minimum: u32,
    maximum: u32,
}

impl fmt::Display for BitwardenKdfLimits {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} and {}", self.minimum, self.maximum)
    }
}

impl From<&BitwardenKdfRange> for BitwardenKdfLimits {
    fn from(range: &BitwardenKdfRange) -> Self {
        match range {
            BitwardenKdfRange::Pbkdf2Iterations => Self {
                minimum: 5_000,
                maximum: 10_000_000,
            },
            BitwardenKdfRange::ArgonMemory => Self {
                minimum: 16,
                maximum: 1_024,
            },
            BitwardenKdfRange::ArgonIterations => Self {
                minimum: 2,
                maximum: 20,
            },
            BitwardenKdfRange::ArgonParallelism => Self {
                minimum: 1,
                maximum: 16,
            },
        }
    }
}
impl BitwardenKdfRange {
    fn validate(self, value: u32) -> Result<u32, BitwardenImportError> {
        let BitwardenKdfLimits { minimum, maximum } = BitwardenKdfLimits::from(&self);
        match value {
            admitted if (minimum..=maximum).contains(&admitted) => Ok(admitted),
            _ => Err(BitwardenEncryptedExportError::OutsideKdfRange(self).into()),
        }
    }
}
impl EncStringParts {
    fn decode(encoded: &str) -> Result<EncStringParts, BitwardenImportError> {
        let payload = encoded
            .strip_prefix("2.")
            .ok_or(BitwardenEncryptedExportError::UnsupportedEncryptionType)?;
        let mut parts = payload.split('|');
        let mut decode_part = || {
            let part = parts.next().ok_or(EncryptedPartError::Missing)?;
            let decoded = BASE64.decode(part).map_err(Base64Failure::from)?;
            Ok::<_, EncryptedPartError>(decoded)
        };
        // A failed Vec-to-array conversion returns the decoded input itself.
        // Retain only the failing field and the length violation.
        let Ok(iv) = decode_part()
            .map_err(BitwardenEncryptedExportError::InvalidIv)?
            .try_into()
        else {
            return Err(
                BitwardenEncryptedExportError::InvalidIv(EncryptedPartError::Length).into(),
            );
        };
        let ciphertext = Zeroizing::new(
            decode_part().map_err(BitwardenEncryptedExportError::InvalidCiphertext)?,
        );
        if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
            return Err(BitwardenEncryptedExportError::InvalidCiphertext(
                EncryptedPartError::Length,
            )
            .into());
        }
        let Ok(mac) = decode_part()
            .map_err(BitwardenEncryptedExportError::InvalidMac)?
            .try_into()
        else {
            return Err(
                BitwardenEncryptedExportError::InvalidMac(EncryptedPartError::Length).into(),
            );
        };
        if parts.next().is_some() {
            return Err(BitwardenEncryptedExportError::ExtraFields.into());
        }
        Ok(EncStringParts {
            iv,
            ciphertext,
            mac,
        })
    }
}
impl BitwardenEncryptionKey {
    fn decrypt(&self, encoded: &str) -> Result<Zeroizing<String>, BitwardenImportError> {
        let EncStringParts {
            iv,
            mut ciphertext,
            mac,
        } = EncStringParts::decode(encoded)?;
        let mut verifier = Hmac::<Sha256>::new_from_slice(self.authentication.as_ref())
            .map_err(BitwardenKeyDerivationError::from)?;
        verifier.update(&iv);
        verifier.update(ciphertext.as_ref());
        verifier
            .verify_slice(&mac)
            .map_err(BitwardenPasswordError::from)?;

        let plaintext =
            cbc::Decryptor::<aes::Aes256>::new((&*self.encryption).into(), (&iv).into())
                .decrypt_padded::<Pkcs7>(ciphertext.as_mut())
                .map_err(BitwardenPasswordError::from)?;
        let plaintext = str::from_utf8(plaintext).map_err(BitwardenPasswordError::from)?;
        Ok(Zeroizing::new(plaintext.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Base64Failure, EncryptedPartError};
    use super::{
        BitwardenArgonField, BitwardenArgonParameter, BitwardenEncryptedExportError,
        BitwardenExportAccess, BitwardenImportError, BitwardenKdfRange, EncStringParts,
        EncryptedBitwardenExport,
    };
    use base64::{DecodeError, Engine};

    impl EncryptedBitwardenExport {
        fn fixture() -> anyhow::Result<Self> {
            Ok(serde_json::from_str(include_str!(
                "../fixtures/bitwarden_encrypted_pbkdf2.json"
            ))?)
        }
    }

    #[test]
    fn admitted_validation_does_not_bypass_payload_authentication() -> anyhow::Result<()> {
        let mut export = EncryptedBitwardenExport::fixture()?;
        let mut parts = EncStringParts::decode(&export.data)?;
        parts.mac[0] ^= 1;
        export.data = format!(
            "2.{}|{}|{}",
            Engine::encode(&super::BASE64, parts.iv),
            Engine::encode(&super::BASE64, parts.ciphertext.as_slice()),
            Engine::encode(&super::BASE64, parts.mac)
        );
        let checked = export.check(BitwardenExportAccess::PasswordProvided(
            "correct horse battery staple",
        ))?;
        assert!(matches!(
            checked.plan(),
            Err(BitwardenImportError::InvalidPassword(_))
        ));
        Ok(())
    }

    #[test]
    fn malformed_validation_precedes_malformed_payload() -> anyhow::Result<()> {
        let mut export = EncryptedBitwardenExport::fixture()?;
        export.enc_key_validation = "1.invalid".to_owned();
        export.data = "2.invalid".to_owned();
        match export.check(BitwardenExportAccess::PasswordProvided(
            "correct horse battery staple",
        )) {
            Err(BitwardenImportError::InvalidEncryptedExport(reason)) => {
                assert_eq!(
                    reason,
                    BitwardenEncryptedExportError::UnsupportedEncryptionType
                );
                assert_eq!(
                    reason.to_string(),
                    "encrypted data must use Bitwarden type 2."
                );
            }
            _ => anyhow::bail!("validation must reject before payload decoding"),
        }
        Ok(())
    }

    #[test]
    fn encoding_rejects_each_malformed_component_in_order() {
        for (encoded, expected, diagnostic) in [
            (
                "1.invalid",
                BitwardenEncryptedExportError::UnsupportedEncryptionType,
                "encrypted data must use Bitwarden type 2.",
            ),
            (
                "2.invalid",
                BitwardenEncryptedExportError::InvalidIv(EncryptedPartError::Encoding(
                    Base64Failure::from(DecodeError::InvalidPadding),
                )),
                "encrypted data has an invalid IV.",
            ),
            (
                "2.AAAAAAAAAAAAAAAAAAAAAA==|",
                BitwardenEncryptedExportError::InvalidCiphertext(EncryptedPartError::Length),
                "encrypted data has invalid ciphertext.",
            ),
            (
                "2.AAAAAAAAAAAAAAAAAAAAAA==|AAAAAAAAAAAAAAAAAAAAAA==|",
                BitwardenEncryptedExportError::InvalidMac(EncryptedPartError::Length),
                "encrypted data has an invalid MAC.",
            ),
            (
                "2.AAAAAAAAAAAAAAAAAAAAAA==|AAAAAAAAAAAAAAAAAAAAAA==|AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=|extra",
                BitwardenEncryptedExportError::ExtraFields,
                "encrypted data has too many fields.",
            ),
        ] {
            match EncStringParts::decode(encoded) {
                Err(BitwardenImportError::InvalidEncryptedExport(reason)) => {
                    assert_eq!(reason, expected);
                    assert_eq!(reason.to_string(), diagnostic);
                }
                _ => panic!("invalid encoding must retain its specific error"),
            }
        }
    }

    struct KdfRangeCase {
        range: BitwardenKdfRange,
        diagnostic: &'static str,
        minimum: u32,
        maximum: u32,
    }
    impl KdfRangeCase {
        fn check(self) -> anyhow::Result<()> {
            let Self {
                range,
                diagnostic,
                minimum,
                maximum,
            } = self;
            assert_eq!(range.validate(minimum)?, minimum);
            assert_eq!(range.validate(maximum)?, maximum);
            for value in [minimum - 1, maximum + 1] {
                let Err(BitwardenImportError::InvalidEncryptedExport(reason)) =
                    range.validate(value)
                else {
                    anyhow::bail!("outside KDF range must reject");
                };
                assert_eq!(
                    reason,
                    BitwardenEncryptedExportError::OutsideKdfRange(range)
                );
                assert_eq!(reason.to_string(), diagnostic);
            }
            Ok(())
        }
    }
    #[test]
    fn kdf_ranges_admit_endpoints_and_reject_outside_values() -> anyhow::Result<()> {
        for case in [
            KdfRangeCase {
                range: BitwardenKdfRange::Pbkdf2Iterations,
                diagnostic: "PBKDF2 iterations must be between 5000 and 10000000.",
                minimum: 5_000,
                maximum: 10_000_000,
            },
            KdfRangeCase {
                range: BitwardenKdfRange::ArgonMemory,
                diagnostic: "Argon2 memory must be between 16 and 1024.",
                minimum: 16,
                maximum: 1_024,
            },
            KdfRangeCase {
                range: BitwardenKdfRange::ArgonIterations,
                diagnostic: "Argon2 iterations must be between 2 and 20.",
                minimum: 2,
                maximum: 20,
            },
            KdfRangeCase {
                range: BitwardenKdfRange::ArgonParallelism,
                diagnostic: "Argon2 parallelism must be between 1 and 16.",
                minimum: 1,
                maximum: 16,
            },
        ] {
            case.check()?;
        }
        Ok(())
    }

    #[test]
    fn argon_metadata_errors_keep_memory_then_iterations_then_parallelism_order()
    -> anyhow::Result<()> {
        for (memory, iterations, parallelism, expected, diagnostic) in [
            (
                BitwardenArgonParameter::NotExported(()),
                0,
                BitwardenArgonParameter::NotExported(()),
                BitwardenEncryptedExportError::MissingArgonField(BitwardenArgonField::Memory),
                "Argon2 memory is missing.",
            ),
            (
                BitwardenArgonParameter::Declared(16),
                0,
                BitwardenArgonParameter::NotExported(()),
                BitwardenEncryptedExportError::OutsideKdfRange(BitwardenKdfRange::ArgonIterations),
                "Argon2 iterations must be between 2 and 20.",
            ),
            (
                BitwardenArgonParameter::Declared(16),
                2,
                BitwardenArgonParameter::NotExported(()),
                BitwardenEncryptedExportError::MissingArgonField(BitwardenArgonField::Parallelism),
                "Argon2 parallelism is missing.",
            ),
        ] {
            let mut export = EncryptedBitwardenExport::fixture()?;
            export.kdf_type = super::BitwardenKdf::Argon2;
            export.kdf_memory = memory;
            export.kdf_iterations = iterations;
            export.kdf_parallelism = parallelism;
            match export.check(BitwardenExportAccess::PasswordProvided("password")) {
                Err(BitwardenImportError::InvalidEncryptedExport(reason)) => {
                    assert_eq!(reason, expected);
                    assert_eq!(reason.to_string(), diagnostic);
                }
                _ => anyhow::bail!("invalid KDF metadata must reject"),
            }
        }
        Ok(())
    }
    #[test]
    fn derives_bitwarden_argon2id_export_key() -> anyhow::Result<()> {
        // Expected values come from Bitwarden SDK's Argon2id KDF vector, then
        // its documented HKDF "enc" / "mac" expansion.
        let export = EncryptedBitwardenExport {
            password_protected: true,
            salt: "test_key".to_owned(),
            kdf_type: super::BitwardenKdf::Argon2,
            kdf_iterations: 4,
            kdf_memory: BitwardenArgonParameter::Declared(32),
            kdf_parallelism: BitwardenArgonParameter::Declared(2),
            enc_key_validation: String::new(),
            data: String::new(),
        };
        let key = export.derive_key("67t9b5g67$%Dh89n")?;
        assert_eq!(
            *key.encryption,
            [
                236, 253, 166, 121, 207, 124, 98, 149, 42, 141, 97, 226, 207, 71, 173, 60, 10, 0,
                184, 255, 252, 87, 62, 32, 188, 166, 173, 223, 146, 159, 222, 219,
            ]
        );
        assert_eq!(
            *key.authentication,
            [
                214, 144, 76, 173, 225, 106, 132, 131, 173, 56, 134, 241, 223, 227, 165, 161, 146,
                37, 111, 206, 155, 24, 224, 151, 134, 189, 202, 0, 27, 149, 131, 21,
            ]
        );
        Ok(())
    }
}
