//! Typed migrations and release-registry identities for persisted structs and enums.

use semver::Version;
use std::any::{TypeId, type_name};
use std::cmp::Ordering;
use std::marker::PhantomData;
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

/// Stable semantic version at the type level. Only this representation can
/// implement a revision, so the value and its ordering always agree.
pub struct Revision<const MAJOR: u64, const MINOR: u64, const PATCH: u64>;

pub trait RevisionNumber {
    const VALUE: Version;
    const NUMBER: &'static Version;
}

impl<const MAJOR: u64, const MINOR: u64, const PATCH: u64> RevisionNumber
    for Revision<MAJOR, MINOR, PATCH>
{
    const VALUE: Version = Version::new(MAJOR, MINOR, PATCH);
    const NUMBER: &'static Version = &Self::VALUE;
}

/// The revision is derived from the concrete payload's type declaration.
pub trait Revisioned {
    const VERSION: Version;

    #[must_use]
    fn revision(&self) -> Version;
}

impl<T: Versioned> Revisioned for T {
    const VERSION: Version = T::Revision::VALUE;

    fn revision(&self) -> Version {
        Self::VERSION
    }
}

/// First payload in an object's history.
pub struct Initial<T>(PhantomData<T>);

/// Append a payload with an infallible conversion from its predecessor.
pub struct Next<H, T>(PhantomData<H>, PhantomData<T>);

/// The only current type is the tail of this family's typed history.
pub type Current<F> = <<F as VersionFamily>::History as History>::Latest;

/// The private routing bound restricts histories to `Initial` and `Next`.
pub trait History: Routing<Self::Family> {
    type Family: VersionFamily;
    type Latest: Versioned<Family = Self::Family>;
    const CHECK: ();
}

impl<T: Versioned> History for Initial<T> {
    type Family = T::Family;
    type Latest = T;
    const CHECK: () = ();
}

impl<H, T> History for Next<H, T>
where
    H: History,
    H::Latest: TryFrom<H::Family, Error = MigrationError>,
    H::Family: From<T>,
    T: Versioned<Family = H::Family> + From<H::Latest>,
{
    type Family = H::Family;
    type Latest = T;
    const CHECK: () = {
        let () = H::CHECK;
        let prior = <H::Latest as Versioned>::Revision::NUMBER;
        let next = T::Revision::NUMBER;
        assert!(
            prior.major < next.major
                || (prior.major == next.major && prior.minor < next.minor)
                || (prior.major == next.major
                    && prior.minor == next.minor
                    && prior.patch < next.patch),
            "object revisions must strictly increase"
        );
    };
}

/// Both numbers refer to the same object's history.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Migration {
    pub from: Version,
    pub to: Version,
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum MigrationError {
    #[error("declared source {declared} differs from the decoded version {actual}")]
    SourceMismatch { declared: Version, actual: Version },
    #[error("unsupported object migration {0:?}")]
    Unsupported(Migration),
    #[error("migration returned {actual} instead of {requested}")]
    TargetMismatch { requested: Version, actual: Version },
}

// Internal to this module. Owners supply adjacent typed conversions only.
pub trait Routing<F> {
    fn route(input: Destination<F>) -> Result<F, MigrationError>;
}

pub struct Destination<F> {
    value: F,
    to: Version,
}

impl<F: VersionFamily> Destination<F> {
    fn via<H: History<Family = F>>(self) -> Result<F, MigrationError> {
        let from = self.value.version();
        match from.cmp(&self.to) {
            Ordering::Equal => Ok(self.value),
            Ordering::Greater => Err(MigrationError::Unsupported(Migration { from, to: self.to })),
            Ordering::Less => H::route(self),
        }
    }

    fn unsupported(self) -> MigrationError {
        MigrationError::Unsupported(Migration {
            from: self.value.version(),
            to: self.to,
        })
    }
}

impl<T: Versioned> Routing<T::Family> for Initial<T> {
    fn route(input: Destination<T::Family>) -> Result<T::Family, MigrationError> {
        Err(input.unsupported())
    }
}

impl<H, T> Routing<H::Family> for Next<H, T>
where
    H: History,
    H::Latest: TryFrom<H::Family, Error = MigrationError>,
    H::Family: From<T>,
    T: Versioned<Family = H::Family> + From<H::Latest>,
{
    fn route(input: Destination<H::Family>) -> Result<H::Family, MigrationError> {
        match input.to.cmp(&T::VERSION) {
            Ordering::Less => input.via::<H>(),
            Ordering::Greater => Err(input.unsupported()),
            Ordering::Equal => {
                let predecessor = Destination {
                    value: input.value,
                    to: H::Latest::VERSION,
                }
                .via::<H>()?;
                let payload = H::Latest::try_from(predecessor)?;
                Ok(T::from(payload).into())
            }
        }
    }
}

