//! Typed migrations and release-registry identities for persisted structs and enums.

mod nested;
pub use nested::Nested;

use serde::{Deserialize, Serialize};
use std::any::{TypeId, type_name};
use std::cmp::Ordering;
use std::fmt;
use std::marker::PhantomData;
use std::num::{NonZeroU32, TryFromIntError};
use strum::EnumString;
use thiserror::Error;

/// Persistent identity in the format registry, independent of the owning Rust type's name.
#[derive(Clone, Copy, Debug, EnumString, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(test, derive(strum::EnumIter))]
pub enum ObjectId {
    BrowserGenerationState,
    CreationRpId,
    DeviceAccessProfile,
    DeviceMode,
    DeviceSigningPublicKey,
    EpochMetadataState,
    EpochVaultName,
    GitHubCheckpoint,
    IdentityControlOperation,
    IdentityDirectory,
    IdentityEvent,
    IdentityMountTarget,
    IdentityProvenance,
    LocalIdentityKeyring,
    LocalIdentityRecovery,
    MemberDevice,
    PasskeySecret,
    PendingIdentityReconciliation,
    PendingSimpleGenesis,
    RecordTypeDeclaration,
    RecoveryStrength,
    ReplicationType,
    S3KeyPrefix,
    SecretSearchCatalogBucket,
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
            Self::DeviceAccessProfile => "device-access-profile",
            Self::DeviceMode => "device-mode",
            Self::DeviceSigningPublicKey => "device-signing-public-key",
            Self::EpochMetadataState => "epoch-metadata-state",
            Self::EpochVaultName => "epoch-vault-name",
            Self::GitHubCheckpoint => "github-checkpoint",
            Self::IdentityControlOperation => "identity-control-operation",
            Self::IdentityDirectory => "identity-directory",
            Self::IdentityEvent => "identity-event",
            Self::IdentityMountTarget => "identity-mount-target",
            Self::IdentityProvenance => "identity-provenance",
            Self::LocalIdentityKeyring => "local-identity-keyring",
            Self::LocalIdentityRecovery => "local-identity-recovery",
            Self::MemberDevice => "member-device",
            Self::PasskeySecret => "passkey-secret",
            Self::PendingIdentityReconciliation => "pending-identity-reconciliation",
            Self::PendingSimpleGenesis => "pending-simple-genesis",
            Self::RecordTypeDeclaration => "record-type-declaration",
            Self::RecoveryStrength => "recovery-strength",
            Self::ReplicationType => "replication-type",
            Self::S3KeyPrefix => "s3-key-prefix",
            Self::SecretSearchCatalogBucket => "secret-search-catalog-bucket",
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

/// Positive discriminator for a persisted payload. The owning family decides
/// which positive versions it supports.
///
/// ```compile_fail,E0080
/// use nook_app_common::ObjectVersion;
/// const INVALID: ObjectVersion = ObjectVersion::new(0);
/// ```
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct ObjectVersion(NonZeroU32);

impl ObjectVersion {
    /// Declare a known version in a payload's `VERSION` constant.
    /// For runtime input use `TryFrom<u32>` or deserialize the version directly.
    ///
    /// # Panics
    /// A zero declaration fails during constant evaluation.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: declare a positive wire discriminator"
        )
    )]
    pub const fn new(value: u32) -> Self {
        let Some(version) = NonZeroU32::new(value) else {
            panic!("object versions must be positive");
        };
        Self(version)
    }

    /// Read the wire number for an integer-only format or constant comparison.
    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: export a validated wire discriminator"
        )
    )]
    pub const fn get(self) -> u32 {
        let Self(version) = self;
        version.get()
    }
}

impl TryFrom<u32> for ObjectVersion {
    type Error = TryFromIntError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: reject zero from a raw wire discriminator"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        NonZeroU32::try_from(value).map(Self)
    }
}

impl fmt::Display for ObjectVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(version) = self;
        fmt::Display::fmt(version, formatter)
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
        assert!(
            T::VERSION.get() > H::Latest::VERSION.get(),
            "object versions must strictly increase"
        );
    };
}

