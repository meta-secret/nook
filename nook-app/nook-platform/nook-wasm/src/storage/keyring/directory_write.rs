//! Ownership returned by a successful keyring-directory persistence operation.
use nook_auth2::KeyringDirectoryV1;
use nook_core::KeyringDirectory;

pub(crate) struct KeyringDirectoryWrite<T> {
    pub(crate) directory: KeyringDirectory,
    pub(crate) value: T,
}
impl From<KeyringDirectoryV1> for KeyringDirectoryWrite<()> {
    fn from(directory: KeyringDirectoryV1) -> Self {
        Self {
            directory,
            value: (),
        }
    }
}
impl From<nook_core::KeyringDirectoryResolution> for KeyringDirectoryWrite<nook_core::KeyringId> {
    fn from(resolved: nook_core::KeyringDirectoryResolution) -> Self {
        Self {
            directory: resolved.directory,
            value: resolved.keyring_id,
        }
    }
}
impl From<nook_core::KeyringDirectoryVaultKeys> for KeyringDirectoryWrite<nook_core::VaultKeys> {
    fn from(opened: nook_core::KeyringDirectoryVaultKeys) -> Self {
        Self {
            directory: opened.directory,
            value: opened.keys,
        }
    }
}
