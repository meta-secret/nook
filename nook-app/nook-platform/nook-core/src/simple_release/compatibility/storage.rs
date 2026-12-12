//! Independent evidence for the local vault snapshot layout and protected keyring envelope.
use crate::{LOCAL_IDENTITY_KEYRING_VERSION, LocalIdentityKeyring, VaultGenerationFormat};
use nook_app_common::{ObjectVersion, Versioned};
use nook_auth2::{LocalIdentityKeyringV1, LocalIdentityKeyringV2};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleLocalState {
    Missing,
    Empty,
    Active,
    Retained,
    Staged,
    Retired,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleLocalContents {
    Vault,
    Keyring,
    VaultAndKeyring,
    Other,
    None,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleKeyringHeader {
    Absent,
    V1,
    V2,
    Other(KeyringEnvelopeVersion),
    Unknown,
}

/// Only checks for explicit, metadata-visible blockers; normal admission always runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleLocalMigration {
    NoKnownBlocker,
    Blocked,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct SimpleLocalGeneration {
    #[serde(default, rename = "identityEvidence")]
    pub identity_evidence: SimpleIdentityEvidence,
    pub migration: SimpleLocalMigration,
    pub format: VaultGenerationFormat,
    pub state: SimpleLocalState,
    pub contents: SimpleLocalContents,
    pub keyring: SimpleKeyringHeader,
}

/// Persisted integer discriminator on the protected local keyring envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct KeyringEnvelopeVersion(ObjectVersion);

impl KeyringEnvelopeVersion {
    pub(super) const V1: Self = Self(LocalIdentityKeyringV1::VERSION);
    pub(super) const V2: Self = Self(LocalIdentityKeyringV2::VERSION);
}

impl From<KeyringEnvelopeVersion> for SimpleKeyringHeader {
    fn from(version: KeyringEnvelopeVersion) -> Self {
        match version {
            KeyringEnvelopeVersion::V1 => Self::V1,
            KeyringEnvelopeVersion::V2 => Self::V2,
            other => Self::Other(other),
        }
    }
}

impl From<ObjectVersion> for KeyringEnvelopeVersion {
    fn from(version: ObjectVersion) -> Self {
        Self(version)
    }
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SimpleIdentityEvidence {
    /// An older inventory did not probe control records.
    #[default]
    Unchecked,
    Absent,
    Directory,
    ControlLog,
}

#[derive(Debug, Eq, PartialEq, Serialize, Tsify)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SimpleVaultStorage {
    Observed { version: String },
    Absent,
    Unknown,
}

#[derive(Debug, Eq, PartialEq, Serialize, Tsify)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SimpleKeyringStorage {
    Observed {
        version: String,
        envelope_version: KeyringEnvelopeVersion,
    },
    Unsupported {
        envelope_version: KeyringEnvelopeVersion,
    },
    Unversioned,
    Absent,
    Unknown,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleKeyringSchema {
    version: String,
    envelope_version: KeyringEnvelopeVersion,
}

impl SimpleKeyringSchema {
    #[must_use]
    pub fn compiled() -> Self {
        Self {
            version: LocalIdentityKeyring::SCHEMA_SEMVER.to_string(),
            envelope_version: LOCAL_IDENTITY_KEYRING_VERSION.into(),
        }
    }
}

impl SimpleLocalContents {
    pub(super) fn vault_storage(self, format: VaultGenerationFormat) -> SimpleVaultStorage {
        match self {
            SimpleLocalContents::Vault | SimpleLocalContents::VaultAndKeyring => {
                SimpleVaultStorage::Observed {
                    version: format.schema_version().to_string(),
                }
            }
            SimpleLocalContents::Unknown => SimpleVaultStorage::Unknown,
            SimpleLocalContents::Keyring
            | SimpleLocalContents::None
            | SimpleLocalContents::Other => SimpleVaultStorage::Absent,
        }
    }
}

impl SimpleKeyringHeader {
    pub(super) fn storage(self, identity: SimpleIdentityEvidence) -> SimpleKeyringStorage {
        match self {
            SimpleKeyringHeader::V1 => SimpleKeyringStorage::Observed {
                version: LocalIdentityKeyring::V1_SCHEMA_SEMVER.to_string(),
                envelope_version: KeyringEnvelopeVersion::V1,
            },
            SimpleKeyringHeader::V2 => SimpleKeyringStorage::Observed {
                version: LocalIdentityKeyringV2::SCHEMA_SEMVER.to_string(),
                envelope_version: KeyringEnvelopeVersion::V2,
            },
            SimpleKeyringHeader::Other(envelope_version) => {
                SimpleKeyringStorage::Unsupported { envelope_version }
            }
            SimpleKeyringHeader::Unknown => SimpleKeyringStorage::Unknown,
            SimpleKeyringHeader::Absent => match identity {
                SimpleIdentityEvidence::ControlLog => SimpleKeyringStorage::Unversioned,
                SimpleIdentityEvidence::Absent => SimpleKeyringStorage::Absent,
                SimpleIdentityEvidence::Directory | SimpleIdentityEvidence::Unchecked => {
                    SimpleKeyringStorage::Unknown
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_observations_distinguish_both_envelopes_and_unknown_versions() {
        let current = SimpleKeyringSchema::compiled();
        assert_eq!(current.envelope_version, KeyringEnvelopeVersion::V2);
        assert_eq!(current.version, "2.0.0");
        assert_eq!(
            SimpleKeyringHeader::from(current.envelope_version),
            SimpleKeyringHeader::V2
        );
        assert_eq!(
            SimpleKeyringHeader::from(KeyringEnvelopeVersion::V1),
            SimpleKeyringHeader::V1
        );
        assert!(serde_json::from_str::<KeyringEnvelopeVersion>("0").is_err());
        let future = KeyringEnvelopeVersion::from(ObjectVersion::new(3));
        assert_eq!(
            SimpleKeyringHeader::from(future),
            SimpleKeyringHeader::Other(future)
        );
    }
}
