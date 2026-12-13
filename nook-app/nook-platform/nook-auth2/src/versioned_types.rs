//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::multi_device_api::VaultMetaRecord;
use crate::{
    DeviceSigningPublicKey, IdentityDirectory, LocalIdentityKeyring, RecordTypeDeclaration,
    RecoveryStrength, S3KeyPrefix, SecretType, WrappedDeviceIdentity,
};
use nook_app_common::{Versioned, VersionedObject};

/// Only the current payload can be registered. The signed scalar has no descriptor.
///
/// ```compile_fail,E0271
/// use nook_app_common::Versioned;
/// use nook_auth2::RecordTypeDeclarationV1;
/// let _ = RecordTypeDeclarationV1::descriptor();
/// ```
///
/// An upgrade cannot reuse its own revision, even through the identity conversion.
///
/// ```compile_fail,E0080
/// use nook_app_common::Versioned;
/// use nook_auth2::RecordTypeDeclarationV1;
/// let _: RecordTypeDeclarationV1 = RecordTypeDeclarationV1::Undeclared.upgrade();
/// ```
///
/// A migration step requires a conversion in the requested direction.
/// The current declaration cannot be downgraded to the signed scalar.
///
/// ```compile_fail,E0277
/// use nook_app_common::Versioned;
/// use nook_auth2::{RecordTypeDeclarationV1, RecordTypeDeclarationV2};
/// let _: RecordTypeDeclarationV1 = RecordTypeDeclarationV2::Undeclared.upgrade();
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
