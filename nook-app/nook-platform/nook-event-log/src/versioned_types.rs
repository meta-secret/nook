//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::{
    EpochMetadataState, EpochVaultName, IdentityControlOperation, IdentityEvent,
    IdentityMountTarget, MemberDevice, VaultEvent, VaultOperation,
};
use nook_app_common::{ObjectId, ObjectVersion, Versioned, VersionedObject};

impl Versioned for VaultEvent {
    const ID: ObjectId = ObjectId::VaultEvent;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for IdentityEvent {
    const ID: ObjectId = ObjectId::IdentityEvent;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for VaultOperation {
    const ID: ObjectId = ObjectId::VaultOperation;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for EpochMetadataState {
    const ID: ObjectId = ObjectId::EpochMetadataState;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for EpochVaultName {
    const ID: ObjectId = ObjectId::EpochVaultName;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for IdentityControlOperation {
    const ID: ObjectId = ObjectId::IdentityControlOperation;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for MemberDevice {
    const ID: ObjectId = ObjectId::MemberDevice;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

impl Versioned for IdentityMountTarget {
    const ID: ObjectId = ObjectId::IdentityMountTarget;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<VersionedObject> {
        vec![
            VaultEvent::descriptor(),
            IdentityEvent::descriptor(),
            VaultOperation::descriptor(),
            EpochMetadataState::descriptor(),
            EpochVaultName::descriptor(),
            IdentityControlOperation::descriptor(),
            MemberDevice::descriptor(),
            IdentityMountTarget::descriptor(),
        ]
    }
}
