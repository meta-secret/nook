//! Independent evidence for the local vault snapshot layout and protected keyring envelope.
use crate::{
    LOCAL_KEY_STORE_VERSION, LocalKeyStore, VaultGenerationFormat, VaultGenerationMigrationError,
    VaultGenerationValue,
};
use nook_app_common::{ObjectVersion, Versioned};
use nook_auth2::LocalKeyStoreV2;
use semver::Version;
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
    PasskeyV1,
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

impl SimpleLocalMigration {
    /// Apply the same index rule as admission without exposing provider or event IDs.
    #[must_use]
    pub fn outbox_index(index: &VaultGenerationValue) -> Self {
        use VaultGenerationMigrationError as Error;
        match index.validate_outbox_index() {
            Ok(()) => Self::NoKnownBlocker,
            Err(Error::PendingOutbox) => Self::Blocked,
            Err(
                Error::InvalidRecord
                | Error::DuplicateKey
                | Error::InvalidPath
                | Error::MissingStore
                | Error::ImageMismatch,
            ) => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct SimpleLocalGeneration {
    #[serde(rename = "identityEvidence")]
    pub keyring_evidence: SimpleKeyringEvidence,
    pub migration: SimpleLocalMigration,
    pub format: VaultGenerationFormat,
    pub state: SimpleLocalState,
    pub contents: SimpleLocalContents,
    pub keyring: SimpleKeyringHeader,
}

/// Numeric revision reported for a protected local keyring envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct KeyringEnvelopeVersion(ObjectVersion);

impl KeyringEnvelopeVersion {
    const V1: Self = Self(ObjectVersion::new(1));
    pub(super) const V2: Self = Self(LocalKeyStoreV2::VERSION);
}

impl From<KeyringEnvelopeVersion> for SimpleKeyringHeader {
    fn from(version: KeyringEnvelopeVersion) -> Self {
        match version {
            KeyringEnvelopeVersion::V2 => Self::V2,
            older if older.0 < KeyringEnvelopeVersion::V2.0 => Self::Unknown,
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
pub enum SimpleKeyringEvidence {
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
            version: LocalKeyStore::SCHEMA_SEMVER.to_string(),
            envelope_version: LOCAL_KEY_STORE_VERSION.into(),
        }
    }
}

impl SimpleLocalContents {
    pub(super) fn vault_storage(self, format: VaultGenerationFormat) -> SimpleVaultStorage {
        match self {
            SimpleLocalContents::Vault | SimpleLocalContents::VaultAndKeyring => {
                SimpleVaultStorage::Observed {
                    version: Version::from(format).to_string(),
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
    pub(super) fn check_reader(
        self,
        source: VaultGenerationFormat,
        reader: &super::SimpleReleaseCapabilities,
    ) -> Result<(), super::SimpleCompatibilityStatus> {
        use super::{HeaderProfile, SimpleCompatibilityStatus as Status};
        match (self, reader.reader_profile) {
            (Self::V2, HeaderProfile::BrowserKeyringV2) => Ok(()),
            (Self::PasskeyV1, HeaderProfile::BrowserKeyringV1)
                if source == VaultGenerationFormat::Baseline && reader.direct == source =>
            {
                Ok(())
            }
            (Self::PasskeyV1, HeaderProfile::BrowserKeyringV2)
                if source == VaultGenerationFormat::Baseline
                    && reader.direct == VaultGenerationFormat::Isolated =>
            {
                Ok(())
            }
            (Self::Absent | Self::Unknown, _) => Err(Status::Unknown),
            (Self::V2 | Self::PasskeyV1 | Self::Other(_), _) => Err(Status::Incompatible),
        }
    }

    pub(super) fn storage(self, keyring: SimpleKeyringEvidence) -> SimpleKeyringStorage {
        match self {
            SimpleKeyringHeader::PasskeyV1 => SimpleKeyringStorage::Observed {
                version: semver::Version::new(1, 0, 0).to_string(),
                envelope_version: KeyringEnvelopeVersion::V1,
            },
            SimpleKeyringHeader::V2 => SimpleKeyringStorage::Observed {
                version: LocalKeyStoreV2::SCHEMA_SEMVER.to_string(),
                envelope_version: KeyringEnvelopeVersion::V2,
            },
            SimpleKeyringHeader::Other(envelope_version) => {
                SimpleKeyringStorage::Unsupported { envelope_version }
            }
            SimpleKeyringHeader::Unknown => SimpleKeyringStorage::Unknown,
            SimpleKeyringHeader::Absent => match keyring {
                SimpleKeyringEvidence::ControlLog => SimpleKeyringStorage::Unversioned,
                SimpleKeyringEvidence::Absent => SimpleKeyringStorage::Absent,
                SimpleKeyringEvidence::Directory | SimpleKeyringEvidence::Unchecked => {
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
    fn only_well_formed_empty_outbox_indices_leave_migration_available() -> serde_json::Result<()> {
        use SimpleLocalMigration::{Blocked, NoKnownBlocker, Unknown};
        let empty = serde_json::to_string(&Vec::<String>::new())?;
        let pending = serde_json::to_string(&["event"])?;
        for (index, expected) in [
            (VaultGenerationValue::Text(empty), NoKnownBlocker),
            (VaultGenerationValue::Text(pending), Blocked),
            (VaultGenerationValue::Text("malformed".into()), Unknown),
            (VaultGenerationValue::TextList(Vec::new()), Unknown),
        ] {
            assert_eq!(SimpleLocalMigration::outbox_index(&index), expected);
        }
        Ok(())
    }

    #[test]
    fn passkey_v1_requires_a_compatible_reader_and_an_unused_destination() {
        use super::super::{HeaderProfile, SimpleCompatibilityStatus as Status};
        use std::collections::BTreeMap;
        let source = SimpleLocalGeneration {
            format: VaultGenerationFormat::Baseline,
            state: SimpleLocalState::Active,
            contents: SimpleLocalContents::VaultAndKeyring,
            keyring: SimpleKeyringHeader::PasskeyV1,
            keyring_evidence: SimpleKeyringEvidence::Unchecked,
            migration: SimpleLocalMigration::NoKnownBlocker,
        };
        let target = SimpleLocalGeneration {
            format: VaultGenerationFormat::Isolated,
            state: SimpleLocalState::Missing,
            contents: SimpleLocalContents::None,
            keyring: SimpleKeyringHeader::Absent,
            ..source
        };
        let copies = [(VaultGenerationFormat::Isolated, target)].into();
        let original =
            HeaderProfile::BrowserKeyringV1.capabilities(VaultGenerationFormat::Baseline);
        let current = HeaderProfile::BrowserKeyringV2.capabilities(VaultGenerationFormat::Baseline);
        let upgrade = HeaderProfile::BrowserKeyringV2.capabilities(VaultGenerationFormat::Isolated);
        assert_eq!(source.classify(Some(&original), &copies), Status::Direct);
        assert_eq!(
            source.classify(Some(&current), &copies),
            Status::Incompatible
        );
        assert_eq!(source.classify(Some(&upgrade), &copies), Status::Migration);
        assert_eq!(
            source.classify(Some(&upgrade), &BTreeMap::new()),
            Status::Unknown
        );
    }

    #[test]
    fn version_observations_distinguish_current_retired_and_future_envelopes() {
        let current = SimpleKeyringSchema::compiled();
        assert_eq!(current.envelope_version, KeyringEnvelopeVersion::V2);
        assert_eq!(current.version, "2.0.0");
        assert_eq!(
            SimpleKeyringHeader::from(current.envelope_version),
            SimpleKeyringHeader::V2
        );
        assert_eq!(
            SimpleKeyringHeader::from(KeyringEnvelopeVersion::from(ObjectVersion::new(1))),
            SimpleKeyringHeader::Unknown
        );
        assert!(serde_json::from_str::<KeyringEnvelopeVersion>("0").is_err());
        let future = KeyringEnvelopeVersion::from(ObjectVersion::new(3));
        assert_eq!(
            SimpleKeyringHeader::from(future),
            SimpleKeyringHeader::Other(future)
        );
    }
}
