//! Stable release-registry identity for a persisted Rust struct or enum.

use std::any::{TypeId, type_name};
use strum::EnumString;

/// Persistent identity in the format registry, independent of the owning Rust type's name.
#[derive(Clone, Copy, Debug, EnumString, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(test, derive(strum::EnumIter))]
pub enum ObjectId {
    BrowserGenerationState,
    DeviceMode,
    DeviceSigningPublicKey,
    EpochMetadataState,
    EpochVaultName,
    IdentityControlOperation,
    IdentityEvent,
    IdentityMountTarget,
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
            Self::DeviceMode => "device-mode",
            Self::DeviceSigningPublicKey => "device-signing-public-key",
            Self::EpochMetadataState => "epoch-metadata-state",
            Self::EpochVaultName => "epoch-vault-name",
            Self::IdentityControlOperation => "identity-control-operation",
            Self::IdentityEvent => "identity-event",
            Self::IdentityMountTarget => "identity-mount-target",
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
#[derive(Clone, Copy, Debug, EnumString, Eq, PartialEq)]
pub enum ObjectVersion {
    V1_0_0,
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
}
