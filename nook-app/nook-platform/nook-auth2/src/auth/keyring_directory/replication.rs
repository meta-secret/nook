//! Apply the replicated keyring control log to the local directory cache.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::HashSet;

use super::{
    AppKeyMembership, KeyringDirectoryRejection, KeyringDirectoryV1, KeyringSelection,
    LocalKeyringLog,
};
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{
    AgeArmoredCiphertext, AppId, AppKey, Keyring, KeyringId, KeyringMember,
    KeyringMemberKeyBinding, KeyringPublicName, KeyringVaultDek, KeyringVaultDekEpoch,
    MemberDekEnvelope, MemberLabelState, PublicKeyringLabel, SealableKeyringName, StoreId,
};

/// This installation's envelopes for one vault at the vault's current epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicatedVaultGrant {
    pub store_id: StoreId,
    pub secrets_envelope: AgeArmoredCiphertext,
    pub members_envelope: AgeArmoredCiphertext,
}

/// Replicated membership and this installation's DEK grants for one keyring.
pub struct ReplicatedKeyringMembership<'a> {
    pub keyring_id: &'a KeyringId,
    pub app_key: &'a AppKey,
    pub members: Vec<KeyringMember>,
    pub revoked: Vec<AppId>,
    pub own_grants: Vec<ReplicatedVaultGrant>,
    pub public_name: &'a KeyringPublicName,
    /// Vaults deleted from the keyring: their cached grants are dropped.
    pub removed_vaults: Vec<StoreId>,
}

/// Rename a local keyring to the replicated keyring that lists its app key.
pub struct ReplicatedKeyringAdoption<'a> {
    pub local_keyring_id: &'a KeyringId,
    pub replicated_keyring_id: &'a KeyringId,
    pub label: AdoptedKeyringLabel<'a>,
}

