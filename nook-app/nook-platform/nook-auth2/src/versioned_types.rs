//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::multi_device_api::VaultMetaRecord;
use crate::{
    DeviceSigningPublicKey, IdentityDirectory, LocalIdentityKeyring, RecordTypeDeclaration,
    RecoveryStrength, S3KeyPrefix, SecretType, WrappedDeviceIdentity,
};
use nook_app_common::{Versioned, VersionedObject};

/// Each registered type belongs to one family, even when two objects share
/// the same version number. A history cannot cross that boundary.
///
/// ```compile_fail,E0271
/// use nook_app_common::{History, Initial, Next};
/// use nook_auth2::{RecoveryStrengthV1, SecretTypeV1};
/// type Mixed = Next<Initial<SecretTypeV1>, RecoveryStrengthV1>;
/// const _: () = <Mixed as History>::CHECK;
/// ```
///
/// Repeating the same concrete revision is invalid even though it can
/// be converted to itself and wrapped in its family.
///
/// ```compile_fail,E0080
/// use nook_app_common::{History, Initial, Next};
/// use nook_auth2::RecordTypeDeclarationV1;
/// type Duplicate = Next<Initial<RecordTypeDeclarationV1>, RecordTypeDeclarationV1>;
/// const _: () = <Duplicate as History>::CHECK;
/// ```
///
/// Even an otherwise complete chain of conversions must advance the revision.
///
/// ```compile_fail,E0080
/// use nook_app_common::{
///     Current, Initial, MigrationError, Next, ObjectId, ObjectVersion, VersionFamily, Versioned,
/// };
/// struct First;
/// struct Later;
/// enum Family { First(First), Later(Later) }
/// impl Versioned for First {
///     type Family = Family;
///     const VERSION: ObjectVersion = ObjectVersion::new(2);
/// }
/// impl Versioned for Later {
///     type Family = Family;
///     const VERSION: ObjectVersion = ObjectVersion::new(1);
/// }
/// impl From<First> for Later {
///     fn from(_: First) -> Self { Later }
/// }
/// impl From<Later> for Family {
///     fn from(value: Later) -> Self { Self::Later(value) }
/// }
/// impl TryFrom<Family> for First {
///     type Error = MigrationError;
///     fn try_from(value: Family) -> Result<Self, MigrationError> {
///         match value {
///             Family::First(first) => Ok(first),
///             Family::Later(_) => Err(MigrationError::TargetMismatch {
///                 requested: First::VERSION, actual: Later::VERSION,
///             }),
///         }
///     }
/// }
/// impl VersionFamily for Family {
///     const ID: ObjectId = ObjectId::SecretType;
///     type History = Next<Initial<First>, Later>;
///     fn version(&self) -> ObjectVersion {
///         match self {
///             Self::First(_) => First::VERSION,
///             Self::Later(_) => Later::VERSION,
///         }
///     }
///     fn into_payload(self) -> Result<Current<Self>, MigrationError> {
///         match self {
///             Self::First(first) => Ok(first.into()),
///             Self::Later(later) => Ok(later),
///         }
///     }
/// }
/// const _: () = Family::CHECK;
/// ```
pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<VersionedObject> {
        vec![
            RecordTypeDeclaration::descriptor(),
            SecretType::descriptor(),
            VaultMetaRecord::descriptor(),
            IdentityDirectory::descriptor(),
            LocalIdentityKeyring::descriptor(),
            WrappedDeviceIdentity::descriptor(),
            DeviceSigningPublicKey::descriptor(),
            RecoveryStrength::descriptor(),
            S3KeyPrefix::descriptor(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsify::Tsify;

    #[test]
    fn concrete_rust_revisions_keep_the_public_wire_names() {
        assert!(
            DeviceSigningPublicKey::DECL.contains("export type DeviceSigningPublicKey = string;")
        );
        assert!(RecoveryStrength::DECL.contains("export type RecoveryStrength ="));
        assert!(S3KeyPrefix::DECL.contains("export type S3KeyPrefix ="));
        assert!(SecretType::DECL.contains("export type SecretTypeWire ="));
    }
}
