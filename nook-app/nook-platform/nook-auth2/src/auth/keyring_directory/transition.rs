//! Directory ownership while a keyring record undergoes a consuming transition.
use super::{KeyringDirectory, KeyringDirectoryV1, KeyringSelection};
use crate::MemberLabelState;
use crate::{
    AppId, AppKey, Keyring, KeyringId, KeyringMemberSigningUpdate, KeyringRejection,
    KeyringVaultKeys, MultiDeviceError, VaultKeys,
};

#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringDirectoryRejection {
    pub directory: KeyringDirectory,
    #[source]
    pub cause: MultiDeviceError,
}
impl From<KeyringDirectoryRejection> for MultiDeviceError {
    fn from(rejected: KeyringDirectoryRejection) -> Self {
        rejected.cause
    }
}

pub struct KeyringCreation<'a> {
    pub label: &'a str,
    pub app_key: &'a AppKey,
    pub member_label: MemberLabelState,
}

pub struct KeyringDirectoryResolution {
    pub directory: KeyringDirectory,
    pub keyring_id: KeyringId,
}

pub struct KeyringDirectoryVaultKeys {
    pub directory: KeyringDirectory,
    pub keys: VaultKeys,
}

pub(super) struct DetachedKeyring {
    directory: KeyringDirectory,
    index: usize,
    record: Keyring,
}

impl KeyringDirectoryV1 {
    pub(super) fn take_keyring(
        mut self,
        keyring_id: &KeyringId,
    ) -> Result<DetachedKeyring, KeyringDirectoryRejection> {
        let Some(index) = self
            .keyrings
            .iter()
            .position(|record| &record.keyring_id == keyring_id)
        else {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::KeyringNotFound {
                    keyring_id: keyring_id.clone(),
                },
            });
        };
        let record = self.keyrings.remove(index);
        Ok(DetachedKeyring {
            directory: self,
            index,
            record,
        })
    }
}

/// A sole member leaves no record behind. A shared keyring must first
/// remove the retiring member's two grants from each vault.
enum Retirement {
    LastInstallation {
        remaining: KeyringDirectory,
        app_id: AppId,
    },
    Shared {
        owner: DetachedKeyring,
        app_id: AppId,
    },
}

impl Retirement {
    fn commit(self) -> Result<KeyringDirectory, KeyringDirectoryRejection> {
        match self {
            Self::LastInstallation {
                mut remaining,
                app_id,
            } => {
                remaining.selection = remaining
                    .keyrings
                    .first()
                    .map_or(KeyringSelection::Empty, |keyring| {
                        KeyringSelection::Selected(keyring.keyring_id.clone())
                    });
                Ok(remaining.retire_app_id(app_id))
            }
            Self::Shared { owner, app_id } => {
                let remaining = owner.update(|record| record.remove_member(&app_id))?;
                Ok(remaining.retire_app_id(app_id))
            }
        }
    }
}

impl DetachedKeyring {
    pub(super) fn retire(
        self,
        app_id: &AppId,
    ) -> Result<KeyringDirectory, KeyringDirectoryRejection> {
        let Some(member) = self
            .record
            .members
            .iter()
            .find(|member| &member.app_id == app_id)
        else {
            let Self {
                mut directory,
                index,
                record,
            } = self;
            directory.keyrings.insert(index, record);
            return Err(KeyringDirectoryRejection {
                directory,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "retired app key does not belong to the selected keyring".to_owned(),
                ),
            });
        };
        let app_id = member.app_id.clone();
        match self.record.members.as_slice() {
            [_] => Retirement::LastInstallation {
                remaining: self.directory,
                app_id,
            },
            _ => Retirement::Shared {
                owner: self,
                app_id,
            },
        }
        .commit()
    }

    pub(super) fn update<F>(
        self,
        operation: F,
    ) -> Result<KeyringDirectory, KeyringDirectoryRejection>
    where
        F: FnOnce(Keyring) -> Result<Keyring, KeyringRejection>,
    {
        let Self {
            mut directory,
            index,
            record,
        } = self;
        match operation(record) {
            Ok(record) => {
                directory.keyrings.insert(index, record);
                Ok(directory)
            }
            Err(rejected) => {
                directory.keyrings.insert(index, rejected.keyring);
                Err(KeyringDirectoryRejection {
                    directory,
                    cause: rejected.cause,
                })
            }
        }
    }

    pub(super) fn open_keys<F>(
        self,
        operation: F,
    ) -> Result<KeyringDirectoryVaultKeys, KeyringDirectoryRejection>
    where
        F: FnOnce(Keyring) -> Result<KeyringVaultKeys, KeyringRejection>,
    {
        let Self {
            mut directory,
            index,
            record,
        } = self;
        match operation(record) {
            Ok(opened) => {
                directory.keyrings.insert(index, opened.keyring);
                Ok(KeyringDirectoryVaultKeys {
                    directory,
                    keys: opened.keys,
                })
            }
            Err(rejected) => {
                directory.keyrings.insert(index, rejected.keyring);
                Err(KeyringDirectoryRejection {
                    directory,
                    cause: rejected.cause,
                })
            }
        }
    }
}

pub struct DirectoryMemberSigningUpdate<'a> {
    pub keyring_id: &'a KeyringId,
    pub member: KeyringMemberSigningUpdate<'a>,
}

pub struct DirectoryOwnedVaultOpening<'a> {
    pub keyring_id: &'a KeyringId,
    pub vault: crate::KeyringVaultKeyOpening<'a>,
}

pub struct LocalKeyRetirement<'a> {
    pub keyring_id: &'a KeyringId,
    pub app_id: &'a crate::AppId,
}
