//! Apply a verified snapshot to the local keyring that already owns this vault or app.
use super::VerifiedVaultReconciliation;
use nook_auth2::{
    AppKeyMembership, DeviceSigningPublicKey, Keyring, KeyringDirectory, KeyringDirectoryRejection,
    KeyringDirectoryResolution, KeyringMember, KeyringVaultDek, KeyringVaultDekEpoch,
    KeyringVaultEventId, KeyringVaultGrantComparison, KeyringVaultGrantReconciliation,
    MultiDeviceError, MultiDeviceResult,
};
use nook_event_log::{EventLookup, SecurityRotationTrigger};

impl VerifiedVaultReconciliation<'_> {
    /// Select the destination only after membership, epoch and key wrapping succeed.
    /// Rejection returns the exact incoming directory, including its selection.
    #[cfg_attr(
        target_pointer_width = "64",
        expect(
            clippy::result_large_err,
            reason = "rejections preserve the complete incoming directory"
        )
    )]
    pub fn import_into_directory(
        &self,
        directory: KeyringDirectory,
    ) -> Result<KeyringDirectoryResolution, KeyringDirectoryRejection> {
        self.import_vault(&directory)
            .map_err(|cause| KeyringDirectoryRejection { directory, cause })
    }

    fn import_vault(
        &self,
        directory: &KeyringDirectory,
    ) -> MultiDeviceResult<KeyringDirectoryResolution> {
        directory.validate()?;
        directory.validate_vault_enrollment(self.app_key(), self.store_id())?;
        let AppKeyMembership::Enrolled(keyring_id) =
            directory.keyring_for_app_key(self.app_key())?
        else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired);
        };
        let record = directory
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == keyring_id)
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: keyring_id.to_string(),
            })?;
        let record = self.reconcile_vault_member(record.clone())?;
        let directory = directory
            .clone()
            .select(&keyring_id)
            .map_err(KeyringDirectoryRejection::into_cause)?
            .replace_selected(record)
            .map_err(KeyringDirectoryRejection::into_cause)?;
        Ok(KeyringDirectoryResolution {
            directory,
            keyring_id,
        })
    }

    fn reconcile_vault_member(&self, mut record: Keyring) -> MultiDeviceResult<Keyring> {
        let members = self.authorized_members(&record)?;
        let key_epoch = KeyringVaultDekEpoch::Known {
            key_epoch: KeyringVaultEventId::try_from(self.key_epoch())?,
            checkpoint: KeyringVaultEventId::try_from(self.checkpoint())?,
        };
        let stored = record
            .vault_deks
            .iter_mut()
            .find(|grant| &grant.store_id == self.store_id());
        if let Some(current) = stored.as_deref() {
            self.require_compatible_epoch(&current.key_epoch)?;
            if let KeyringVaultGrantReconciliation::Current =
                current.compare_grant(KeyringVaultGrantComparison {
                    app_key: self.app_key(),
                    keys: self.keys(),
                    members: &members,
                    key_epoch: &key_epoch,
                })
            {
                return Ok(record);
            }
        }

        let mut grant = KeyringVaultDek {
            store_id: self.store_id().clone(),
            key_epoch,
            secrets_envelopes: Vec::with_capacity(members.len()),
            members_envelopes: Vec::with_capacity(members.len()),
        };
        for member in members {
            let pair = member.seal_vault_keys(self.keys())?;
            grant.secrets_envelopes.push(pair.secrets);
            grant.members_envelopes.push(pair.members);
        }
        match stored {
            Some(current) => *current = grant,
            None => record.vault_deks.push(grant),
        }
        record.control_epoch = record.control_epoch.next();
        Ok(record)
    }

    fn authorized_members(&self, record: &Keyring) -> MultiDeviceResult<Vec<KeyringMember>> {
        let mut members = Vec::new();
        for local in &record.members {
            match self.approved().get(&local.app_id) {
                Some(approved)
                    if approved.member.device_id == local.app_id
                        && approved.member.auth_id == local.auth_id
                        && approved.member.public_key == local.public_key
                        && (local.signing_public_key == DeviceSigningPublicKey::Unavailable
                            || local.signing_public_key == approved.signing_public_key) =>
                {
                    members.push(local.clone());
                }
                Some(_) => {
                    return Err(MultiDeviceError::InvalidDeviceIdentity(
                        "keyring member differs from the verified vault".to_owned(),
                    ));
                }
                // An unapproved app ID cannot claim an active member's auth ID.
                None if self
                    .approved()
                    .values()
                    .any(|entry| entry.member.auth_id == local.auth_id) =>
                {
                    return Err(MultiDeviceError::InvalidMemberId);
                }
                None => {}
            }
        }
        members
            .iter()
            .find(|member| &member.app_id == self.app_key().app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        Ok(members)
    }

    /// Bind the saved epoch to its own signed checkpoint before following the
    /// rotation chain backwards. The first epoch need not itself be an event ID.
    fn require_compatible_epoch(&self, stored: &KeyringVaultDekEpoch) -> MultiDeviceResult<()> {
        let KeyringVaultDekEpoch::Known {
            key_epoch,
            checkpoint,
        } = stored
        else {
            return Ok(());
        };
        let stale = || MultiDeviceError::StaleVaultDekEpoch {
            expected: self.previous_epoch().map_or_else(
                || format!("{}@{}", self.key_epoch(), self.checkpoint()),
                ToString::to_string,
            ),
            actual: format!("{key_epoch}@{checkpoint}"),
        };
        let saved = self.recorded_event(checkpoint).ok_or_else(stale)?;
        let epoch = match self.graph().get(saved) {
            EventLookup::Recorded(event)
                if self.graph().is_ancestor(saved, self.checkpoint())
                    && &KeyringVaultEventId::try_from(&event.body.key_epoch)? == key_epoch =>
            {
                &event.body.key_epoch
            }
            _ => return Err(stale()),
        };
        let mut descendant = self.checkpoint();
        let mut cursor = self.key_epoch();
        while cursor != epoch {
            let trigger = match self.graph().get(cursor) {
                EventLookup::Recorded(trigger)
                    if cursor != descendant
                        && self.graph().is_ancestor(cursor, descendant)
                        && trigger.body.security_rotation_trigger()
                            == SecurityRotationTrigger::DeviceRevoked =>
                {
                    trigger
                }
                _ => return Err(stale()),
            };
            descendant = cursor;
            cursor = &trigger.body.key_epoch;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures_test::SignedVault;
    use nook_auth2::{
        AppKey, DeviceSigningPublicKey, DirectoryOwnedVaultOpening, KeyringCreation,
        KeyringDirectory, KeyringMember, KeyringSelection, KeyringVaultBinding,
        KeyringVaultDekEpoch, KeyringVaultEventId, KeyringVaultKeyOpening, MemberLabelState,
        MultiDeviceError, RecoveryRetirement, StoreId, ValidationError,
    };
    use nook_event_log::EventLookup;

    impl TryFrom<&SignedVault> for KeyringVaultDekEpoch {
        type Error = ValidationError;

        fn try_from(vault: &SignedVault) -> Result<Self, Self::Error> {
            Ok(Self::Known {
                key_epoch: KeyringVaultEventId::try_from(&vault.key_epoch)?,
                checkpoint: KeyringVaultEventId::try_from(&vault.checkpoint)?,
            })
        }
    }

    impl SignedVault {
        fn enrolled_directory(&self) -> anyhow::Result<KeyringDirectory> {
            Ok(KeyringDirectory::empty()
                .create_keyring(KeyringCreation {
                    label: "Personal",
                    app_key: &self.app,
                    member_label: MemberLabelState::Unnamed,
                })?
                .directory)
        }

        fn directory_rejection(
            &self,
            directory: &KeyringDirectory,
        ) -> anyhow::Result<MultiDeviceError> {
            let Err(rejected) = self.verified()?.import_into_directory(directory.clone()) else {
                anyhow::bail!("unexpectedly accepted the vault transition")
            };
            assert_eq!(&rejected.directory, directory);
            Ok(rejected.cause)
        }

        fn assert_current_grant(&self, directory: &KeyringDirectory) -> anyhow::Result<()> {
            let KeyringVaultBinding::Bound(grant) = directory.selected()?.vault_dek(&self.store_id)
            else {
                anyhow::bail!("selected keyring lost its vault")
            };
            assert_eq!(grant.key_epoch, KeyringVaultDekEpoch::try_from(self)?);
            assert_eq!(
                directory.open_vault_dek(KeyringVaultKeyOpening {
                    app_key: &self.app,
                    store_id: self.store_id.clone(),
                })?,
                self.keys
            );
            Ok(())
        }

        fn directory_with_peer(&self, peer: &AppKey) -> anyhow::Result<KeyringDirectory> {
            Ok(self
                .enrolled_directory()?
                .add_selected_member(KeyringMember {
                    app_id: peer.app_id().clone(),
                    auth_id: peer.auth_id(),
                    public_key: peer.public_key(),
                    signing_public_key: DeviceSigningPublicKey::Unavailable,
                    label: MemberLabelState::Unnamed,
                })?)
        }
    }

    #[test]
    fn imported_vault_reuses_keyring_that_owns_app_key() -> anyhow::Result<()> {
        let vault = SignedVault::new()?;
        let directory = vault.enrolled_directory()?;
        let personal = directory.selected()?.keyring_id.clone();
        let first_store = StoreId::generate()?;
        let opened =
            directory.open_or_generate_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
                keyring_id: &personal,
                vault: KeyringVaultKeyOpening {
                    app_key: &vault.app,
                    store_id: first_store.clone(),
                },
            })?;
        let work = opened.directory.create_keyring(KeyringCreation {
            label: "Work",
            app_key: &AppKey::generate()?,
            member_label: MemberLabelState::Unnamed,
        })?;
        let proof = vault.verified()?;
        let imported = proof.import_into_directory(work.directory)?;
        assert_eq!(imported.keyring_id, personal);
        assert_eq!(imported.directory.selected()?.keyring_id, personal);
        assert_eq!(imported.directory.keyrings().len(), 2);
        assert_eq!(imported.directory.selected()?.vault_deks.len(), 2);
        assert_eq!(
            imported
                .directory
                .open_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
                    keyring_id: &personal,
                    vault: KeyringVaultKeyOpening {
                        app_key: &vault.app,
                        store_id: first_store
                    },
                })?,
            opened.keys
        );
        vault.assert_current_grant(&imported.directory)?;
        let retry =
            proof.import_into_directory(imported.directory.clone().select(&work.keyring_id)?)?;
        assert_eq!(retry.directory, imported.directory);
        Ok(())
    }

    #[test]
    fn unbound_retired_and_differently_owned_vaults_cannot_enroll_an_app() -> anyhow::Result<()> {
        let vault = SignedVault::new()?;
        assert!(matches!(
            vault.directory_rejection(&KeyringDirectory::empty())?,
            MultiDeviceError::KeyringEnrollmentRequired
        ));
        let retired = vault.enrolled_directory()?.reset_for_device_recovery(
            RecoveryRetirement::RetireInstallation(vault.app.app_id().clone()),
        );
        assert!(matches!(
            vault.directory_rejection(&retired)?,
            MultiDeviceError::RetiredAppKey
        ));

        let other = AppKey::generate()?;
        let owner = vault
            .enrolled_directory()?
            .create_keyring(KeyringCreation {
                label: "Other",
                app_key: &other,
                member_label: MemberLabelState::Unnamed,
            })?;
        let existing = owner
            .directory
            .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                app_key: &other,
                store_id: vault.store_id.clone(),
            })?;
        assert!(matches!(
            vault.directory_rejection(&existing.directory)?,
            MultiDeviceError::KeyringEnrollmentRequired
        ));
        Ok(())
    }

    #[test]
    fn forged_peer_material_cannot_receive_or_reuse_a_grant() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let peer = AppKey::generate()?;
        vault.approve(&peer)?;
        let directory = vault.directory_with_peer(&peer)?;
        let imported = vault.verified()?.import_into_directory(directory)?;
        let other = AppKey::generate()?;
        let original = imported.directory.selected()?;
        let member = original
            .members
            .iter()
            .find(|member| &member.app_id == peer.app_id())
            .ok_or_else(|| anyhow::anyhow!("expected peer"))?;
        for changed in [
            KeyringMember {
                public_key: other.public_key(),
                ..member.clone()
            },
            KeyringMember {
                auth_id: other.auth_id(),
                ..member.clone()
            },
            KeyringMember {
                app_id: other.app_id().clone(),
                ..member.clone()
            },
            KeyringMember {
                signing_public_key: vault.signing.public_key(),
                ..member.clone()
            },
        ] {
            let mut forged = original.clone();
            let target = forged
                .members
                .iter_mut()
                .find(|entry| &entry.app_id == peer.app_id())
                .ok_or_else(|| anyhow::anyhow!("missing peer"))?;
            *target = changed;
            let tampered = imported
                .directory
                .clone()
                .replace_selected(forged)?
                .clear_selection();
            assert!(matches!(tampered.selection(), KeyringSelection::Empty));
            assert!(matches!(
                vault.directory_rejection(&tampered)?,
                MultiDeviceError::InvalidDeviceIdentity(_) | MultiDeviceError::InvalidMemberId
            ));
        }
        Ok(())
    }

    #[test]
    fn reconciliation_rewraps_pending_keys_then_excludes_a_revoked_member() -> anyhow::Result<()> {
        let mut vault = SignedVault::new()?;
        let peer = AppKey::generate()?;
        vault.approve(&peer)?;
        let pending = vault
            .directory_with_peer(&peer)?
            .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                app_key: &vault.app,
                store_id: vault.store_id.clone(),
            })?;
        let before = pending.directory.selected()?.control_epoch;
        let enrolled = vault.verified()?.import_into_directory(pending.directory)?;
        assert_eq!(enrolled.directory.selected()?.control_epoch, before.next());
        vault.assert_current_grant(&enrolled.directory)?;
        assert_eq!(
            enrolled.directory.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &peer,
                store_id: vault.store_id.clone(),
            })?,
            vault.keys
        );
        vault.revoke(&peer)?;
        let rotated = vault
            .verified()?
            .import_into_directory(enrolled.directory)?;
        vault.assert_current_grant(&rotated.directory)?;
        assert!(
            rotated
                .directory
                .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                    app_key: &peer,
                    store_id: vault.store_id,
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn same_epoch_allows_a_descendant_checkpoint_and_rejects_rollback() -> anyhow::Result<()> {
        let first = SignedVault::new()?;
        let initial = first
            .verified()?
            .import_into_directory(first.enrolled_directory()?)?;
        let mut advanced = first.clone();
        advanced.advance_checkpoint()?;
        assert_eq!(advanced.key_epoch, first.key_epoch);
        let imported = advanced
            .verified()?
            .import_into_directory(initial.directory)?;
        advanced.assert_current_grant(&imported.directory)?;
        let MultiDeviceError::StaleVaultDekEpoch { expected, actual } =
            first.directory_rejection(&imported.directory)?
        else {
            anyhow::bail!("expected rejection of a stale checkpoint")
        };
        assert_eq!(
            expected,
            format!("{}@{}", first.key_epoch, first.checkpoint)
        );
        assert_eq!(
            actual,
            format!("{}@{}", advanced.key_epoch, advanced.checkpoint)
        );
        Ok(())
    }

    #[test]
    fn missed_rotations_from_a_non_event_epoch_require_signed_ancestry() -> anyhow::Result<()> {
        let first = SignedVault::new()?;
        assert!(matches!(
            first.graph.get(&first.key_epoch),
            EventLookup::UnknownEvent
        ));
        let initial = first
            .verified()?
            .import_into_directory(first.enrolled_directory()?)?;
        let mut intermediate = first.clone();
        intermediate.rotate()?;
        let mut latest = intermediate.clone();
        latest.rotate()?;
        let proof = latest.verified()?;
        // Both identifiers exist in this history, but the checkpoint was
        // signed under the initial epoch, before either rotation.
        let mut mismatched = initial.directory.selected()?.clone();
        let grant = mismatched
            .vault_deks
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("expected the initial grant"))?;
        grant.key_epoch = KeyringVaultDekEpoch::Known {
            key_epoch: KeyringVaultEventId::try_from(&intermediate.key_epoch)?,
            checkpoint: KeyringVaultEventId::try_from(&first.checkpoint)?,
        };
        let tampered = initial.directory.clone().replace_selected(mismatched)?;
        assert!(matches!(
            latest.directory_rejection(&tampered)?,
            MultiDeviceError::StaleVaultDekEpoch { .. }
        ));
        let imported = proof.import_into_directory(initial.directory)?;
        latest.assert_current_grant(&imported.directory)?;
        let repeated = proof.import_into_directory(imported.directory.clone())?;
        assert_eq!(repeated.directory, imported.directory);
        let MultiDeviceError::StaleVaultDekEpoch { expected, actual } =
            intermediate.directory_rejection(&imported.directory)?
        else {
            anyhow::bail!("a rotated grant must reject an earlier rotation")
        };
        assert_eq!(expected, first.key_epoch.to_string());
        assert_eq!(
            actual,
            format!("{}@{}", latest.key_epoch, latest.checkpoint)
        );
        assert!(matches!(
            first.directory_rejection(&imported.directory)?,
            MultiDeviceError::StaleVaultDekEpoch { .. }
        ));
        Ok(())
    }
}