/// What the adopted keyring is called on this installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdoptedKeyringLabel<'a> {
    /// The local keyring keeps its name: a join request's approver seals the
    /// keyring's name to the joining app.
    Kept,
    /// The name an invite carried replaces the one the local keyring got
    /// before it joined.
    Invited(&'a str),
    /// A private name recovered by opening this keyring’s sealed label.
    Recovered(&'a SealableKeyringName),
    /// The latest explicitly published name from the signed log.
    Published(&'a PublicKeyringLabel),
}

/// A replicated keyring whose log lists this installation's app key, added
/// under the keyring's own id.
pub struct ReplicatedKeyringAddition<'a> {
    /// The keyring's name on this installation.
    pub label: &'a str,
    pub membership: ReplicatedKeyringMembership<'a>,
}

/// One keyring's replicated membership, and the app keys other local
/// keyrings here already list.
struct MembershipMirror<'a, 'b> {
    request: &'a ReplicatedKeyringMembership<'b>,
    listed_elsewhere: &'a HashSet<AppId>,
}

impl Keyring {
    /// Mirror the replicated members. A member another local keyring here
    /// already lists is left out: one key holds one keyring on a browser,
    /// and a key in use here may still be a member of this keyring from a
    /// browser where it holds this one, as when one passkey made both.
    fn apply_replicated_membership(
        &mut self,
        mirror: &MembershipMirror<'_, '_>,
    ) -> MultiDeviceResult<bool> {
        let MembershipMirror {
            request,
            listed_elsewhere,
        } = *mirror;
        let own_app_id = request.app_key.app_id();
        if request.revoked.contains(own_app_id) {
            return Err(MultiDeviceError::AppKeyRevokedFromKeyring {
                keyring_id: self.keyring_id.to_string(),
            });
        }
        let own = self
            .members
            .iter()
            .find(|member| &member.app_id == own_app_id)
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if matches!(
            own.binding_to_app_key(request.app_key),
            KeyringMemberKeyBinding::DifferentKeyMaterial
        ) {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "existing app id has different key material".to_owned(),
            ));
        }
        let mut changed = false;
        let label = request.public_name.display_or(&self.label);
        if self.label != label {
            self.label = label.to_owned();
            changed = true;
        }
        for replicated in request
            .members
            .iter()
            .filter(|member| !listed_elsewhere.contains(&member.app_id))
        {
            match self
                .members
                .iter_mut()
                .find(|member| member.app_id == replicated.app_id)
            {
                Some(local) => {
                    if matches!(
                        local.binding_to_member(replicated),
                        KeyringMemberKeyBinding::DifferentKeyMaterial
                    ) {
                        return Err(MultiDeviceError::InvalidDeviceIdentity(
                            "replicated member has different key material".to_owned(),
                        ));
                    }
                    if local.signing_public_key != replicated.signing_public_key
                        || local.label != replicated.label
                    {
                        local.signing_public_key = replicated.signing_public_key.clone();
                        local.label = replicated.label.clone();
                        changed = true;
                    }
                }
                None => {
                    self.members.push(replicated.clone());
                    changed = true;
                }
            }
        }
        let before = self.members.len();
        self.members
            .retain(|member| !request.revoked.contains(&member.app_id));
        changed |= self.members.len() != before;
        for vault in &mut self.vault_deks {
            let secrets = vault.secrets_envelopes.len();
            let members = vault.members_envelopes.len();
            vault
                .secrets_envelopes
                .retain(|envelope| !request.revoked.contains(&envelope.app_id));
            vault
                .members_envelopes
                .retain(|envelope| !request.revoked.contains(&envelope.app_id));
            changed |= vault.secrets_envelopes.len() != secrets
                || vault.members_envelopes.len() != members;
        }
        let vaults_before = self.vault_deks.len();
        self.vault_deks
            .retain(|vault| !request.removed_vaults.contains(&vault.store_id));
        changed |= self.vault_deks.len() != vaults_before;
        for grant in &request.own_grants {
            if request.removed_vaults.contains(&grant.store_id) {
                continue;
            }
            // A grant must open with this installation's key before it is cached.
            request.app_key.decrypt_envelope(&grant.secrets_envelope)?;
            request.app_key.decrypt_envelope(&grant.members_envelope)?;
            let secrets = MemberDekEnvelope {
                app_id: own_app_id.clone(),
                envelope: grant.secrets_envelope.clone(),
            };
            let members = MemberDekEnvelope {
                app_id: own_app_id.clone(),
                envelope: grant.members_envelope.clone(),
            };
            match self
                .vault_deks
                .iter_mut()
                .find(|vault| vault.store_id == grant.store_id)
            {
                Some(vault) => {
                    // Local reconciliation owns envelopes this installation already
                    // holds; replication only fills a missing grant.
                    let holds = vault
                        .secrets_envelopes
                        .iter()
                        .any(|entry| &entry.app_id == own_app_id)
                        && vault
                            .members_envelopes
                            .iter()
                            .any(|entry| &entry.app_id == own_app_id);
                    if !holds {
                        vault
                            .secrets_envelopes
                            .retain(|entry| &entry.app_id != own_app_id);
                        vault
                            .members_envelopes
                            .retain(|entry| &entry.app_id != own_app_id);
                        vault.secrets_envelopes.push(secrets);
                        vault.members_envelopes.push(members);
                        changed = true;
                    }
                }
                None => {
                    self.vault_deks.push(KeyringVaultDek {
                        store_id: grant.store_id.clone(),
                        key_epoch: KeyringVaultDekEpoch::PendingCheckpoint,
                        secrets_envelopes: vec![secrets],
                        members_envelopes: vec![members],
                    });
                    changed = true;
                }
            }
        }
        if changed {
            self.control_epoch = self.control_epoch.next();
        }
        Ok(changed)
    }
}

impl KeyringDirectoryV1 {
    /// The app keys local keyrings other than `keyring_id` list.
    fn listed_elsewhere(&self, keyring_id: &KeyringId) -> HashSet<AppId> {
        self.keyrings
            .iter()
            .filter(|record| &record.keyring_id != keyring_id)
            .flat_map(|record| record.members.iter().map(|member| member.app_id.clone()))
            .collect()
    }

