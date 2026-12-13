//! Inputs and ownership-bearing outcomes of keyring transitions.
use super::{Keyring, KeyringMember, KeyringVaultDekReconciliation};
use crate::{AppId, AppKey, DeviceSigningPublicKey, MultiDeviceError, StoreId, VaultKeys};

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringRejection {
    pub keyring: Keyring,
    #[source]
    pub cause: MultiDeviceError,
}
impl KeyringRejection {
    pub fn into_cause(self) -> MultiDeviceError {
        self.cause
    }
}

pub struct KeyringVaultKeys {
    pub keyring: Keyring,
    pub keys: VaultKeys,
}

pub struct KeyringVaultKeyOpening<'a> {
    pub app_key: &'a AppKey,
    pub store_id: StoreId,
}

pub struct KeyringMemberVaultGrant<'a> {
    pub member: &'a KeyringMember,
    pub keys_by_store: &'a [(StoreId, VaultKeys)],
}

pub struct KeyringMemberSigningUpdate<'a> {
    pub app_id: &'a AppId,
    pub signing_public_key: &'a DeviceSigningPublicKey,
}

pub struct KeyringVaultReconciliation<'a> {
    pub app_key: &'a AppKey,
    pub store_id: &'a StoreId,
    pub reconciliation: &'a KeyringVaultDekReconciliation,
}

pub struct KeyringVaultImport<'a> {
    pub app_key: &'a AppKey,
    pub store_id: StoreId,
    pub reconciliation: &'a KeyringVaultDekReconciliation,
}
