//! Typed migrations and release-registry identities for persisted structs and enums.

use std::any::{TypeId, type_name};
use std::cmp::Ordering;
use strum::EnumString;
use thiserror::Error;

/// Persistent identity in the format registry, independent of the owning Rust type's name.
#[derive(Clone, Copy, Debug, EnumString, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(test, derive(strum::EnumIter))]
pub enum ObjectId {
    BrowserGenerationState,
    CreationRpId,
    DeviceMode,
    DeviceSigningPublicKey,
    EpochMetadataState,
    EpochVaultName,
    IdentityControlOperation,
    IdentityEvent,
    IdentityMountTarget,
    IdentityProvenance,
    LocalIdentityKeyring,
    MemberDevice,
    RecordTypeDeclaration,
    RecoveryStrength,
    ReplicationType,
    S3KeyPrefix,
    SecretType,
    SentinelConfiguration,
    StoredVaultYaml,
    VaultEvent,
    VaultGenerationFormat,
    VaultGenerationStore,
    VaultGenerationValue,
    VaultMetaRecord,
    VaultName,
    VaultOperation,
    VaultStoreIdentity,
    VaultType,
    WrappedDeviceIdentity,
}

impl ObjectId {
    /// Stable keys in history filenames and references to nested versioned objects.
    #[must_use]
    pub const fn wire_id(self) -> &'static str {
        match self {
            Self::BrowserGenerationState => "browser-generation-state",
            Self::CreationRpId => "creation-rp-id",
            Self::DeviceMode => "device-mode",
            Self::DeviceSigningPublicKey => "device-signing-public-key",
            Self::EpochMetadataState => "epoch-metadata-state",
            Self::EpochVaultName => "epoch-vault-name",
            Self::IdentityControlOperation => "identity-control-operation",
            Self::IdentityEvent => "identity-event",
            Self::IdentityMountTarget => "identity-mount-target",
            Self::IdentityProvenance => "identity-provenance",
            Self::LocalIdentityKeyring => "local-identity-keyring",
            Self::MemberDevice => "member-device",
            Self::RecordTypeDeclaration => "record-type-declaration",
            Self::RecoveryStrength => "recovery-strength",
            Self::ReplicationType => "replication-type",
            Self::S3KeyPrefix => "s3-key-prefix",
            Self::SecretType => "secret-type",
            Self::SentinelConfiguration => "sentinel-configuration",
            Self::StoredVaultYaml => "stored-vault-yaml",
            Self::VaultEvent => "vault-event",
            Self::VaultGenerationFormat => "vault-generation-format",
            Self::VaultGenerationStore => "vault-generation-store",
            Self::VaultGenerationValue => "vault-generation-value",
            Self::VaultMetaRecord => "vault-meta-record",
            Self::VaultName => "vault-name",
            Self::VaultOperation => "vault-operation",
            Self::VaultStoreIdentity => "vault-store-identity",
            Self::VaultType => "vault-type",
            Self::WrappedDeviceIdentity => "wrapped-device-identity",
        }
    }
}

/// An individual persisted type's revision, independent of the enclosing writer
/// schema's wire discriminator, the package version and the application release.
#[derive(Clone, Copy, Debug, EnumString, Eq, Ord, PartialEq, PartialOrd)]
pub enum ObjectVersion {
    V1_0_0,
    V2_0_0,
}

/// Both numbers refer to the same object's history.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Migration {
    pub from: ObjectVersion,
    pub to: ObjectVersion,
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum MigrationError {
    #[error("declared source {declared:?} differs from the decoded version {actual:?}")]
    SourceMismatch {
        declared: ObjectVersion,
        actual: ObjectVersion,
    },
    #[error("unsupported object migration {0:?}")]
    Unsupported(Migration),
    #[error("migration returned {actual:?} instead of {requested:?}")]
    TargetMismatch {
        requested: ObjectVersion,
        actual: ObjectVersion,
    },
}

/// Implemented by each object's enum of concrete, supported payloads.
/// The storage adapter decodes the source variant before calling `migrate`.
/// Only the object owner decides which other versions it can produce.
pub trait VersionFamily: Sized {
    type Current: Versioned;
    const CURRENT: ObjectVersion = Self::Current::VERSION;

    #[must_use]
    fn version(&self) -> ObjectVersion;

    /// Extract the current payload, resolving independently versioned children.
    ///
    /// # Errors
    /// Reject an unconverted historical variant or an unsupported nested migration.
    fn into_payload(self) -> Result<Self::Current, MigrationError>;

    /// Define the supported conversions on the object's own variants.
    ///
    /// # Errors
    /// A family without a conversion for this destination rejects the request.
    fn convert(self, to: ObjectVersion) -> Result<Self, MigrationError> {
        Err(MigrationError::Unsupported(Migration {
            from: self.version(),
            to,
        }))
    }

