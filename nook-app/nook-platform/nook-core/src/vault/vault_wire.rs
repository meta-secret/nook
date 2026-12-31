//! Typed wire strings for vault storage and auth/key-access exports.

use crate::vault_sync::ProjectionMatch;
use crate::{SecretValue, VaultFormat, VaultFormatDocument, VaultSyncBlob, VaultSyncError};

use std::{fmt, mem};

use crate::errors;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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

impl<'a> From<&'a StoredVaultYaml> for VaultFormatDocument<'a> {
    fn from(StoredVaultYaml(yaml): &'a StoredVaultYaml) -> Self {
        Self::from(String::as_str(yaml))
    }
}

impl TryFrom<String> for VaultSyncBlob {
    type Error = VaultSyncError;

    fn try_from(input: String) -> Result<Self, Self::Error> {
        // StoredVaultYaml is the wire representation, not proof of admission.
        Self::try_from(StoredVaultYaml(input))
    }
}

impl StoredVaultYaml {
    pub(crate) fn compare_trimmed(&self, other: &Self) -> ProjectionMatch {
        let Self(stored) = self;
        let Self(proposed) = other;
        match stored.trim() {
            current if current == proposed.trim() => ProjectionMatch::Identical,
            _ => ProjectionMatch::Changed,
        }
    }

    pub(crate) fn hash_trimmed(&self, state: &mut Sha256) {
        let Self(stored) = self;
        state.update(stored.trim().as_bytes());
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

impl SecretPayloadYaml {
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
        VaultFormatDocument::from(raw).detect()?;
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
    use crate::test_support::SampleVault;
    use crate::{
        GuardedVaultWrite, MemoryVaultStore, RemoteVaultStore, RevisionGuardedWrite, StoreRevision,
        VaultNameRef, VaultRecordSet, VaultVersionWrite,
    };

    impl StoredVaultYaml {
        /// Model a transport that omits the writer's final line terminator.
        fn omit_final_newline(mut self) -> Result<VaultSyncBlob, VaultSyncError> {
            let Self(encoded) = &mut self;
            assert_eq!(encoded.pop(), Some('\n'));
            VaultSyncBlob::try_from(self)
        }
    }

    #[test]
    fn trimmed_retry_precedes_stale_rejection_and_preserves_original_bytes() -> anyhow::Result<()> {
        let yaml = VaultRecordSet::serialize_yaml_with_name(
            &[],
            SampleVault::STORE,
            VaultNameRef::Named("Shared"),
            VaultVersionWrite::Version(2.into()),
        )?;
        let original = VaultSyncBlob::try_from(yaml.clone())?;
        let retry = yaml.omit_final_newline()?;
        assert_ne!(original, retry);
        assert_eq!(original.content_hash(), retry.content_hash());
        let remote = RemoteVaultStore::from(MemoryVaultStore {
            blob: original.into(),
            revision: StoreRevision::Version("rev-2".into()),
        });
        let proposal = RevisionGuardedWrite {
            content: retry,
            expected_revision: StoreRevision::Version("rev-1".into()),
        };
        let GuardedVaultWrite::AlreadyPresent(existing) = remote
            .clone()
            .write_if_revision_matches_or_same_content(proposal)?
        else {
            anyhow::bail!("the provider already contains this projection");
        };
        assert_eq!(RemoteVaultStore::from(existing), remote);
        Ok(())
    }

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
