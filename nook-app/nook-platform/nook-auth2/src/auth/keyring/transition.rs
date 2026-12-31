//! Inputs and ownership-bearing outcomes of keyring transitions.
use super::{Keyring, KeyringMember};
use crate::{AppId, AppKey, DeviceSigningPublicKey, MultiDeviceError, StoreId, VaultKeys};

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringRejection {
    pub keyring: Keyring,
    #[source]
    pub cause: MultiDeviceError,
}
impl From<KeyringRejection> for MultiDeviceError {
    fn from(rejected: KeyringRejection) -> Self {
        rejected.cause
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
