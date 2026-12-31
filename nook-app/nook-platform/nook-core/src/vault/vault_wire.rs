//! Typed wire strings for vault storage and auth/key-access exports.

use crate::{SecretValue, VaultContent, VaultFormat, VaultFormatDocument, VaultProjectionCache};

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

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, derive_more::From,
)]
#[serde(from = "String")]
pub struct StoredVaultYaml(String);

impl<'a> From<&'a StoredVaultYaml> for VaultFormatDocument<'a> {
    fn from(StoredVaultYaml(yaml): &'a StoredVaultYaml) -> Self {
        Self::from(String::as_str(yaml))
    }
}

impl<'a> From<&'a StoredVaultYaml> for VaultContent<'a> {
    fn from(StoredVaultYaml(yaml): &'a StoredVaultYaml) -> Self {
        Self::from(String::as_str(yaml))
    }
}

impl<'a> From<&'a StoredVaultYaml> for VaultProjectionCache<'a> {
    fn from(StoredVaultYaml(yaml): &'a StoredVaultYaml) -> Self {
        Self::from(String::as_str(yaml))
    }
}

impl StoredVaultYaml {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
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

#[derive(
    Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, derive_more::From,
)]
#[serde(from = "String")]
pub struct SecretPayloadYaml(String);

impl SecretPayloadYaml {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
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

impl<'a> From<&'a StoredVaultBlob> for VaultFormatDocument<'a> {
    fn from(blob: &'a StoredVaultBlob) -> Self {
        match blob {
            StoredVaultBlob::Yaml(yaml) => Self::from(yaml),
        }
    }
}

impl StoredVaultBlob {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Yaml(blob) => blob.as_str(),
        }
    }
}

impl From<&StoredVaultBlob> for VaultFormat {
    fn from(blob: &StoredVaultBlob) -> Self {
        match blob {
            StoredVaultBlob::Yaml(_) => Self::Yaml,
        }
    }
}

impl TryFrom<&str> for StoredVaultBlob {
    type Error = errors::DatabaseError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        VaultFormatDocument::from(raw).detect()?;
        Ok(Self::Yaml(StoredVaultYaml::from(raw.to_owned())))
    }
}

impl SecretPayloadYaml {
    pub fn parse(secret_type: crate::SecretType, raw: &str) -> errors::SecretPayloadResult<Self> {
        SecretValue::from_yaml_str(secret_type, raw)?;
        Ok(Self::from(raw.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_formatting_redacts_the_yaml_without_changing_serialization() -> anyhow::Result<()> {
        let marker = "private-payload";
        let payload = SecretPayloadYaml::from(marker.to_owned());
        assert!(!format!("{payload} {payload:?}").contains(marker));
        let unchanged = payload.as_str() == marker
            && serde_json::to_string(&payload)? == serde_json::to_string(marker)?;
        assert!(unchanged);
        Ok(())
    }
}
