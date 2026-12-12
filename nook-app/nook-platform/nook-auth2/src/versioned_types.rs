//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::{
    DeviceSigningPublicKey, LocalIdentityKeyring, RecordTypeDeclaration, RecoveryStrength,
    S3KeyPrefix, WrappedDeviceIdentity,
};
use nook_app_common::{Versioned, VersionedObject};

pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<VersionedObject> {
        let mut objects = RecordTypeDeclaration::projection_versioned_types();
        objects.extend([
            LocalIdentityKeyring::descriptor(),
            WrappedDeviceIdentity::descriptor(),
            DeviceSigningPublicKey::descriptor(),
            RecoveryStrength::descriptor(),
            S3KeyPrefix::descriptor(),
        ]);
        objects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretType;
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