    /// # Errors
    /// Reject a mismatched source, unsupported path or wrong destination.
    fn migrate(self, migration: Migration) -> Result<Self, MigrationError> {
        let actual = self.version();
        match actual.cmp(&migration.from) {
            Ordering::Equal => {}
            Ordering::Less | Ordering::Greater => {
                return Err(MigrationError::SourceMismatch {
                    declared: migration.from,
                    actual,
                });
            }
        }
        let converted = match actual.cmp(&migration.to) {
            Ordering::Equal => return Ok(self),
            Ordering::Less | Ordering::Greater => self.convert(migration.to)?,
        };
        let actual = converted.version();
        match actual.cmp(&migration.to) {
            Ordering::Equal => Ok(converted),
            Ordering::Less | Ordering::Greater => Err(MigrationError::TargetMismatch {
                requested: migration.to,
                actual,
            }),
        }
    }

    /// # Errors
    /// Propagate this object's migration failure or that of a nested object.
    fn into_current(self) -> Result<Self::Current, MigrationError> {
        let from = self.version();
        self.migrate(Migration {
            from,
            to: Self::CURRENT,
        })?
        .into_payload()
    }
}

/// Native identity is used for duplicate detection. Only the compiler path is
/// comparable with Rustdoc across targets and can appear in release metadata.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RustType {
    id: TypeId,
    name: &'static str,
}

impl RustType {
    #[must_use]
    pub const fn id(self) -> TypeId {
        self.id
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }
}

