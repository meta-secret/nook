//! Retirement and selection transitions for local keyring recovery.
use super::*;

pub enum RecoveryRetirement {
    RetireInstallation(crate::AppId),
    PreserveRetiredKeys,
}

impl KeyringDirectoryV1 {
    /// Drop directory ownership sealed to an inaccessible installation key.
    /// Encrypted vault storage remains outside this portable record and may be
    /// rebound only after a recovery credential proves access.
    #[must_use]
    pub fn reset_for_device_recovery(mut self, retirement: RecoveryRetirement) -> Self {
        self.keyrings.clear();
        self.selection = KeyringSelection::Empty;
        match retirement {
            RecoveryRetirement::RetireInstallation(app_id) => self.retire_app_id(app_id),
            RecoveryRetirement::PreserveRetiredKeys => self,
        }
    }

    /// Leave known keyrings visible without treating a peer-only keyring as
    /// the local browser's active protection target.
    #[must_use]
    pub fn clear_selection(mut self) -> Self {
        self.selection = KeyringSelection::Empty;
        self
    }

    /// Retire one inaccessible installation key without discarding unrelated
    /// keyrings. A one-member keyring is removed; a multi-member keyring
    /// remains available to its other installations.
    pub fn retire_local_key(
        self,
        request: LocalKeyRetirement<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        match self.admit_local_key_retirement(&request) {
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
            Ok(index) => {
                self.retire_keyring_member(LocalKeyRetirementApplication { index, request })
            }
        }
    }

    fn admit_local_key_retirement(
        &self,
        request: &LocalKeyRetirement<'_>,
    ) -> MultiDeviceResult<usize> {
        self.validate()?;
        let index = self
            .keyrings
            .iter()
            .position(|keyring| &keyring.keyring_id == request.keyring_id)
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: request.keyring_id.to_string(),
            })?;
        self.keyrings
            .get(index)
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: request.keyring_id.to_string(),
            })?
            .require_retiring_member(request.app_id)?;
        Ok(index)
    }

    fn retire_keyring_member(
        mut self,
        retirement: LocalKeyRetirementApplication<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        let LocalKeyRetirementApplication { index, request } = retirement;
        let Some(keyring) = self.keyrings.get(index) else {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::KeyringNotFound {
                    keyring_id: request.keyring_id.to_string(),
                },
            });
        };
        let removing_keyring = keyring.members.len() == 1;
        let directory = if removing_keyring {
            self.keyrings.remove(index);
            self.selection = self
                .keyrings
                .first()
                .map_or(KeyringSelection::Empty, |keyring| {
                    KeyringSelection::Selected(keyring.keyring_id.clone())
                });
            self
        } else {
            self.take_keyring(request.keyring_id)?
                .update(|keyring| keyring.remove_member(request.app_id))?
        };
        Ok(directory.retire_app_id(request.app_id.clone()))
    }

    /// Permanently reject one installation key discovered outside a readable directory.
    #[must_use]
    pub fn retire_app_id(mut self, app_id: crate::AppId) -> Self {
        if !self.retired_app_ids.contains(&app_id) {
            self.retired_app_ids.push(app_id);
        }
        self
    }
}

struct LocalKeyRetirementApplication<'a> {
    index: usize,
    request: LocalKeyRetirement<'a>,
}

impl Keyring {
    fn require_retiring_member(&self, app_id: &crate::AppId) -> MultiDeviceResult<()> {
        if !self.members.iter().any(|member| &member.app_id == app_id) {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "retired app key does not belong to the selected keyring".to_owned(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemberLabelState;
    #[test]
    fn device_recovery_removes_stale_local_ownership() -> anyhow::Result<()> {
        let inaccessible_key = AppKey::generate()?;
        let store_id = crate::StoreId::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &inaccessible_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let keyring_id = resolved_keyring.keyring_id;
        let peer_key = AppKey::generate()?;
        directory = directory.add_selected_member(KeyringMember {
            app_id: peer_key.app_id().clone(),
            auth_id: peer_key.auth_id(),
            public_key: peer_key.public_key(),
            signing_public_key: crate::DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Unnamed,
        })?;
        let opened_keyring =
            directory.open_or_generate_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
                keyring_id: &keyring_id,
                vault: KeyringVaultKeyOpening {
                    app_key: &inaccessible_key,
                    store_id: store_id.clone(),
                },
            })?;
        directory = opened_keyring.directory;

        directory = directory.reset_for_device_recovery(RecoveryRetirement::RetireInstallation(
            inaccessible_key.app_id().clone(),
        ));

        assert!(directory.keyrings().is_empty());
        assert_eq!(directory.selection(), &KeyringSelection::Empty);
        let rejected = match directory.create_keyring(KeyringCreation {
            label: "Stale",
            app_key: &inaccessible_key,
            member_label: MemberLabelState::Unnamed,
        }) {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Rejected keyring transition unexpectedly succeeded"),
        };
        directory = rejected.directory;
        assert!(matches!(rejected.cause, MultiDeviceError::RetiredAppKey));
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Peer",
            app_key: &peer_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let replacement_key = AppKey::generate()?;
        directory.validate_vault_enrollment(&replacement_key, &store_id)?;
        Ok(())
    }

    #[test]
    fn scoped_recovery_preserves_other_local_keyrings() -> anyhow::Result<()> {
        let first_key = AppKey::generate()?;
        let second_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "First",
            app_key: &first_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let first_id = resolved_keyring.keyring_id;
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Second",
            app_key: &second_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let second_id = resolved_keyring.keyring_id;

        directory = directory.retire_local_key(LocalKeyRetirement {
            keyring_id: &second_id,
            app_id: second_key.app_id(),
        })?;

        assert_eq!(directory.keyrings().len(), 1);
        assert_eq!(
            directory
                .keyrings()
                .first()
                .ok_or_else(|| anyhow::anyhow!("first keyring must remain after recovery"))?
                .keyring_id,
            first_id
        );
        assert_eq!(
            directory.selection(),
            &KeyringSelection::Selected(first_id.clone())
        );
        assert!(directory.retired_app_ids().contains(second_key.app_id()));
        let rejected = match directory.create_keyring(KeyringCreation {
            label: "Retired",
            app_key: &second_key,
            member_label: MemberLabelState::Unnamed,
        }) {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Rejected keyring transition unexpectedly succeeded"),
        };
        assert!(matches!(rejected.cause, MultiDeviceError::RetiredAppKey));
        Ok(())
    }

    #[test]
    fn selection_can_be_cleared_without_discarding_peer_only_keyring() -> anyhow::Result<()> {
        let local_key = AppKey::generate()?;
        let peer_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &local_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let keyring_id = resolved_keyring.keyring_id;
        directory = directory.add_selected_member(KeyringMember {
            app_id: peer_key.app_id().clone(),
            auth_id: peer_key.auth_id(),
            public_key: peer_key.public_key(),
            signing_public_key: crate::DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Unnamed,
        })?;
        directory = directory.retire_local_key(LocalKeyRetirement {
            keyring_id: &keyring_id,
            app_id: local_key.app_id(),
        })?;

        directory = directory.clear_selection();

        assert_eq!(directory.keyrings().len(), 1);
        assert_eq!(directory.selection(), &KeyringSelection::Empty);
        directory.validate()?;
        Ok(())
    }
}