/// Implemented by each object's enum of supported payloads. The storage
/// adapter decodes a concrete source variant before calling `migrate`.
pub trait VersionFamily: Sized {
    const ID: ObjectId;
    type History: History<Family = Self>;
    const CHECK: () = Self::History::CHECK;
    const CURRENT: Version = Current::<Self>::VERSION;

    #[must_use]
    fn version(&self) -> Version;

    /// Extract the current payload, resolving independently versioned children.
    ///
    /// # Errors
    /// Reject an unconverted historical variant or an unsupported nested migration.
    fn into_payload(self) -> Result<Current<Self>, MigrationError>;

    /// # Errors
    /// Reject a mismatched source, unsupported path or wrong destination.
    fn migrate(self, migration: Migration) -> Result<Self, MigrationError> {
        const { Self::History::CHECK }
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
        let converted = Destination {
            value: self,
            to: migration.to.clone(),
        }
        .via::<Self::History>()?;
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
    fn curr(self) -> Result<Current<Self>, MigrationError> {
        let from = self.version();
        self.migrate(Migration {
            from,
            to: Current::<Self>::VERSION,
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
    type Revision: RevisionNumber;
    type Family: VersionFamily;

    #[must_use]
    fn descriptor() -> VersionedObject
    where
        Self::Family: VersionFamily<History: History<Latest = Self>>,
    {
        const { <Self::Family as VersionFamily>::History::CHECK }
        VersionedObject {
            id: Self::Family::ID,
            version: Self::VERSION,
            rust_type: RustType {
                id: TypeId::of::<Self>(),
                name: type_name::<Self>(),
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VersionedObject {
    id: ObjectId,
    version: Version,
    rust_type: RustType,
}

impl VersionedObject {
    #[must_use]
    pub const fn id(&self) -> ObjectId {
        self.id
    }

    #[must_use]
    pub fn version(&self) -> Version {
        self.version.clone()
    }

    #[must_use]
    pub const fn rust_type(&self) -> RustType {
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

    #[test]
    fn descriptor_carries_the_persisted_identity_and_concrete_rust_type() {
        let descriptor = ProfileV1::descriptor();
        assert_eq!(descriptor.id(), ObjectId::StoredVaultYaml);
        assert_eq!(descriptor.id().wire_id(), "stored-vault-yaml");
        assert_eq!(descriptor.version(), Version::new(1, 0, 0));
        assert_eq!(descriptor.rust_type().id(), TypeId::of::<ProfileV1>());
        assert_eq!(descriptor.rust_type().name(), type_name::<ProfileV1>());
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
        type Revision = Revision<1, 0, 0>;
        type Family = ProfileVersions;
    }

    impl VersionFamily for ProfileVersions {
        const ID: ObjectId = ObjectId::StoredVaultYaml;
        type History = Initial<ProfileV1>;

        fn version(&self) -> Version {
            match self {
                Self::V1(value) => value.revision(),
            }
        }

        fn into_payload(self) -> Result<Current<Self>, MigrationError> {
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
    struct OfflineOnly;

    impl Versioned for OfflineOnly {
        type Revision = Revision<0, 9, 1>;
        type Family = ModeVersions;
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ModeV1 {
        Offline,
        Online,
        Stalled,
    }

    impl Versioned for ModeV1 {
        type Revision = Revision<1, 0, 0>;
        type Family = ModeVersions;
    }

    impl From<OfflineOnly> for ModeV1 {
        fn from(_: OfflineOnly) -> Self {
            Self::Offline
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum Location {
        Local,
        Cloud,
        Stalled,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    struct ModeV2 {
        location: Location,
    }

    impl Versioned for ModeV2 {
        type Revision = Revision<2, 0, 0>;
        type Family = ModeVersions;
    }

    impl From<ModeV1> for ModeV2 {
        fn from(mode: ModeV1) -> Self {
            let location = match mode {
                ModeV1::Offline => Location::Local,
                ModeV1::Online => Location::Cloud,
                ModeV1::Stalled => Location::Stalled,
            };
            Self { location }
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ModeVersions {
        Original(OfflineOnly),
        V1(ModeV1),
        V2(ModeV2),
    }

    impl TryFrom<ModeVersions> for OfflineOnly {
        type Error = MigrationError;

        fn try_from(mode: ModeVersions) -> Result<Self, Self::Error> {
            match mode {
                ModeVersions::Original(value) => Ok(value),
                ModeVersions::V1(_) | ModeVersions::V2(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::VERSION,
                    actual: mode.version(),
                }),
            }
        }
    }

    impl TryFrom<ModeVersions> for ModeV1 {
        type Error = MigrationError;

        fn try_from(mode: ModeVersions) -> Result<Self, Self::Error> {
            match mode {
                ModeVersions::V1(value) => Ok(value),
                ModeVersions::Original(_) | ModeVersions::V2(_) => {
                    Err(MigrationError::TargetMismatch {
                        requested: Self::VERSION,
                        actual: mode.version(),
                    })
                }
            }
        }
    }

    impl From<ModeV1> for ModeVersions {
        fn from(value: ModeV1) -> Self {
            Self::V1(value)
        }
    }

    impl From<ModeV2> for ModeVersions {
        fn from(value: ModeV2) -> Self {
            match value.location {
                // A deliberately faulty adapter must not report a successful upgrade.
                Location::Stalled => Self::V1(ModeV1::Stalled),
                Location::Local | Location::Cloud => Self::V2(value),
            }
        }
    }

    impl VersionFamily for ModeVersions {
        const ID: ObjectId = ObjectId::DeviceMode;
        type History = Next<Next<Initial<OfflineOnly>, ModeV1>, ModeV2>;

        fn version(&self) -> Version {
            match self {
                Self::Original(mode) => mode.revision(),
                Self::V1(mode) => mode.revision(),
                Self::V2(mode) => mode.revision(),
            }
        }

        fn into_payload(self) -> Result<Current<Self>, MigrationError> {
            match self {
                Self::V2(value) => Ok(value),
                Self::Original(_) | Self::V1(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::CURRENT,
                    actual: self.version(),
                }),
            }
        }
    }

    #[test]
    fn traverses_adjacent_steps_and_can_stop_at_a_requested_intermediate()
    -> Result<(), MigrationError> {
        let original = ModeVersions::Original(OfflineOnly);
        let at_v1 = original.migrate(Migration {
            from: OfflineOnly::VERSION,
            to: ModeV1::VERSION,
        })?;
        assert_eq!(at_v1, ModeVersions::V1(ModeV1::Offline));
        let mode: ModeV2 = ModeVersions::Original(OfflineOnly).curr()?;
        assert_eq!(mode.location, Location::Local);
        assert_eq!(ModeVersions::CURRENT, Version::new(2, 0, 0));
        Ok(())
    }

    #[test]
    fn rejects_an_unregistered_semantic_version() {
        let migration = Migration {
            from: ModeV1::VERSION,
            to: Version::new(1, 5, 0),
        };
        assert_eq!(
            ModeVersions::V1(ModeV1::Offline).migrate(migration.clone()),
            Err(MigrationError::Unsupported(migration)),
        );
    }

    #[test]
    fn only_the_nested_mode_changes_when_reading_a_v1_profile() -> anyhow::Result<()> {
        let stored = serde_json::to_vec(&ProfileVersions::V1(ProfileV1 {
            mode: ModeVersions::V1(ModeV1::Offline),
            label: LabelV1::Shared,
        }))?;
        let decoded: ProfileVersions = serde_json::from_slice(&stored)?;
        let current = decoded.curr()?;
        assert_eq!(current.label, LabelV1::Shared);
        assert_eq!(
            current.mode,
            ModeVersions::V2(ModeV2 {
                location: Location::Local
            })
        );

        let rewritten = serde_json::to_vec(&ProfileVersions::V1(current))?;
        let reloaded: ProfileVersions = serde_json::from_slice(&rewritten)?;
        assert_eq!(reloaded.version(), ProfileV1::VERSION);
        let unchanged = ProfileVersions::V1(reloaded.curr()?);
        assert_eq!(serde_json::to_vec(&unchanged)?, rewritten);
        Ok(())
    }

    #[test]
    fn selects_the_concrete_current_payload_from_an_older_variant() -> Result<(), MigrationError> {
        let mode: ModeV2 = ModeVersions::V1(ModeV1::Online).curr()?;
        assert_eq!(mode.location, Location::Cloud);
        Ok(())
    }

    #[test]
    fn rejects_a_mismatched_source_even_when_the_requested_versions_match() {
        let request = Migration {
            from: ModeV2::VERSION,
            to: ModeV2::VERSION,
        };
        assert_eq!(
            ModeVersions::V1(ModeV1::Online).migrate(request),
            Err(MigrationError::SourceMismatch {
                declared: ModeV2::VERSION,
                actual: ModeV1::VERSION,
            }),
        );
    }

    #[test]
    fn rejects_a_converter_returning_v1_for_a_v2_request() {
        let source = ModeVersions::V1(ModeV1::Stalled);
        assert_eq!(
            source.migrate(Migration {
                from: ModeV1::VERSION,
                to: ModeV2::VERSION,
            }),
            Err(MigrationError::TargetMismatch {
                requested: ModeV2::VERSION,
                actual: ModeV1::VERSION,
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
            from: ModeV1::VERSION,
            to: ModeV2::VERSION,
        };
        assert_eq!(
            profile.migrate(upgrade.clone()),
            Err(MigrationError::Unsupported(upgrade))
        );
        let mode = ModeVersions::V2(ModeV2 {
            location: Location::Local,
        });
        let downgrade = Migration {
            from: ModeV2::VERSION,
            to: ModeV1::VERSION,
        };
        assert_eq!(
            mode.migrate(downgrade.clone()),
            Err(MigrationError::Unsupported(downgrade))
        );
    }
}