/// Both versions refer to the same object's history.
///
/// ```compile_fail,E0308
/// use nook_app_common::{Migration, ObjectVersion};
/// let _ = Migration { from: 1_u32, to: ObjectVersion::new(2) };
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Migration {
    pub from: ObjectVersion,
    pub to: ObjectVersion,
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum MigrationError {
    #[error("declared source {declared} differs from the decoded version {actual}")]
    SourceMismatch {
        declared: ObjectVersion,
        actual: ObjectVersion,
    },
    #[error("unsupported object migration {0:?}")]
    Unsupported(Migration),
    #[error("migration returned {actual} instead of {requested}")]
    TargetMismatch {
        requested: ObjectVersion,
        actual: ObjectVersion,
    },
}

// Internal to this module. Owners supply adjacent typed conversions only.
pub trait Routing<F> {
    fn route(input: Destination<F>) -> Result<F, MigrationError>;
}

pub struct Destination<F> {
    value: F,
    to: ObjectVersion,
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
    const CURRENT: ObjectVersion = Current::<Self>::VERSION;

    #[must_use]
    fn version(&self) -> ObjectVersion;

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
            to: migration.to,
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
    /// Positive, strictly increasing integer written alongside this payload.
    const VERSION: ObjectVersion;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionedObject {
    id: ObjectId,
    version: ObjectVersion,
    rust_type: RustType,
}

impl VersionedObject {
    /// Read the discriminator from the exact payload type in a family variant.
    #[must_use]
    pub const fn version_of<T: Versioned>(_: &T) -> ObjectVersion {
        let () = <T::Family as VersionFamily>::History::CHECK;
        T::VERSION
    }

    #[must_use]
    pub const fn id(&self) -> ObjectId {
        self.id
    }

    #[must_use]
    pub const fn version(&self) -> ObjectVersion {
        self.version
    }

    #[must_use]
    pub const fn rust_type(&self) -> RustType {
        self.rust_type
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeSet;
    use strum::IntoEnumIterator;

    #[test]
    fn validated_versions_keep_the_integer_wire_format() -> anyhow::Result<()> {
        for number in [1_u32, 2, u32::MAX] {
            let version = ObjectVersion::try_from(number)?;
            assert_eq!(version.get(), number);
            assert_eq!(version.to_string(), number.to_string());
            let wire = serde_json::to_string(&version)?;
            assert_eq!(wire, number.to_string());
            assert_eq!(serde_json::from_str::<ObjectVersion>(&wire)?, version);
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_versions_at_the_boundary() {
        assert!(ObjectVersion::try_from(0_u32).is_err());
        for wire in ["0", "-1", "1.5", "4294967296", r#""1""#] {
            assert!(
                serde_json::from_str::<ObjectVersion>(wire).is_err(),
                "{wire}"
            );
        }
    }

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
        assert_eq!(descriptor.version(), ProfileV1::VERSION);
        assert_eq!(descriptor.rust_type().id(), TypeId::of::<ProfileV1>());
        assert_eq!(descriptor.rust_type().name(), type_name::<ProfileV1>());
    }

    // A test-only storage format. The parent keeps its schema and each nested
    // object retains its own version, even when they differ in the same record.
    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    struct ProfileV1 {
        mode: Nested<ModeVersions>,
        label: Nested<LabelVersions>,
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum LabelV1 {
        Personal,
        Shared,
    }

    #[derive(Debug, Eq, PartialEq, Serialize)]
    #[serde(untagged)]
    enum LabelVersions {
        V1(LabelV1),
    }

    impl Versioned for LabelV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = LabelVersions;
    }

    impl From<LabelV1> for LabelVersions {
        fn from(label: LabelV1) -> Self {
            Self::V1(label)
        }
    }

    impl VersionFamily for LabelVersions {
        const ID: ObjectId = ObjectId::EpochVaultName;
        type History = Initial<LabelV1>;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(label) => VersionedObject::version_of(label),
            }
        }

        fn into_payload(self) -> Result<Current<Self>, MigrationError> {
            let Self::V1(label) = self;
            Ok(label)
        }
    }

    #[derive(Debug, Eq, PartialEq, Serialize)]
    #[serde(untagged)]
    enum ProfileVersions {
        V1(ProfileV1),
    }

    impl Versioned for ProfileV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = ProfileVersions;
    }

    impl From<ProfileV1> for ProfileVersions {
        fn from(profile: ProfileV1) -> Self {
            Self::V1(profile)
        }
    }

    impl VersionFamily for ProfileVersions {
        const ID: ObjectId = ObjectId::StoredVaultYaml;
        type History = Initial<ProfileV1>;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(value) => VersionedObject::version_of(value),
            }
        }

        fn into_payload(self) -> Result<Current<Self>, MigrationError> {
            let Self::V1(ProfileV1 { mode, label }) = self;
            let mode = Nested::from(ModeVersions::V4(mode.curr()?));
            let label = Nested::from(LabelVersions::V1(label.curr()?));
            Ok(ProfileV1 { mode, label })
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    struct ModeV1;

    impl Versioned for ModeV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = ModeVersions;
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    enum ModeV2 {
        Offline,
        Online,
        Stalled,
    }

    impl Versioned for ModeV2 {
        const VERSION: ObjectVersion = ObjectVersion::new(2);
        type Family = ModeVersions;
    }

    impl From<ModeV1> for ModeV2 {
        fn from(_: ModeV1) -> Self {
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
    struct ModeV4 {
        location: Location,
    }

    impl Versioned for ModeV4 {
        const VERSION: ObjectVersion = ObjectVersion::new(4);
        type Family = ModeVersions;
    }

    impl From<ModeV2> for ModeV4 {
        fn from(mode: ModeV2) -> Self {
            let location = match mode {
                ModeV2::Offline => Location::Local,
                ModeV2::Online => Location::Cloud,
                ModeV2::Stalled => Location::Stalled,
            };
            Self { location }
        }
    }

    #[derive(Debug, Eq, PartialEq, Serialize)]
    #[serde(untagged)]
    enum ModeVersions {
        V1(ModeV1),
        V2(ModeV2),
        V4(ModeV4),
    }

    impl TryFrom<ModeVersions> for ModeV1 {
        type Error = MigrationError;

        fn try_from(mode: ModeVersions) -> Result<Self, Self::Error> {
            match mode {
                ModeVersions::V1(value) => Ok(value),
                ModeVersions::V2(_) | ModeVersions::V4(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::VERSION,
                    actual: mode.version(),
                }),
            }
        }
    }

    impl TryFrom<ModeVersions> for ModeV2 {
        type Error = MigrationError;

        fn try_from(mode: ModeVersions) -> Result<Self, Self::Error> {
            match mode {
                ModeVersions::V2(value) => Ok(value),
                ModeVersions::V1(_) | ModeVersions::V4(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::VERSION,
                    actual: mode.version(),
                }),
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
            Self::V2(value)
        }
    }

    impl From<ModeV4> for ModeVersions {
        fn from(value: ModeV4) -> Self {
            match value.location {
                // A deliberately faulty adapter must not report a successful upgrade.
                Location::Stalled => Self::V2(ModeV2::Stalled),
                Location::Local | Location::Cloud => Self::V4(value),
            }
        }
    }

    impl VersionFamily for ModeVersions {
        const ID: ObjectId = ObjectId::DeviceMode;
        type History = Next<Next<Initial<ModeV1>, ModeV2>, ModeV4>;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(value) => VersionedObject::version_of(value),
                Self::V2(value) => VersionedObject::version_of(value),
                Self::V4(value) => VersionedObject::version_of(value),
            }
        }

        fn into_payload(self) -> Result<Current<Self>, MigrationError> {
            match self {
                Self::V4(value) => Ok(value),
                Self::V1(_) | Self::V2(_) => Err(MigrationError::TargetMismatch {
                    requested: Self::CURRENT,
                    actual: self.version(),
                }),
            }
        }
    }

    #[test]
    fn traverses_adjacent_steps_and_can_stop_at_a_requested_intermediate()
    -> Result<(), MigrationError> {
        let original = ModeVersions::V1(ModeV1);
        let at_v2 = original.migrate(Migration {
            from: ModeV1::VERSION,
            to: ModeV2::VERSION,
        })?;
        assert_eq!(at_v2, ModeVersions::V2(ModeV2::Offline));
        let mode: ModeV4 = ModeVersions::V1(ModeV1).curr()?;
        assert_eq!(mode.location, Location::Local);
        assert_eq!(ModeVersions::CURRENT, ModeV4::VERSION);
        Ok(())
    }

    #[test]
    fn rejects_a_gap_in_the_version_history() {
        let migration = Migration {
            from: ModeV2::VERSION,
            to: ObjectVersion::new(3),
        };
        assert_eq!(
            ModeVersions::V2(ModeV2::Offline).migrate(migration),
            Err(MigrationError::Unsupported(migration)),
        );
    }

    #[test]
    fn only_the_nested_mode_changes_when_reading_a_v1_profile() -> anyhow::Result<()> {
        let stored = r#"[1,{"mode":[2,"Offline"],"label":[1,"Shared"]}]"#;
        let decoded: Nested<ProfileVersions> = serde_json::from_str(stored)?;
        assert_eq!(serde_json::to_string(&decoded)?, stored);

        let current = decoded.curr()?;
        assert_eq!(
            current.label.as_family(),
            &LabelVersions::V1(LabelV1::Shared)
        );
        assert_eq!(
            current.mode.as_family(),
            &ModeVersions::V4(ModeV4 {
                location: Location::Local
            })
        );

        let rewritten = serde_json::to_string(&Nested::from(ProfileVersions::V1(current)))?;
        assert_eq!(
            rewritten,
            r#"[1,{"mode":[4,{"location":"Local"}],"label":[1,"Shared"]}]"#
        );
        let reloaded: Nested<ProfileVersions> = serde_json::from_str(&rewritten)?;
        assert_eq!(reloaded.as_family().version(), ProfileV1::VERSION);
        let unchanged = Nested::new(ProfileVersions::V1(reloaded.curr()?));
        assert_eq!(serde_json::to_string(&unchanged)?, rewritten);
        Ok(())
    }

    #[test]
    fn nested_payloads_dispatch_by_version_before_migration() -> anyhow::Result<()> {
        let mode: Nested<ModeVersions> = serde_json::from_str("[1,null]")?;
        assert_eq!(mode.as_family(), &ModeVersions::V1(ModeV1));
        assert_eq!(mode.curr()?.location, Location::Local);
        let mode: Nested<ModeVersions> = serde_json::from_str(r#"[2,"Online"]"#)?;
        assert_eq!(mode.into_family(), ModeVersions::V2(ModeV2::Online));
        Ok(())
    }

    #[test]
    fn rejects_invalid_nested_headers_shapes_and_misrouted_payloads() {
        for invalid in [
            r#"[0,"Online"]"#,
            r#"[-1,"Online"]"#,
            r#"[4294967296,"Online"]"#,
            r#"["2","Online"]"#,
            r#"[3,"Online"]"#,
            r#"[5,{"location":"Cloud"}]"#,
            r#"[4,"Online"]"#,
            r#"[2,{"location":"Cloud"}]"#,
            r#"[4,{"location":"Stalled"}]"#,
            r#"[2,"Online",1]"#,
            "[2]",
            "[]",
        ] {
            assert!(
                serde_json::from_str::<Nested<ModeVersions>>(invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn failed_child_upgrade_propagates_through_the_parent() -> anyhow::Result<()> {
        let stored = r#"[1,{"mode":[2,"Stalled"],"label":[1,"Personal"]}]"#;
        let decoded: Nested<ProfileVersions> = serde_json::from_str(stored)?;
        assert_eq!(
            decoded.curr(),
            Err(MigrationError::TargetMismatch {
                requested: ModeV4::VERSION,
                actual: ModeV2::VERSION,
            })
        );
        Ok(())
    }

    #[test]
    fn selects_the_concrete_current_payload_from_an_older_variant() -> Result<(), MigrationError> {
        let mode: ModeV4 = ModeVersions::V2(ModeV2::Online).curr()?;
        assert_eq!(mode.location, Location::Cloud);
        Ok(())
    }

    #[test]
    fn rejects_a_mismatched_source_even_when_the_requested_versions_match() {
        let request = Migration {
            from: ModeV4::VERSION,
            to: ModeV4::VERSION,
        };
        assert_eq!(
            ModeVersions::V2(ModeV2::Online).migrate(request),
            Err(MigrationError::SourceMismatch {
                declared: ModeV4::VERSION,
                actual: ModeV2::VERSION,
            }),
        );
    }

    #[test]
    fn rejects_a_converter_returning_v2_for_a_v4_request() {
        let source = ModeVersions::V2(ModeV2::Stalled);
        assert_eq!(
            source.migrate(Migration {
                from: ModeV2::VERSION,
                to: ModeV4::VERSION,
            }),
            Err(MigrationError::TargetMismatch {
                requested: ModeV4::VERSION,
                actual: ModeV2::VERSION,
            }),
        );
    }

    #[test]
    fn only_the_mode_supports_a_v4_destination_and_it_cannot_downgrade() {
        let profile = ProfileVersions::V1(ProfileV1 {
            mode: Nested::new(ModeVersions::V2(ModeV2::Online)),
            label: Nested::new(LabelVersions::V1(LabelV1::Personal)),
        });
        let upgrade = Migration {
            from: ProfileV1::VERSION,
            to: ModeV4::VERSION,
        };
        assert_eq!(
            profile.migrate(upgrade),
            Err(MigrationError::Unsupported(upgrade))
        );
        let mode = ModeVersions::V4(ModeV4 {
            location: Location::Local,
        });
        let downgrade = Migration {
            from: ModeV4::VERSION,
            to: ModeV2::VERSION,
        };
        assert_eq!(
            mode.migrate(downgrade),
            Err(MigrationError::Unsupported(downgrade))
        );
    }
}
