//! Explicit inventory of independently versioned persisted objects owned by this crate.

use crate::{
    CreationRpId, EpochMetadataState, EpochVaultName, IdentityControlOperation, IdentityEvent,
    IdentityMountTarget, IdentityProvenance, MemberDevice, VaultEvent, VaultOperation,
};
use nook_app_common::{Versioned, VersionedObject};

impl Versioned for VaultEvent {
    const ID: &'static str = "vault-event";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for IdentityEvent {
    const ID: &'static str = "identity-event";
    const VERSION: &'static str = "2.0.0";
}

impl Versioned for IdentityProvenance {
    const ID: &'static str = "identity-provenance";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for CreationRpId {
    const ID: &'static str = "creation-rp-id";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for VaultOperation {
    const ID: &'static str = "vault-operation";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for EpochMetadataState {
    const ID: &'static str = "epoch-metadata-state";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for EpochVaultName {
    const ID: &'static str = "epoch-vault-name";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for IdentityControlOperation {
    const ID: &'static str = "identity-control-operation";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for MemberDevice {
    const ID: &'static str = "member-device";
    const VERSION: &'static str = "1.0.0";
}

impl Versioned for IdentityMountTarget {
    const ID: &'static str = "identity-mount-target";
    const VERSION: &'static str = "1.0.0";
}

pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<VersionedObject> {
        vec![
            VaultEvent::descriptor(),
            IdentityEvent::descriptor(),
            IdentityProvenance::descriptor(),
            CreationRpId::descriptor(),
            VaultOperation::descriptor(),
            EpochMetadataState::descriptor(),
            EpochVaultName::descriptor(),
            IdentityControlOperation::descriptor(),
            MemberDevice::descriptor(),
            IdentityMountTarget::descriptor(),
        ]
    }
}
