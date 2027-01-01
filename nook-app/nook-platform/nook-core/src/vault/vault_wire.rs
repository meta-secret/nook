//! Typed wire strings for vault storage and auth/key-access exports.

use super::vault_format::StoredVaultYamlVersions;
use crate::vault_sync::ProjectionMatch;
use crate::{SecretValue, VaultFormatDocument, VaultSyncBlob, VaultSyncError};

use std::{fmt, mem};

use crate::errors::{self, SecretPayloadError};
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

/// Exact transport bytes. Decoding, record admission and storage protection
/// remain separate operations on the document these bytes describe.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, derive_more::From,
)]
#[serde(transparent)]
pub struct StoredVaultYaml(String);

impl TryFrom<String> for VaultSyncBlob {
    type Error = VaultSyncError;

    fn try_from(input: String) -> Result<Self, Self::Error> {
        // StoredVaultYaml is the wire representation, not proof of admission.
        Self::try_from(StoredVaultYaml(input))
    }
}

impl TryFrom<StoredVaultYamlVersions> for StoredVaultYaml {
    type Error = errors::VaultFormatError;

    fn try_from(projection: StoredVaultYamlVersions) -> Result<Self, Self::Error> {
        serde_yaml::to_string(&projection)
            .map(Self)
            .map_err(errors::VaultFormatError::YamlSerialize)
    }
}

impl StoredVaultYaml {
    /// Replace only the physical row selected by the baseline migration.
    pub(in crate::vault) fn replace_projection(self, row: &mut crate::VaultGenerationValueV1) {
        *row = crate::VaultGenerationValueV1::Text(self.0);
    }
}

impl<'a> From<&'a StoredVaultYaml> for crate::VaultFormatDocument<'a> {
    fn from(StoredVaultYaml(text): &'a StoredVaultYaml) -> Self {
        Self::from(text.as_str())
    }
}

impl<'a> From<&'a StoredVaultYaml> for crate::VaultContent<'a> {
    fn from(StoredVaultYaml(text): &'a StoredVaultYaml) -> Self {
        Self::from(text.as_str())
    }
}

impl<'a> From<&'a StoredVaultYaml> for crate::VaultProjectionCache<'a> {
    fn from(StoredVaultYaml(text): &'a StoredVaultYaml) -> Self {
        Self::from(text.as_str())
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

impl TryFrom<&SecretValue> for SecretPayloadYaml {
    type Error = SecretPayloadError;

    fn try_from(secret: &SecretValue) -> Result<Self, Self::Error> {
        let yaml = match secret {
            SecretValue::Login(value) => serde_yaml::to_string(value),
            SecretValue::ApiKey(value) => serde_yaml::to_string(value),
            SecretValue::SeedPhrase(value) => serde_yaml::to_string(value),
            SecretValue::SecureNote(value) => serde_yaml::to_string(value),
            SecretValue::Passkey(value) => {
                value.validate()?;
                serde_yaml::to_string(value)
            }
            SecretValue::Authenticator(value) => {
                value.validate()?;
                serde_yaml::to_string(value)
            }
            SecretValue::CreditCard(value) => serde_yaml::to_string(value),
            SecretValue::FileAttachment(value) => {
                value.validate()?;
                serde_yaml::to_string(value)
            }
            SecretValue::Person(value) => serde_yaml::to_string(value),
            SecretValue::Address(value) => serde_yaml::to_string(value),
            SecretValue::IdentityDocument(value) => serde_yaml::to_string(value),
            SecretValue::InternationalAccount(value) => serde_yaml::to_string(value),
            SecretValue::DomesticAccount(value) => serde_yaml::to_string(value),
        }
        .map_err(|_| SecretPayloadError::Serialize)?;
        Ok(Self::from(yaml))
    }
}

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
        Ok(crate::StoredRecordPayload::from(ciphertext))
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

impl SecretPayloadYaml {
    pub fn parse(secret_type: crate::SecretType, raw: &str) -> errors::SecretPayloadResult<Self> {
        SecretValue::from_yaml_str(secret_type, raw)?;
        Ok(Self::from(raw.to_owned()))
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
        let payload = SecretPayloadYaml::from(marker.to_owned());
        assert!(!format!("{payload} {payload:?}").contains(marker));
        let unchanged = payload.as_str() == marker
            && serde_json::to_string(&payload)? == serde_json::to_string(marker)?;
        assert!(unchanged);
        Ok(())
    }
}
