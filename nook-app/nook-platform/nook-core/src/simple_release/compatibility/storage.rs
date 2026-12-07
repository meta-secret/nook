//! Independent evidence for the local vault snapshot layout and protected keyring envelope.
use super::{SimpleKeyringHeader, SimpleLocalContents};
use crate::{LOCAL_IDENTITY_KEYRING_VERSION, LocalIdentityKeyring, VaultGenerationFormat};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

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
        envelope_version: u32,
    },
    Unsupported {
        envelope_version: u32,
    },
    Unversioned,
    Absent,
    Unknown,
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct SimpleKeyringSchema {
    version: String,
    envelope_version: u32,
}

impl SimpleKeyringSchema {
    #[must_use]
    pub fn compiled() -> Self {
        Self {
            version: LocalIdentityKeyring::SCHEMA_SEMVER.to_string(),
            envelope_version: LOCAL_IDENTITY_KEYRING_VERSION,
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
                envelope_version: 1,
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
