//! Owned local key store transitions preserve the prior usable owner on rejection.
use super::{LocalKeyStore, LocalKeyStoreEntryV2};
use crate::{AppId, MultiDeviceError, WrappedDeviceIdentity};

pub struct WrappedAppKeyReplacement<'a> {
    pub app_id: &'a AppId,
    pub wrapped_app_key: WrappedDeviceIdentity,
}

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct LocalKeyStoreEntryRejection {
    pub entry: LocalKeyStoreEntryV2,
    #[source]
    pub cause: MultiDeviceError,
}

impl From<LocalKeyStoreEntryRejection> for MultiDeviceError {
    fn from(rejected: LocalKeyStoreEntryRejection) -> Self {
        rejected.cause
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct LocalKeyStoreRejection {
    pub key_store: LocalKeyStore,
    #[source]
    pub cause: MultiDeviceError,
}

impl From<LocalKeyStoreRejection> for MultiDeviceError {
    fn from(rejected: LocalKeyStoreRejection) -> Self {
        rejected.cause
    }
}

#[derive(Debug)]
pub struct RemovedLocalKey {
    pub key_store: LocalKeyStore,
    pub entry: LocalKeyStoreEntryV2,
}