    /// Cache replicated membership and this installation's own DEK grants.
    pub fn apply_replicated_membership(
        self,
        request: &ReplicatedKeyringMembership<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        let mut candidate = self.clone();
        let listed_elsewhere = self.listed_elsewhere(request.keyring_id);
        let applied: MultiDeviceResult<()> = (|| {
            let record = candidate
                .keyrings
                .iter_mut()
                .find(|record| &record.keyring_id == request.keyring_id)
                .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                    keyring_id: request.keyring_id.to_string(),
                })?;
            record.apply_replicated_membership(&MembershipMirror {
                request,
                listed_elsewhere: &listed_elsewhere,
            })?;
            candidate.validate()
        })();
        match applied {
            Ok(()) => Ok(candidate),
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
        }
    }

    /// Rename a local keyring to the replicated keyring it belongs to.
    pub fn adopt_replicated_keyring(
        self,
        request: &ReplicatedKeyringAdoption<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        let mut candidate = self.clone();
        let adopted: MultiDeviceResult<()> = (|| {
            if candidate
                .keyrings
                .iter()
                .any(|record| &record.keyring_id == request.replicated_keyring_id)
            {
                return Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal {
                    keyring_id: request.replicated_keyring_id.to_string(),
                });
            }
            let record = candidate
                .keyrings
                .iter_mut()
                .find(|record| &record.keyring_id == request.local_keyring_id)
                .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                    keyring_id: request.local_keyring_id.to_string(),
                })?;
            // The storage transaction checks the old log. Recheck the
            // directory read in that transaction too, since a vault or a
            // second member may have arrived since the join was planned.
            if !record.is_fresh_local_keyring(LocalKeyringLog::Empty) {
                return Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring {
                    keyring_id: record.keyring_id.to_string(),
                });
            }
            record.reserved_joins.clear();
            record.keyring_id = request.replicated_keyring_id.clone();
            record.control_epoch = record.control_epoch.next();
            match request.label {
                AdoptedKeyringLabel::Kept => {}
                AdoptedKeyringLabel::Recovered(name) => name.adopt_into(record),
                AdoptedKeyringLabel::Published(name) => {
                    name.as_str().clone_into(&mut record.label);
                }
                AdoptedKeyringLabel::Invited(label) => {
                    let label = label.trim();
                    if label.is_empty() {
                        return Err(MultiDeviceError::KeyringLabelEmpty);
                    }
                    label.clone_into(&mut record.label);
                }
            }
            if candidate.selection == KeyringSelection::Selected(request.local_keyring_id.clone()) {
                candidate.selection =
                    KeyringSelection::Selected(request.replicated_keyring_id.clone());
            }
            candidate.validate()
        })();
        match adopted {
            Ok(()) => Ok(candidate),
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
        }
    }

    /// Add a replicated keyring beside the keyrings already here, under
    /// its own id, with its members and this installation's DEK grants. The
    /// keyring in use stays selected; when none is, the added one is. An
    /// keyring already here, or an app key another local keyring holds,
    /// adds nothing.
    pub fn add_replicated_keyring(
        self,
        request: &ReplicatedKeyringAddition<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        let mut candidate = self.clone();
        let added: MultiDeviceResult<()> = (|| {
            let membership = &request.membership;
            if candidate
                .keyrings
                .iter()
                .any(|record| &record.keyring_id == membership.keyring_id)
            {
                return Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal {
                    keyring_id: membership.keyring_id.to_string(),
                });
            }
            if let AppKeyMembership::Enrolled(keyring_id) =
                candidate.keyring_for_app_key(membership.app_key)?
            {
                return Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring {
                    keyring_id: keyring_id.to_string(),
                });
            }
            let label = request.label.trim();
            if label.is_empty() {
                return Err(MultiDeviceError::KeyringLabelEmpty);
            }
            // The record starts as this app key's own and takes the
            // replicated keyring's id, as adoption renames one.
            let mut record =
                Keyring::create_with_app_key(label, membership.app_key, MemberLabelState::Unnamed)?;
            record.keyring_id = membership.keyring_id.clone();
            record.apply_replicated_membership(&MembershipMirror {
                request: membership,
                listed_elsewhere: &candidate.listed_elsewhere(membership.keyring_id),
            })?;
            candidate.keyrings.push(record);
            if candidate.selection == KeyringSelection::Empty {
                candidate.selection = KeyringSelection::Selected(membership.keyring_id.clone());
            }
            candidate.validate()
        })();
        match added {
            Ok(()) => Ok(candidate),
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DeviceSigningPublicKey, KeyringCreation, KeyringDirectory, KeyringVaultKeyOpening,
        MemberLabelState, VaultKeys,
    };

    fn member(app: &AppKey, label: &str) -> KeyringMember {
        KeyringMember {
            app_id: app.app_id().clone(),
            auth_id: app.auth_id(),
            public_key: app.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Named(label.to_owned()),
        }
    }

    fn grant(
        app: &AppKey,
        store_id: &StoreId,
        keys: &VaultKeys,
    ) -> anyhow::Result<ReplicatedVaultGrant> {
        Ok(ReplicatedVaultGrant {
            store_id: store_id.clone(),
            secrets_envelope: keys.secrets_key.seal_for(&app.public_key())?,
            members_envelope: keys.members_key.seal_for(&app.public_key())?,
        })
    }

    #[test]
    fn replicated_membership_caches_own_grants_and_drops_revoked_members() -> anyhow::Result<()> {
        let phone = AppKey::generate()?;
        let laptop = AppKey::generate()?;
        let tablet = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &phone,
            member_label: MemberLabelState::Unnamed,
        })?;
        let keyring_id = created.keyring_id;
        let directory = created.directory;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;

        let directory = directory.apply_replicated_membership(&ReplicatedKeyringMembership {
            public_name: &KeyringPublicName::Unpublished,
            keyring_id: &keyring_id,
            app_key: &phone,
            members: vec![member(&laptop, "Laptop"), member(&tablet, "Tablet")],
            revoked: Vec::new(),
            own_grants: vec![grant(&phone, &store_id, &keys)?],
            removed_vaults: Vec::new(),
        })?;
        assert_eq!(
            directory.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &phone,
                store_id: store_id.clone(),
            })?,
            keys
        );
        let record = directory.selected()?;
        assert_eq!(record.members.len(), 3);

        let directory = directory.apply_replicated_membership(&ReplicatedKeyringMembership {
            public_name: &KeyringPublicName::Unpublished,
            keyring_id: &keyring_id,
            app_key: &phone,
            members: vec![member(&laptop, "Work laptop")],
            revoked: vec![tablet.app_id().clone()],
            own_grants: Vec::new(),
            removed_vaults: Vec::new(),
        })?;
        let record = directory.selected()?;
        assert!(!record.has_app_id(tablet.app_id()));
        assert!(
            record
                .members
                .iter()
                .any(|entry| entry.label == MemberLabelState::Named("Work laptop".to_owned()))
        );

        // A grant this key cannot open is rejected, and the directory is unchanged.
        let foreign = grant(&laptop, &StoreId::generate()?, &keys)?;
        let rejected =
            directory
                .clone()
                .apply_replicated_membership(&ReplicatedKeyringMembership {
                    public_name: &KeyringPublicName::Unpublished,
                    keyring_id: &keyring_id,
                    app_key: &phone,
                    members: Vec::new(),
                    revoked: Vec::new(),
                    own_grants: vec![foreign],
                    removed_vaults: Vec::new(),
                });
        assert!(rejected.is_err());

        let revoked = directory.apply_replicated_membership(&ReplicatedKeyringMembership {
            public_name: &KeyringPublicName::Unpublished,
            keyring_id: &keyring_id,
            app_key: &phone,
            members: Vec::new(),
            revoked: vec![phone.app_id().clone()],
            own_grants: Vec::new(),
            removed_vaults: Vec::new(),
        });
        assert!(matches!(
            revoked.map_err(KeyringDirectoryRejection::into_cause),
            Err(MultiDeviceError::AppKeyRevokedFromKeyring { .. })
        ));
        Ok(())
    }

    #[test]
    fn a_vault_removed_from_the_keyring_leaves_the_cached_grants() -> anyhow::Result<()> {
        let phone = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &phone,
            member_label: MemberLabelState::Unnamed,
        })?;
        let keyring_id = created.keyring_id;
        let kept = StoreId::generate()?;
        let removed = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let directory =
            created
                .directory
                .apply_replicated_membership(&ReplicatedKeyringMembership {
                    public_name: &KeyringPublicName::Unpublished,
                    keyring_id: &keyring_id,
                    app_key: &phone,
                    members: Vec::new(),
                    revoked: Vec::new(),
                    own_grants: vec![
                        grant(&phone, &kept, &keys)?,
                        grant(&phone, &removed, &keys)?,
                    ],
                    removed_vaults: Vec::new(),
                })?;
        assert_eq!(directory.selected()?.vault_deks.len(), 2);

        // The removal drops the cached grant, and a stale grant for the same
        // vault in the same projection does not restore it.
        let directory = directory.apply_replicated_membership(&ReplicatedKeyringMembership {
            public_name: &KeyringPublicName::Unpublished,
            keyring_id: &keyring_id,
            app_key: &phone,
            members: Vec::new(),
            revoked: Vec::new(),
            own_grants: vec![grant(&phone, &removed, &keys)?],
            removed_vaults: vec![removed.clone()],
        })?;
        let stores = directory
            .selected()?
            .vault_deks
            .iter()
            .map(|vault| vault.store_id.clone())
            .collect::<Vec<_>>();
        assert_eq!(stores, vec![kept]);
        Ok(())
    }

    #[test]
    fn adoption_refuses_a_slot_that_gained_a_vault_or_another_member() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Phone",
            app_key: &app,
            member_label: MemberLabelState::Unnamed,
        })?;
        let replicated = KeyringId::generate()?;
        for (members, own_grants) in [
            (vec![member(&AppKey::generate()?, "Laptop")], Vec::new()),
            (
                Vec::new(),
                vec![grant(&app, &StoreId::generate()?, &VaultKeys::generate()?)?],
            ),
        ] {
            let directory = created.directory.clone().apply_replicated_membership(
                &ReplicatedKeyringMembership {
                    public_name: &KeyringPublicName::Unpublished,
                    keyring_id: &created.keyring_id,
                    app_key: &app,
                    members,
                    revoked: Vec::new(),
                    own_grants,
                    removed_vaults: Vec::new(),
                },
            )?;
            let result = directory
                .clone()
                .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                    local_keyring_id: &created.keyring_id,
                    replicated_keyring_id: &replicated,
                    label: AdoptedKeyringLabel::Kept,
                });
            let Err(rejection) = result else {
                anyhow::bail!("an established keyring was rebound")
            };
            assert_eq!(rejection.directory, directory);
            assert!(matches!(
                rejection.cause,
                MultiDeviceError::AppKeyBelongsToAnotherKeyring { .. }
            ));
        }
        Ok(())
    }

    #[test]
    fn adoption_renames_the_local_keyring_and_keeps_its_selection() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Phone",
            app_key: &app,
            member_label: MemberLabelState::Unnamed,
        })?;
        let local = created.keyring_id;
        let replicated = KeyringId::generate()?;
        let adopted = created
            .directory
            .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                local_keyring_id: &local,
                replicated_keyring_id: &replicated,
                label: AdoptedKeyringLabel::Kept,
            })?;
        assert_eq!(adopted.selected()?.keyring_id, replicated);
        assert_eq!(adopted.selected()?.label, "Phone");
        assert!(adopted.selected()?.has_app_id(app.app_id()));

        let duplicate = adopted.adopt_replicated_keyring(&ReplicatedKeyringAdoption {
            local_keyring_id: &replicated,
            replicated_keyring_id: &replicated,
            label: AdoptedKeyringLabel::Kept,
        });
        assert!(matches!(
            duplicate.map_err(KeyringDirectoryRejection::into_cause),
            Err(MultiDeviceError::ReplicatedKeyringAlreadyLocal { .. })
        ));
        Ok(())
    }

    #[test]
    fn an_invited_adoption_takes_the_name_the_invite_carried() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &app,
            member_label: MemberLabelState::Unnamed,
        })?;
        let local = created.keyring_id;
        let replicated = KeyringId::generate()?;
        let adopted =
            created
                .directory
                .clone()
                .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                    local_keyring_id: &local,
                    replicated_keyring_id: &replicated,
                    label: AdoptedKeyringLabel::Invited(" S3 keyring "),
                })?;
        assert_eq!(adopted.selected()?.keyring_id, replicated);
        assert_eq!(adopted.selected()?.label, "S3 keyring");

        let unnamed = created
            .directory
            .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                local_keyring_id: &local,
                replicated_keyring_id: &replicated,
                label: AdoptedKeyringLabel::Invited("  "),
            });
        assert!(matches!(
            unnamed.map_err(KeyringDirectoryRejection::into_cause),
            Err(MultiDeviceError::KeyringLabelEmpty)
        ));
        Ok(())
    }

    /// A replicated keyring listing `app` beside a phone, with one vault.
    fn addition<'a>(
        keyring_id: &'a KeyringId,
        app: &'a AppKey,
        phone: &AppKey,
        vault: (&StoreId, &VaultKeys),
    ) -> anyhow::Result<ReplicatedKeyringAddition<'a>> {
        let (store_id, keys) = vault;
        Ok(ReplicatedKeyringAddition {
            label: "Family",
            membership: ReplicatedKeyringMembership {
                public_name: &KeyringPublicName::Unpublished,
                keyring_id,
                app_key: app,
                members: vec![member(app, "Laptop"), member(phone, "Phone")],
                revoked: Vec::new(),
                own_grants: vec![grant(app, store_id, keys)?],
                removed_vaults: Vec::new(),
            },
        })
    }

    #[test]
    fn a_replicated_keyring_is_added_beside_the_one_in_use_under_its_own_id() -> anyhow::Result<()>
    {
        let personal_key = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &personal_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        let personal = created.keyring_id;
        let family = KeyringId::generate()?;
        let laptop = AppKey::generate()?;
        let phone = AppKey::generate()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;

        let directory = created.directory.add_replicated_keyring(&addition(
            &family,
            &laptop,
            &phone,
            (&store_id, &keys),
        )?)?;

        assert_eq!(directory.selected()?.keyring_id, personal);
        let added = directory
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == family)
            .ok_or_else(|| anyhow::anyhow!("the keyring is added under its own id"))?;
        assert_eq!(added.label, "Family");
        assert!(added.has_app_id(laptop.app_id()) && added.has_app_id(phone.app_id()));
        assert_eq!(
            directory.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &laptop,
                store_id,
            })?,
            keys
        );
        Ok(())
    }

    #[test]
    fn a_key_in_use_that_is_a_member_of_the_added_keyring_stays_with_its_own() -> anyhow::Result<()>
    {
        // One passkey's key holds Personal here and is a member of Family,
        // which another browser holds with it. Family comes here under a
        // new key of its own.
        let passkey_key = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &passkey_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        let personal = created.keyring_id;
        let family = KeyringId::generate()?;
        let family_key = AppKey::generate()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;

        let directory = created.directory.add_replicated_keyring(&addition(
            &family,
            &family_key,
            &passkey_key,
            (&store_id, &keys),
        )?)?;
        let directory = directory.apply_replicated_membership(&ReplicatedKeyringMembership {
            public_name: &KeyringPublicName::Unpublished,
            keyring_id: &family,
            app_key: &family_key,
            members: vec![
                member(&family_key, "This browser"),
                member(&passkey_key, "Other browser"),
            ],
            revoked: Vec::new(),
            own_grants: Vec::new(),
            removed_vaults: Vec::new(),
        })?;

        let added = directory
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == family)
            .ok_or_else(|| anyhow::anyhow!("the keyring is added under its own id"))?;
        assert!(added.has_app_id(family_key.app_id()));
        assert!(!added.has_app_id(passkey_key.app_id()));
        assert_eq!(
            directory.keyring_for_app_key(&passkey_key)?,
            AppKeyMembership::Enrolled(personal)
        );
        assert_eq!(
            directory.keyring_for_app_key(&family_key)?,
            AppKeyMembership::Enrolled(family)
        );
        Ok(())
    }

    #[test]
    fn the_keyring_added_to_an_empty_directory_is_the_one_in_use() -> anyhow::Result<()> {
        let family = KeyringId::generate()?;
        let laptop = AppKey::generate()?;
        let keys = VaultKeys::generate()?;

        let directory = KeyringDirectory::empty().add_replicated_keyring(&addition(
            &family,
            &laptop,
            &AppKey::generate()?,
            (&StoreId::generate()?, &keys),
        )?)?;

        assert_eq!(directory.selected()?.keyring_id, family);
        Ok(())
    }

    #[test]
    fn a_keyring_already_here_or_a_key_another_keyring_holds_adds_nothing() -> anyhow::Result<()> {
        let personal_key = AppKey::generate()?;
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &personal_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        let family = KeyringId::generate()?;
        let laptop = AppKey::generate()?;
        let phone = AppKey::generate()?;
        let keys = VaultKeys::generate()?;
        let directory = created.directory.add_replicated_keyring(&addition(
            &family,
            &laptop,
            &phone,
            (&StoreId::generate()?, &keys),
        )?)?;

        let again = directory.clone().add_replicated_keyring(&addition(
            &family,
            &laptop,
            &phone,
            (&StoreId::generate()?, &keys),
        )?);
        let Err(again) = again else {
            anyhow::bail!("the same keyring was added twice");
        };
        assert_eq!(again.directory, directory);
        assert!(matches!(
            again.cause,
            MultiDeviceError::ReplicatedKeyringAlreadyLocal { .. }
        ));

        let other = KeyringId::generate()?;
        let held = directory.clone().add_replicated_keyring(&addition(
            &other,
            &personal_key,
            &phone,
            (&StoreId::generate()?, &keys),
        )?);
        assert!(matches!(
            held.map_err(KeyringDirectoryRejection::into_cause),
            Err(MultiDeviceError::AppKeyBelongsToAnotherKeyring { .. })
        ));
        Ok(())
    }
}
