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
