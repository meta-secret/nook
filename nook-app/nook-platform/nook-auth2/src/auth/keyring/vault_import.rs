//! Vault import and authenticated epoch reconciliation.
use super::super::keyring_dek_grant::KeyringVaultGrantReconciliation;
use super::*;
#[cfg(test)]
use crate::{KeyringVaultBinding, MemberLabelState};

impl Keyring {
    pub fn reconcile_vault_member(
        mut self,
        request: KeyringVaultReconciliation<'_>,
    ) -> Result<Self, KeyringRejection> {
        let KeyringVaultReconciliation {
            app_key,
            store_id,
            reconciliation,
        } = request;
        let result: MultiDeviceResult<()> = (|| {
            let existing = self
                .members
                .iter()
                .find(|member| member.app_id == *app_key.app_id())
                .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
            if matches!(
                existing.binding_to_app_key(app_key),
                KeyringMemberKeyBinding::DifferentKeyMaterial
            ) {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "existing app id has different key material".to_owned(),
                ));
            }
            let vault_dek_index = self
                .vault_deks
                .iter()
                .position(|entry| entry.store_id == *store_id)
                .ok_or_else(|| {
                    MultiDeviceError::InvalidDeviceIdentity(
                        "keyring does not own this vault".to_owned(),
                    )
                })?;
            let vault_dek = self.vault_deks.get(vault_dek_index).ok_or_else(|| {
                MultiDeviceError::InvalidDeviceIdentity(
                    "keyring does not own this vault".to_owned(),
                )
            })?;
            let next_epoch = vault_dek.next_epoch(&reconciliation.epoch_update)?;
            let keys = VaultKeys {
                secrets_key: app_key.decrypt_envelope(&reconciliation.secrets_envelope)?,
                members_key: app_key.decrypt_envelope(&reconciliation.members_envelope)?,
            };
            let authorized_members = self
                .members
                .iter()
                .filter(|member| reconciliation.authorized_auth_ids.contains(&member.auth_id))
                .cloned()
                .collect::<Vec<_>>();
            if !authorized_members
                .iter()
                .any(|member| member.app_id == *app_key.app_id())
            {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "reconciling app key is not authorized for this vault".to_owned(),
                ));
            }
            if vault_dek.reconciliation_with(app_key, &authorized_members, &keys, &next_epoch)
                == KeyringVaultGrantReconciliation::Current
            {
                return Ok(());
            }
            let mut rewrapped =
                KeyringVaultDek::wrap_vault_keys_for_members(WrapVaultKeysForMembersRequest {
                    keys: &keys,
                    members: &authorized_members,
                    store_id: store_id.clone(),
                })?;
            rewrapped.key_epoch = next_epoch;
            if *vault_dek != rewrapped {
                let stored = self.vault_deks.get_mut(vault_dek_index).ok_or_else(|| {
                    MultiDeviceError::InvalidDeviceIdentity(
                        "keyring does not own this vault".to_owned(),
                    )
                })?;
                *stored = rewrapped;
                self.control_epoch = self.control_epoch.next();
            }
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    pub fn import_vault(
        mut self,
        request: KeyringVaultImport<'_>,
    ) -> Result<Self, KeyringRejection> {
        let KeyringVaultImport {
            app_key,
            store_id,
            reconciliation,
        } = request;
        let result: MultiDeviceResult<()> = (|| {
            let existing = self
                .members
                .iter()
                .find(|member| member.app_id == *app_key.app_id())
                .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
            if matches!(
                existing.binding_to_app_key(app_key),
                KeyringMemberKeyBinding::DifferentKeyMaterial
            ) {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "existing app id has different key material".to_owned(),
                ));
            }
            let keys = VaultKeys {
                secrets_key: app_key.decrypt_envelope(&reconciliation.secrets_envelope)?,
                members_key: app_key.decrypt_envelope(&reconciliation.members_envelope)?,
            };
            let authorized_members = self
                .members
                .iter()
                .filter(|member| reconciliation.authorized_auth_ids.contains(&member.auth_id))
                .cloned()
                .collect::<Vec<_>>();
            if !authorized_members
                .iter()
                .any(|member| member.app_id == *app_key.app_id())
            {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "importing app key is not authorized for this vault".to_owned(),
                ));
            }
            let mut vault_dek =
                KeyringVaultDek::wrap_vault_keys_for_members(WrapVaultKeysForMembersRequest {
                    keys: &keys,
                    members: &authorized_members,
                    store_id: store_id,
                })?;
            vault_dek.key_epoch = reconciliation.epoch_update.committed_epoch();
            if matches!(vault_dek.key_epoch, KeyringVaultDekEpoch::PendingCheckpoint) {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "vault import requires a verified checkpoint".to_owned(),
                ));
            }
            self.vault_deks.push(vault_dek);
            self.control_epoch = self.control_epoch.next();
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_dek_observation_cannot_overwrite_rotated_epoch() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let store = StoreId::parse("store_abcdefghijk")?;
        let opened_keyring = keyring.generate_vault_dek(store.clone())?;
        keyring = opened_keyring.keyring;
        let original = opened_keyring.keys;
        let previous = event_id('a')?;
        let current = event_id('b')?;
        let previous_checkpoint = event_id('c')?;
        let current_checkpoint = event_id('d')?;
        let rotated = crate::VaultKeys::generate()?;
        let rotated_reconciliation = reconciliation_for_keys(
            &app_key,
            &rotated,
            KeyringVaultDekEpochUpdate::Rotate {
                previous_key_epoch: previous.clone(),
                previous_checkpoint_ancestors: vec![previous_checkpoint.clone()],
                key_epoch: current.clone(),
                checkpoint: current_checkpoint,
            },
        )?;
        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &rotated_reconciliation,
        })?;
        let reconciled_control_epoch = keyring.control_epoch;
        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &rotated_reconciliation,
        })?;
        assert_eq!(keyring.control_epoch, reconciled_control_epoch);

        let stale = reconciliation_for_keys(
            &app_key,
            &original,
            KeyringVaultDekEpochUpdate::Observe {
                key_epoch: KeyringVaultDekEpoch::Known {
                    key_epoch: previous,
                    checkpoint: previous_checkpoint,
                },
                checkpoint_ancestors: Vec::new(),
            },
        )?;
        let rejected = match keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &stale,
        }) {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Rejected keyring transition unexpectedly succeeded"),
        };
        keyring = rejected.keyring;
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::StaleVaultDekEpoch { .. }
        ));
        assert_eq!(
            keyring.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: store
            })?,
            rotated
        );
        Ok(())
    }

    #[test]
    fn reconciliation_excludes_keyring_member_revoked_from_vault() -> anyhow::Result<()> {
        let active = AppKey::generate()?;
        let revoked = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &active, MemberLabelState::Unnamed)?;
        keyring = keyring.add_member(KeyringMember {
            app_id: revoked.app_id().clone(),
            auth_id: revoked.auth_id(),
            public_key: revoked.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Unnamed,
        })?;
        let store = StoreId::parse("store_abcdefghijk")?;
        let opened_keyring = keyring.generate_vault_dek(store.clone())?;
        keyring = opened_keyring.keyring;
        let rotated = crate::VaultKeys::generate()?;
        let mut reconciliation = reconciliation_for_keys(
            &active,
            &rotated,
            KeyringVaultDekEpochUpdate::Observe {
                key_epoch: KeyringVaultDekEpoch::Known {
                    key_epoch: event_id('e')?,
                    checkpoint: event_id('f')?,
                },
                checkpoint_ancestors: Vec::new(),
            },
        )?;
        reconciliation.authorized_auth_ids = vec![active.auth_id()];

        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &active,
            store_id: &store,
            reconciliation: &reconciliation,
        })?;

        assert_eq!(
            keyring.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &active,
                store_id: store.clone()
            })?,
            rotated
        );
        assert!(
            keyring
                .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                    app_key: &revoked,
                    store_id: store
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn same_dek_epoch_accepts_an_advanced_event_checkpoint() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let store = StoreId::parse("store_abcdefghijk")?;
        let opened_keyring = keyring.generate_vault_dek(store.clone())?;
        keyring = opened_keyring.keyring;
        let keys = opened_keyring.keys;
        let key_epoch = event_id('a')?;
        let first_checkpoint = event_id('b')?;
        let advanced_checkpoint = event_id('c')?;
        let first = reconciliation_for_keys(
            &app_key,
            &keys,
            KeyringVaultDekEpochUpdate::Rotate {
                previous_key_epoch: key_epoch.clone(),
                previous_checkpoint_ancestors: vec![key_epoch.clone()],
                key_epoch: key_epoch.clone(),
                checkpoint: first_checkpoint.clone(),
            },
        )?;
        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &first,
        })?;

        let advanced = reconciliation_for_keys(
            &app_key,
            &keys,
            KeyringVaultDekEpochUpdate::Observe {
                key_epoch: KeyringVaultDekEpoch::Known {
                    key_epoch: key_epoch.clone(),
                    checkpoint: advanced_checkpoint.clone(),
                },
                checkpoint_ancestors: vec![first_checkpoint.clone()],
            },
        )?;
        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &advanced,
        })?;

        let stale = reconciliation_for_keys(
            &app_key,
            &keys,
            KeyringVaultDekEpochUpdate::Observe {
                key_epoch: KeyringVaultDekEpoch::Known {
                    key_epoch: key_epoch.clone(),
                    checkpoint: first_checkpoint,
                },
                checkpoint_ancestors: Vec::new(),
            },
        )?;
        let rejected = match keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &stale,
        }) {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Rejected keyring transition unexpectedly succeeded"),
        };
        keyring = rejected.keyring;
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::StaleVaultDekEpoch { .. }
        ));

        let KeyringVaultBinding::Bound(dek) = keyring.vault_dek(&store) else {
            anyhow::bail!("committed vault binding must remain")
        };
        assert_eq!(
            &dek.key_epoch,
            &KeyringVaultDekEpoch::Known {
                key_epoch,
                checkpoint: advanced_checkpoint,
            }
        );
        Ok(())
    }

    fn reconciliation_for_keys(
        app_key: &AppKey,
        keys: &VaultKeys,
        epoch_update: KeyringVaultDekEpochUpdate,
    ) -> anyhow::Result<KeyringVaultDekReconciliation> {
        Ok(KeyringVaultDekReconciliation {
            secrets_envelope: app_key
                .public_key()
                .seal_bytes(keys.secrets_key.as_str().as_bytes())?,
            members_envelope: app_key
                .public_key()
                .seal_bytes(keys.members_key.as_str().as_bytes())?,
            epoch_update,
            authorized_auth_ids: vec![app_key.auth_id()],
        })
    }

    fn event_id(fill: char) -> anyhow::Result<KeyringVaultEventId> {
        Ok(KeyringVaultEventId::parse(&format!(
            "sha256u:{}",
            fill.to_string().repeat(43)
        ))?)
    }
}
