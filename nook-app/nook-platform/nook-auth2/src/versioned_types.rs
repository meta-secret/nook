//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::{
    DeviceSigningPublicKey, LocalIdentityKeyring, RecordTypeDeclaration, RecoveryStrength,
    S3KeyPrefix, WrappedDeviceIdentity,
};
use nook_app_common::{ObjectId, ObjectVersion, Versioned, VersionedObject};

impl Versioned for LocalIdentityKeyring {
    const ID: ObjectId = ObjectId::LocalIdentityKeyring;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for WrappedDeviceIdentity {
    const ID: ObjectId = ObjectId::WrappedDeviceIdentity;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for DeviceSigningPublicKey {
    const ID: ObjectId = ObjectId::DeviceSigningPublicKey;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for RecoveryStrength {
    const ID: ObjectId = ObjectId::RecoveryStrength;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for S3KeyPrefix {
    const ID: ObjectId = ObjectId::S3KeyPrefix;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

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
