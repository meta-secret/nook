//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::{
    DeviceSigningPublicKey, LocalIdentityKeyring, RecordTypeDeclaration, RecoveryStrength,
    S3KeyPrefix, WrappedDeviceIdentity,
};
use nook_app_common::{Versioned, VersionedObject};

impl Versioned for LocalIdentityKeyring {
    const ID: &'static str = "local-identity-keyring";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for WrappedDeviceIdentity {
    const ID: &'static str = "wrapped-device-identity";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for DeviceSigningPublicKey {
    const ID: &'static str = "device-signing-public-key";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for RecoveryStrength {
    const ID: &'static str = "recovery-strength";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for S3KeyPrefix {
    const ID: &'static str = "s3-key-prefix";
    const VERSION: &'static str = "1.0.0";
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
