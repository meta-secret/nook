//! Owned keyring transitions preserve the prior usable owner on rejection.
use super::{LocalIdentityKeyring, LocalIdentityKeyringEntryV2};
use crate::{AppId, MultiDeviceError, WrappedDeviceIdentity};

#[cfg(any(test, feature = "legacy-pin-fixtures"))]
impl LocalIdentityKeyringEntryV2 {
    /// Reproduce a released PIN-protected entry for compatibility tests.
    pub fn legacy_pin_fixture(
        identity_id: crate::IdentityId,
        app_key: &crate::AppKey,
        wrapped_app_key: WrappedDeviceIdentity,
        signing_seed: &str,
    ) -> crate::MultiDeviceResult<Self> {
        if !matches!(wrapped_app_key, WrappedDeviceIdentity::Pin(_)) {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "expected a legacy PIN fixture".to_owned(),
            ));
        }
        Self::seal_signing_seed(identity_id, app_key, wrapped_app_key, signing_seed)
    }
}

pub struct WrappedAppKeyReplacement<'a> {
    pub app_id: &'a AppId,
    pub wrapped_app_key: WrappedDeviceIdentity,
}

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringEntryRejection {
    pub entry: LocalIdentityKeyringEntryV2,
    #[source]
    pub cause: MultiDeviceError,
}

impl KeyringEntryRejection {
    pub fn into_cause(self) -> MultiDeviceError {
        self.cause
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringRejection {
    pub keyring: LocalIdentityKeyring,
    #[source]
    pub cause: MultiDeviceError,
}

impl KeyringRejection {
    pub fn into_cause(self) -> MultiDeviceError {
        self.cause
    }
}

#[derive(Debug)]
pub struct RemovedLocalIdentityKey {
    pub keyring: LocalIdentityKeyring,
    pub entry: LocalIdentityKeyringEntryV2,
}
