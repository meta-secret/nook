//! Typed migrations and release-registry identities for persisted structs and enums.

mod nested;
pub use nested::Nested;

use serde::{Deserialize, Serialize};
use std::any::{TypeId, type_name};
use std::cmp::Ordering;
use std::fmt;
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

/// The owning enum selects its current concrete payload.
pub type Current<F> = <F as VersionFamily>::Current;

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

/// Implemented by each object's enum of supported payloads. The storage
/// adapter decodes a concrete source variant before calling `curr` or `migrate`.
pub trait VersionFamily: Sized {
    const ID: ObjectId;
    type Current: Versioned<Family = Self>;
    const CURRENT: ObjectVersion = Current::<Self>::VERSION;

    #[must_use]
    fn version(&self) -> ObjectVersion;

    /// Move one step forward. Families with a single version are already current.
    #[must_use]
    fn advance(self) -> Self {
        self
    }

    /// Convert any supported variant and its children to their current payloads.
    #[must_use]
    fn curr(self) -> Current<Self>;

    /// # Errors
    /// Reject a mismatched source, unsupported path or wrong destination.
    fn migrate(self, migration: Migration) -> Result<Self, MigrationError> {
        let mut actual = self.version();
        match actual.cmp(&migration.from) {
            Ordering::Equal => {}
            Ordering::Less | Ordering::Greater => {
                return Err(MigrationError::SourceMismatch {
                    declared: migration.from,
                    actual,
                });
            }
        }
        match migration.to.cmp(&Current::<Self>::VERSION) {
            Ordering::Greater => return Err(MigrationError::Unsupported(migration)),
            Ordering::Less | Ordering::Equal => {}
        }
        let mut value = self;
        loop {
            match actual.cmp(&migration.to) {
                Ordering::Equal => return Ok(value),
                Ordering::Greater => return Err(MigrationError::Unsupported(migration)),
                Ordering::Less => {}
            }
            let previous = actual;
            value = value.advance();
            actual = value.version();
            match actual.cmp(&previous) {
                Ordering::Greater => {}
                Ordering::Less | Ordering::Equal => {
                    return Err(MigrationError::TargetMismatch {
                        requested: migration.to,
                        actual,
                    });
                }
            }
        }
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
    /// Positive, strictly increasing revision within this payload's family.
    /// Nested objects use the corresponding enum variant name on the wire.
    const VERSION: ObjectVersion;
    type Family: VersionFamily;

    /// Convert to a strictly newer concrete payload of the same family.
    /// A conversion alone cannot authorize crossing family boundaries.
    ///
    /// ```compile_fail,E0271
    /// use nook_app_common::Versioned;
    /// fn unrelated<A: Versioned, B: Versioned + From<A>>(value: A) -> B {
    ///     value.upgrade()
    /// }
    /// ```
    #[must_use]
    fn upgrade<T>(self) -> T
    where
        T: Versioned<Family = Self::Family> + From<Self>,
    {
        const {
            assert!(
                T::VERSION.get() > Self::VERSION.get(),
                "object versions must strictly increase"
            );
        }
        T::from(self)
    }

    #[must_use]
    fn descriptor() -> VersionedObject
    where
        Self::Family: VersionFamily<Current = Self>,
    {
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
    /// The current payload must be at least as new as every supported variant.
    ///
    /// ```compile_fail,E0080
    /// use nook_app_common::{ObjectId, ObjectVersion, Versioned, VersionedObject, VersionFamily};
    /// struct First;
    /// struct Second(First);
    /// enum Family { V1(First), V2(Second) }
    /// impl Versioned for First {
    ///     const VERSION: ObjectVersion = ObjectVersion::new(1);
    ///     type Family = Family;
    /// }
    /// impl Versioned for Second {
    ///     const VERSION: ObjectVersion = ObjectVersion::new(2);
    ///     type Family = Family;
    /// }
    /// impl VersionFamily for Family {
    ///     const ID: ObjectId = ObjectId::DeviceMode;
    ///     type Current = First;
    ///     fn version(&self) -> ObjectVersion {
    ///         match self {
    ///             Self::V1(first) => VersionedObject::version_of(first),
    ///             Self::V2(second) => VersionedObject::version_of(second),
    ///         }
    ///     }
    ///     fn curr(self) -> Self::Current {
    ///         match self {
    ///             Self::V1(first) | Self::V2(Second(first)) => first,
    ///         }
    ///     }
    /// }
    /// const _: ObjectVersion = VersionedObject::version_of(&Second(First));
    /// ```
    #[must_use]
    pub const fn version_of<T: Versioned>(_: &T) -> ObjectVersion {
        const {
            assert!(
                T::VERSION.get() <= Current::<T::Family>::VERSION.get(),
                "current payload is older than a supported version"
            );
        }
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

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    #[serde(tag = "version", content = "data", deny_unknown_fields)]
    enum LabelVersions {
        V1(LabelV1),
    }

    impl Versioned for LabelV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = LabelVersions;
    }

    impl VersionFamily for LabelVersions {
        const ID: ObjectId = ObjectId::EpochVaultName;
        type Current = LabelV1;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(label) => VersionedObject::version_of(label),
            }
        }

        fn curr(self) -> Current<Self> {
            let Self::V1(label) = self;
            label
        }
    }

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    #[serde(tag = "version", content = "data", deny_unknown_fields)]
    enum ProfileVersions {
        V1(ProfileV1),
    }

