//! Typed wire strings for vault storage and auth/key-access exports.

use crate::{SecretValue, VaultFormat};

use std::{fmt, mem};

use crate::errors;
use serde::{Deserialize, Serialize};

#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "serialization boundary: re-exports the validated digest type owned by nook-auth2"
    )
)]
pub use nook_auth2::{
    AgeArmoredCiphertext, DecryptedPlaintext, DeviceIdentitySecret, DevicePublicKey,
    DeviceSigningPublicKey, IsoTimestamp, MemberLabel, OpaqueCiphertext, Sha256Hex, SigningSeedHex,
    SymmetricKey,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct StoredVaultYaml(String);

impl StoredVaultYaml {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Display for StoredVaultYaml {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for StoredVaultYaml {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(from = "String")]
pub struct SecretPayloadYaml(String);

/// Only the original bytes of a successfully decoded document can be sealed here.
pub(crate) struct AdmittedSecretPayload<'a>(&'a SecretPayloadYaml);

impl AdmittedSecretPayload<'_> {
    pub(crate) fn seal(
        self,
        crypto: &crate::VaultCrypto,
    ) -> Result<AgeArmoredCiphertext, errors::VaultCryptoError> {
        let Self(document) = self;
        document.seal_original(crypto)
    }

    pub(crate) fn encrypt(
        self,
        crypto: &crate::VaultCrypto,
    ) -> errors::SessionResult<crate::StoredRecordPayload> {
        let ciphertext = self.seal(crypto)?;
        Ok(crate::StoredRecordPayload::from_age_armored(ciphertext))
    }
}

/// Normalizing the value for validation must not rewrite the document on disk.
pub(crate) struct DecodedSecretPayload<'a> {
    pub(crate) value: SecretValue,
    pub(crate) original: AdmittedSecretPayload<'a>,
}

impl SecretPayloadYaml {
    fn seal_original(
        &self,
        crypto: &crate::VaultCrypto,
    ) -> Result<AgeArmoredCiphertext, errors::VaultCryptoError> {
        let Self(yaml) = self;
        crypto.encrypt_value(yaml)
    }

    pub(crate) fn require_content(&self) -> errors::ValidationResult<()> {
        let Self(yaml) = self;
        SecretValue::validate_secret_data(yaml)
    }

    pub(crate) fn decode_as(
        &self,
        declared: crate::SecretType,
    ) -> errors::SecretPayloadResult<DecodedSecretPayload<'_>> {
        let Self(yaml) = self;
        Ok(DecodedSecretPayload {
            value: SecretValue::from_yaml_str(declared, yaml)?,
            original: AdmittedSecretPayload(self),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Debug for SecretPayloadYaml {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretPayloadYaml([REDACTED])")
    }
}

impl fmt::Display for SecretPayloadYaml {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, formatter)
    }
}

impl AsRef<str> for SecretPayloadYaml {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl SecretPayloadYaml {
    pub fn zeroize_plaintext(&mut self) {
        use zeroize::Zeroize;
        self.0.zeroize();
    }
}

impl Drop for SecretPayloadYaml {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.0.zeroize();
    }
}

/// On-disk vault blob. Projection caches are YAML only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredVaultBlob {
    Yaml(StoredVaultYaml),
}

impl StoredVaultBlob {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Yaml(blob) => blob.as_str(),
        }
    }

    #[must_use]
    pub fn format(&self) -> crate::VaultFormat {
        match self {
            Self::Yaml(_) => VaultFormat::Yaml,
        }
    }

    pub fn parse_auto(raw: &str) -> errors::DatabaseResult<Self> {
        crate::VaultFormatDocument::new(raw).detect()?;
        Ok(Self::Yaml(StoredVaultYaml::parse(raw)?))
    }
}

impl StoredVaultYaml {
    pub fn parse(raw: &str) -> errors::ValidationResult<Self> {
        Ok(Self(raw.to_owned()))
    }
}

impl SecretPayloadYaml {
    pub fn parse(secret_type: crate::SecretType, raw: &str) -> errors::SecretPayloadResult<Self> {
        SecretValue::from_yaml_str(secret_type, raw)?;
        Ok(Self::from_trusted(raw.to_owned()))
    }
}

impl TryFrom<String> for StoredVaultYaml {
    type Error = errors::ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<String> for SecretPayloadYaml {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_formatting_redacts_the_yaml_without_changing_serialization() -> anyhow::Result<()> {
        let marker = "private-payload";
        let payload = SecretPayloadYaml::from_trusted(marker.to_owned());
        assert!(!format!("{payload} {payload:?}").contains(marker));
        let unchanged = payload.as_str() == marker
            && serde_json::to_string(&payload)? == serde_json::to_string(marker)?;
        assert!(unchanged);
        Ok(())
    }
}