/// An independently versioned persisted object. Its identifier survives Rust renames.
///
/// A crate's list cannot include an ordinary type without a declaration.
///
/// ```compile_fail
/// use nook_app_common::Versioned;
/// struct Transient;
/// let _ = Transient::descriptor();
/// ```
pub trait Versioned: Sized + 'static {
    const ID: ObjectId;
    const VERSION: ObjectVersion;

    #[must_use]
    fn descriptor() -> VersionedObject {
        VersionedObject {
            id: Self::ID,
            version: Self::VERSION,
            rust_type: RustType {
                id: TypeId::of::<Self>(),
                name: type_name::<Self>(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionedObject {
    id: ObjectId,
    version: ObjectVersion,
    rust_type: RustType,
}

impl VersionedObject {
    #[must_use]
    pub const fn id(self) -> ObjectId {
        self.id
    }

    #[must_use]
    pub const fn version(self) -> ObjectVersion {
        self.version
    }

    #[must_use]
    pub const fn rust_type(self) -> RustType {
        self.rust_type
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde::{Deserialize, Serialize};
    use std::collections::BTreeSet;
    use strum::IntoEnumIterator;

    #[test]
    fn every_registered_object_has_a_distinct_history_key() {
        let mut keys = BTreeSet::new();
        for id in ObjectId::iter() {
            assert!(
                keys.insert(id.wire_id()),
                "duplicate history key for {id:?}"
            );
        }
    }

    struct ExampleRecord;

    impl Versioned for ExampleRecord {
        const ID: ObjectId = ObjectId::VaultMetaRecord;
        const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
    }

    #[test]
    fn descriptor_carries_the_persisted_identity_and_concrete_rust_type() {
        let descriptor = ExampleRecord::descriptor();
        assert_eq!(descriptor.id(), ObjectId::VaultMetaRecord);
        assert_eq!(descriptor.id().wire_id(), "vault-meta-record");
        assert_eq!(descriptor.version(), ObjectVersion::V1_0_0);
        assert_eq!(descriptor.rust_type().id(), TypeId::of::<ExampleRecord>());
        assert_eq!(descriptor.rust_type().name(), type_name::<ExampleRecord>());
    }

    // A test-only storage format. The parent keeps its schema and each nested
    // object retains its own version, even when they differ in the same record.
    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    struct ProfileV1 {
        mode: ModeVersions,
        label: LabelV1,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum LabelV1 {
        Personal,
        Shared,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ProfileVersions {
        V1(ProfileV1),
    }

    impl Versioned for ProfileV1 {
        const ID: ObjectId = ObjectId::StoredVaultYaml;
        const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
    }

    impl VersionFamily for ProfileVersions {
        type Current = ProfileV1;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(_) => ProfileV1::VERSION,
            }
        }

        fn into_payload(self) -> Result<Self::Current, MigrationError> {
            let Self::V1(ProfileV1 { mode, label }) = self;
            let from = mode.version();
            let mode = mode.migrate(Migration {
                from,
                to: ModeVersions::CURRENT,
            })?;
            Ok(ProfileV1 { mode, label })
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ModeV1 {
        Offline,
        Online,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum Location {
        Local,
        Cloud,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    struct ModeV2 {
        location: Location,
    }

    impl Versioned for ModeV2 {
        const ID: ObjectId = ObjectId::DeviceMode;
        const VERSION: ObjectVersion = ObjectVersion::V2_0_0;
    }

    impl From<ModeV1> for ModeV2 {
        fn from(mode: ModeV1) -> Self {
            let location = match mode {
                ModeV1::Offline => Location::Local,
                ModeV1::Online => Location::Cloud,
            };
            Self { location }
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ModeVersions {
        V1(ModeV1),
        V2(ModeV2),
    }

    impl VersionFamily for ModeVersions {
        type Current = ModeV2;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(_) => ObjectVersion::V1_0_0,
                Self::V2(_) => ModeV2::VERSION,
            }
        }

        fn convert(self, to: ObjectVersion) -> Result<Self, MigrationError> {
            let from = self.version();
            match self {
                Self::V1(value) if to == ModeV2::VERSION => Ok(Self::V2(value.into())),
                Self::V1(_) | Self::V2(_) => {
                    Err(MigrationError::Unsupported(Migration { from, to }))
                }
            }
        }

        fn into_payload(self) -> Result<Self::Current, MigrationError> {
            match self {
                Self::V2(value) => Ok(value),
                Self::V1(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::CURRENT,
                    actual: self.version(),
                }),
            }
        }
    }

    #[test]
    fn only_the_nested_mode_changes_when_reading_a_v1_profile() -> anyhow::Result<()> {
        let stored = serde_json::to_vec(&ProfileVersions::V1(ProfileV1 {
            mode: ModeVersions::V1(ModeV1::Offline),
            label: LabelV1::Shared,
        }))?;
        let decoded: ProfileVersions = serde_json::from_slice(&stored)?;
        let current = decoded.into_current()?;
        assert_eq!(current.label, LabelV1::Shared);
        assert_eq!(
            current.mode,
            ModeVersions::V2(ModeV2 {
                location: Location::Local
            })
        );

        let rewritten = serde_json::to_vec(&ProfileVersions::V1(current))?;
        let reloaded: ProfileVersions = serde_json::from_slice(&rewritten)?;
        assert_eq!(reloaded.version(), ObjectVersion::V1_0_0);
        let unchanged = ProfileVersions::V1(reloaded.into_current()?);
        assert_eq!(serde_json::to_vec(&unchanged)?, rewritten);
        Ok(())
    }

    #[test]
    fn selects_the_concrete_current_payload_from_an_older_variant() -> Result<(), MigrationError> {
        let mode: ModeV2 = ModeVersions::V1(ModeV1::Online).into_current()?;
        assert_eq!(mode.location, Location::Cloud);
        Ok(())
    }

    #[test]
    fn rejects_a_mismatched_source_even_when_the_requested_versions_match() {
        let request = Migration {
            from: ObjectVersion::V2_0_0,
            to: ObjectVersion::V2_0_0,
        };
        assert_eq!(
            ModeVersions::V1(ModeV1::Online).migrate(request),
            Err(MigrationError::SourceMismatch {
                declared: request.from,
                actual: ObjectVersion::V1_0_0,
            }),
        );
    }

    #[derive(Debug, Eq, PartialEq)]
    struct StalledConversion(ModeVersions);

    impl VersionFamily for StalledConversion {
        type Current = ModeV2;

        fn version(&self) -> ObjectVersion {
            let Self(mode) = self;
            mode.version()
        }

        fn convert(self, _to: ObjectVersion) -> Result<Self, MigrationError> {
            // Simulate a converter that reports success without changing the payload.
            Ok(self)
        }

        fn into_payload(self) -> Result<Self::Current, MigrationError> {
            let Self(mode) = self;
            mode.into_payload()
        }
    }

    #[test]
    fn rejects_a_converter_returning_v1_for_a_v2_request() {
        let source = StalledConversion(ModeVersions::V1(ModeV1::Offline));
        assert_eq!(
            source.migrate(Migration {
                from: ObjectVersion::V1_0_0,
                to: ObjectVersion::V2_0_0,
            }),
            Err(MigrationError::TargetMismatch {
                requested: ObjectVersion::V2_0_0,
                actual: ObjectVersion::V1_0_0,
            }),
        );
    }

    #[test]
    fn only_the_mode_supports_a_v2_destination_and_it_cannot_downgrade() {
        let profile = ProfileVersions::V1(ProfileV1 {
            mode: ModeVersions::V1(ModeV1::Online),
            label: LabelV1::Personal,
        });
        let upgrade = Migration {
            from: ObjectVersion::V1_0_0,
            to: ObjectVersion::V2_0_0,
        };
        assert_eq!(
            profile.migrate(upgrade),
            Err(MigrationError::Unsupported(upgrade))
        );
        let mode = ModeVersions::V2(ModeV2 {
            location: Location::Local,
        });
        let downgrade = Migration {
            from: ObjectVersion::V2_0_0,
            to: ObjectVersion::V1_0_0,
        };
        assert_eq!(
            mode.migrate(downgrade),
            Err(MigrationError::Unsupported(downgrade))
        );
    }
}