    impl Versioned for ProfileV1 {
        const VERSION: ObjectVersion = ObjectVersion::new(1);
        type Family = ProfileVersions;
    }

    impl VersionFamily for ProfileVersions {
        const ID: ObjectId = ObjectId::StoredVaultYaml;
        type Current = ProfileV1;

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(value) => VersionedObject::version_of(value),
            }
        }

        fn curr(self) -> Current<Self> {
            let Self::V1(ProfileV1 { mode, label }) = self;
            let mode = Nested::from(ModeVersions::V4(mode.curr()));
            let label = Nested::from(LabelVersions::V1(label.curr()));
            ProfileV1 { mode, label }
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

    #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
    #[serde(tag = "version", content = "data", deny_unknown_fields)]
    enum ModeVersions {
        // Deliberately out of order: names, never variant indexes, select the payload.
        V4(ModeV4),
        V1(ModeV1),
        V2(ModeV2),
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
        type Current = ModeV4;

        fn advance(self) -> Self {
            match self {
                Self::V1(value) => Self::V2(value.upgrade()),
                Self::V2(value) => Self::from(value.upgrade::<ModeV4>()),
                current @ Self::V4(_) => current,
            }
        }

        fn version(&self) -> ObjectVersion {
            match self {
                Self::V1(value) => VersionedObject::version_of(value),
                Self::V2(value) => VersionedObject::version_of(value),
                Self::V4(value) => VersionedObject::version_of(value),
            }
        }

        fn curr(self) -> Current<Self> {
            match self {
                Self::V1(value) => value.upgrade::<ModeV2>().upgrade(),
                Self::V2(value) => value.upgrade(),
                Self::V4(value) => value,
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
        let mode: ModeV4 = ModeVersions::V1(ModeV1).curr();
        assert_eq!(mode.location, Location::Local);
        let migrated = ModeVersions::V1(ModeV1).migrate(Migration {
            from: ModeV1::VERSION,
            to: ModeV4::VERSION,
        })?;
        assert_eq!(migrated, ModeVersions::V4(mode));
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
        let stored = r#"{"version":"V1","data":{"mode":{"version":"V2","data":"Offline"},"label":{"version":"V1","data":"Shared"}}}"#;
        let decoded: Nested<ProfileVersions> = serde_json::from_str(stored)?;
        assert_eq!(serde_json::to_string(&decoded)?, stored);

        let current: ProfileV1 = decoded.curr();
        assert_eq!(current.label.as_ref(), &LabelVersions::V1(LabelV1::Shared));
        assert_eq!(
            current.mode.as_ref(),
            &ModeVersions::V4(ModeV4 {
                location: Location::Local
            })
        );

        let rewritten = serde_json::to_string(&Nested::from(ProfileVersions::V1(current)))?;
        assert_eq!(
            rewritten,
            r#"{"version":"V1","data":{"mode":{"version":"V4","data":{"location":"Local"}},"label":{"version":"V1","data":"Shared"}}}"#
        );
        let reloaded: Nested<ProfileVersions> = serde_json::from_str(&rewritten)?;
        assert_eq!(reloaded.as_ref().version(), ProfileV1::VERSION);
        let unchanged = Nested::new(ProfileVersions::V1(reloaded.curr()));
        assert_eq!(serde_json::to_string(&unchanged)?, rewritten);
        Ok(())
    }

    #[test]
    fn legacy_pairs_and_both_named_field_orders_select_the_same_payload() -> anyhow::Result<()> {
        for (family, legacy, named, data_first) in [
            (
                ModeVersions::V1(ModeV1),
                "[1,null]",
                r#"{"version":"V1","data":null}"#,
                r#"{"data":null,"version":"V1"}"#,
            ),
            (
                ModeVersions::V2(ModeV2::Online),
                r#"[2,"Online"]"#,
                r#"{"version":"V2","data":"Online"}"#,
                r#"{"data":"Online","version":"V2"}"#,
            ),
            (
                ModeVersions::V4(ModeV4 {
                    location: Location::Cloud,
                }),
                r#"[4,{"location":"Cloud"}]"#,
                r#"{"version":"V4","data":{"location":"Cloud"}}"#,
                r#"{"data":{"location":"Cloud"},"version":"V4"}"#,
            ),
        ] {
            let child = Nested::new(family);
            for wire in [legacy, named, data_first] {
                let decoded: Nested<ModeVersions> = serde_json::from_str(wire)?;
                assert_eq!(decoded, child);
                assert_eq!(serde_json::to_vec(&decoded)?, named.as_bytes());
            }
        }
        Ok(())
    }

    #[test]
    fn nested_payloads_dispatch_by_version_before_migration() -> anyhow::Result<()> {
        let mode: Nested<ModeVersions> = serde_json::from_str("[1,null]")?;
        assert_eq!(mode.as_ref(), &ModeVersions::V1(ModeV1));
        assert_eq!(mode.curr().location, Location::Local);
        let mode: Nested<ModeVersions> = serde_json::from_str(r#"[2,"Online"]"#)?;
        assert_eq!(mode.as_ref(), &ModeVersions::V2(ModeV2::Online));
        Ok(())
    }

    #[test]
    fn rejects_invalid_nested_headers_shapes_and_misrouted_payloads() {
        for invalid in [
            r#"["V2","Online"]"#,
            r#"[0,"Online"]"#,
            r#"[-1,"Online"]"#,
            r#"[4294967296,"Online"]"#,
            r#"["2","Online"]"#,
            r#"[2.0,"Online"]"#,
            r#"[3,"Online"]"#,
            r#"[5,{"location":"Cloud"}]"#,
            r#"[4,"Online"]"#,
            r#"[2,{"location":"Cloud"}]"#,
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
    fn rejects_unknown_versions_before_reading_malformed_payloads() {
        for wire in ["[3,!", "[5,!"] {
            let result = serde_json::from_str::<Nested<ModeVersions>>(wire);
            assert!(result.is_err_and(|error| error.to_string().starts_with("unknown variant")));
        }
    }

    #[test]
    fn rejects_a_future_tag_even_when_the_payload_shape_matches() {
        assert!(serde_json::from_str::<Nested<LabelVersions>>(r#"[2,"Personal"]"#).is_err());
    }

    #[test]
    fn named_fields_reject_indexes_non_string_tags_and_ambiguous_objects() {
        for invalid in [
            r#"{"version":0,"data":{"location":"Local"}}"#,
            r#"{"data":null,"version":1}"#,
            r#"{"version":2,"data":"Online"}"#,
            r#"{"version":{"V2":null},"data":"Online"}"#,
            r#"{"data":"Online","version":{"V2":null}}"#,
            r#"{"version":null,"data":"Online"}"#,
            r#"{"version":"2","data":"Online"}"#,
            r#"{"version":"V0","data":null}"#,
            r#"{"version":"V3","data":"Online"}"#,
            r#"{"data":"Online","version":"V5"}"#,
            r#"{"version":"V2","data":{"location":"Cloud"}}"#,
            r#"{"version":"V1"}"#,
            r#"{"data":null}"#,
            r#"{"version":"V2","version":"V2","data":"Online"}"#,
            r#"{"data":"Online","version":"V2","version":"V2"}"#,
            r#"{"data":"Online","data":"Offline","version":"V2"}"#,
            r#"{"version":"V2","data":"Online","data":"Offline"}"#,
            r#"{"data":"Online","version":"V2","extra":null}"#,
            "{}",
        ] {
            assert!(
                serde_json::from_str::<Nested<ModeVersions>>(invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn mixed_children_keep_their_original_variant_names() -> anyhow::Result<()> {
        let mixed = r#"{"data":{"mode":[2,"Online"],"label":{"version":"V1","data":"Personal"}},"version":"V1"}"#;
        let profile: Nested<ProfileVersions> = serde_json::from_str(mixed)?;
        assert_eq!(
            serde_json::to_string(&profile)?,
            r#"{"version":"V1","data":{"mode":{"version":"V2","data":"Online"},"label":{"version":"V1","data":"Personal"}}}"#
        );
        assert_eq!(profile.curr().mode.curr().location, Location::Cloud);
        Ok(())
    }

    #[test]
    fn current_children_resolve_even_when_advance_stalls() -> anyhow::Result<()> {
        let stored = r#"[1,{"mode":[2,"Stalled"],"label":[1,"Personal"]}]"#;
        let decoded: Nested<ProfileVersions> = serde_json::from_str(stored)?;
        let profile: ProfileV1 = decoded.curr();
        let mode: ModeV4 = profile.mode.curr();
        let label: LabelV1 = profile.label.curr();
        assert_eq!(mode.location, Location::Stalled);
        assert_eq!(label, LabelV1::Personal);
        Ok(())
    }

    #[test]
    fn selects_the_concrete_current_payload_from_an_older_variant() {
        let mode: ModeV4 = ModeVersions::V2(ModeV2::Online).curr();
        assert_eq!(mode.location, Location::Cloud);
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
