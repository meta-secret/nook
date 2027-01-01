//! Portable policy between the replicated keyring control log, the local
//! keyring directory, and the vault event logs a keyring owns.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::VaultResult;
use nook_auth2::{
    AppId, AppKey, AuthKeyId, KeyringDirectory, KeyringId, KeyringMember, KeyringPublicName,
    MemberLabelState, MultiDeviceResult, ReplicatedVaultGrant, SealableKeyringName, StoreId,
};
use nook_event_log::{
    KeyringControlMember, KeyringControlOperation, KeyringControlState, KeyringMemberKeys,
    KeyringResealing, KeyringVaultDekLookup, VaultAuthorizedRoster,
};

/// Replicated membership expressed in local directory terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicatedMembershipProjection {
    pub members: Vec<KeyringMember>,
    pub revoked: Vec<AppId>,
    pub own_grants: Vec<ReplicatedVaultGrant>,
    /// Vaults deleted from the keyring everywhere.
    pub removed_vaults: Vec<StoreId>,
}

impl ReplicatedMembershipProjection {
    /// A tombstone can retire local data only when the same keyring held
    /// the vault here before this update and no other local keyring holds it.
    #[must_use]
    pub fn locally_owned_removals(
        &self,
        directory: &KeyringDirectory,
        keyring_id: &KeyringId,
    ) -> Vec<StoreId> {
        self.removed_vaults
            .iter()
            .filter(|id| {
                let mut owners = directory
                    .keyrings()
                    .iter()
                    .filter(|record| record.owns_vault(id));
                matches!(owners.next(), Some(record) if &record.keyring_id == keyring_id)
                    && owners.next().is_none()
            })
            .cloned()
            .collect()
    }
}

/// Converts one keyring projection for one local installation.
pub struct ReplicatedMembershipRequest<'a> {
    pub state: &'a KeyringControlState,
    pub app_key: &'a AppKey,
}

impl ReplicatedMembershipRequest<'_> {
    fn local_member(keys: &KeyringMemberKeys) -> MultiDeviceResult<KeyringMember> {
        Ok(KeyringMember {
            app_id: keys.app_id.clone(),
            auth_id: keys.encryption_public_key.auth_id()?,
            public_key: keys.encryption_public_key.clone(),
            signing_public_key: keys.signing_public_key.clone(),
            label: MemberLabelState::from(&keys.label),
        })
    }

    /// Members, revocations, and this installation's envelope for each vault's
    /// current key epoch. A vault without a current envelope is omitted.
    pub fn project(&self) -> MultiDeviceResult<ReplicatedMembershipProjection> {
        // A recovery passphrase is a member on no device: the local directory
        // lists app keys only.
        let members = self
            .state
            .app_members()
            .map(|(member, _)| Self::local_member(&member.keys))
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        let own_grants = self
            .state
            .vaults
            .iter()
            .filter_map(|vault| match vault.current_dek_for(self.app_key.app_id()) {
                KeyringVaultDekLookup::Granted(dek) => Some(ReplicatedVaultGrant {
                    store_id: vault.store_id.clone(),
                    secrets_envelope: dek.secrets_key_ciphertext.clone(),
                    members_envelope: dek.members_key_ciphertext.clone(),
                }),
                KeyringVaultDekLookup::NotGranted => None,
            })
            .collect();
        Ok(ReplicatedMembershipProjection {
            members,
            revoked: self.state.revoked.clone(),
            own_grants,
            removed_vaults: self.state.removed_vaults.clone(),
        })
    }
}

/// How this installation relates to a replicated keyring found on a mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicatedKeyringStanding {
    ActiveMember,
    Revoked,
    PendingJoin,
    NotListed,
}

/// Preserve the matching member until a signer check consumes the evidence.
/// The public standing projects just the status a mount needs to display.
pub(super) enum InstallationStanding<'a> {
    Active(&'a KeyringControlMember),
    Revoked,
    Pending,
    Denied,
    NotListed,
}

pub(super) struct InstallationLookup<'a> {
    pub(super) state: &'a KeyringControlState,
    pub(super) app_id: &'a AppId,
}

impl<'a> From<InstallationLookup<'a>> for InstallationStanding<'a> {
    fn from(InstallationLookup { state, app_id }: InstallationLookup<'a>) -> Self {
        match state
            .app_members()
            .find(|(app, _)| &app.keys.app_id == app_id)
        {
            Some((member, _)) => Self::Active(member),
            None if state.revoked.contains(app_id) => Self::Revoked,
            None => match state.pending_join(app_id) {
                Some(_) => Self::Pending,
                None if state.denied_joins.contains(app_id) => Self::Denied,
                None => Self::NotListed,
            },
        }
    }
}

impl ReplicatedKeyringStanding {
    #[must_use]
    pub fn of(state: &KeyringControlState, app_id: &AppId) -> Self {
        match InstallationStanding::from(InstallationLookup { state, app_id }) {
            InstallationStanding::Active(_) => Self::ActiveMember,
            InstallationStanding::Revoked => Self::Revoked,
            InstallationStanding::Pending => Self::PendingJoin,
            InstallationStanding::Denied | InstallationStanding::NotListed => Self::NotListed,
        }
    }
}

/// Vault actors the keyring revoked that a vault still authorizes. Each must
/// be revoked from that vault before its next write.
pub struct VaultRevocationDue<'a> {
    pub state: &'a KeyringControlState,
    pub vault_roster: &'a VaultAuthorizedRoster,
}

impl VaultRevocationDue<'_> {
    pub fn auth_ids(&self) -> MultiDeviceResult<Vec<AuthKeyId>> {
        let mut due = self
            .vault_roster
            .members
            .iter()
            .filter(|member| self.state.revoked.contains(&member.device_id))
            .map(|member| member.encryption_public_key.auth_id())
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        due.sort();
        due.dedup();
        Ok(due)
    }
}

/// A vault at its own current key epoch, checked against the members the
/// keyring revoked. A revoked member that held this epoch's DEK can read
/// whatever the vault writes under it, even when it is on no vault roster: a
/// recovery passphrase never is, and an app may never have opened the vault.
pub struct VaultRevokedHolders<'a> {
    pub state: &'a KeyringControlState,
    pub store_id: &'a StoreId,
    /// The vault's own current key epoch.
    pub key_epoch: &'a nook_event_log::EventId,
}

/// Whether a vault must rotate for a revoked member that holds its DEK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultHolderRotation {
    /// No revoked member holds the current epoch's DEK.
    NotDue,
    /// Rotate before the next write. One rotation leaves every revoked holder
    /// without the new epoch's DEK; `app_id` is the one the rotation names.
    Due { app_id: AppId },
}

impl VaultRevokedHolders<'_> {
    #[must_use]
    pub fn rotation(&self) -> VaultHolderRotation {
        self.state
            .vault(self.store_id)
            .and_then(|vault| vault.revoked_holders(self.key_epoch).first())
            .map_or(VaultHolderRotation::NotDue, |app_id| {
                VaultHolderRotation::Due {
                    app_id: app_id.clone(),
                }
            })
    }
}

/// Whether the keyring log already carries a vault at the vault's epoch.
pub struct KeyringVaultEpochStatus<'a> {
    pub state: &'a KeyringControlState,
    pub store_id: &'a StoreId,
    pub key_epoch: &'a nook_event_log::EventId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringVaultEpochAction {
    Register,
    Rewrap,
    Current,
}

impl KeyringVaultEpochStatus<'_> {
    /// Register an unknown vault; rewrap when the epoch moved or an active
    /// member holds no envelope for it.
    #[must_use]
    pub fn action(&self) -> KeyringVaultEpochAction {
        let Some(vault) = self.state.vault(self.store_id) else {
            return KeyringVaultEpochAction::Register;
        };
        if &vault.current_key_epoch != self.key_epoch
            || !self
                .state
                .members_missing_current_dek(self.store_id)
                .is_empty()
        {
            KeyringVaultEpochAction::Rewrap
        } else {
            KeyringVaultEpochAction::Current
        }
    }
}

/// Whether every member can read the keyring's name in its control log.
pub struct KeyringNameStatus<'a> {
    pub state: &'a KeyringControlState,
    pub app_key: &'a AppKey,
    /// The keyring's name on this device, used only while the log has none.
    pub name: &'a str,
}

impl KeyringNameStatus<'_> {
    /// The naming to append, if any. The name already in the log wins: this
    /// device only re-seals it for members that cannot read it. A log no
    /// member has named takes this device's name. A device that cannot read
    /// the log's name leaves it to a member that can, so devices never
    /// overwrite each other's name.
    pub fn naming(&self) -> VaultResult<Option<KeyringControlOperation>> {
        if matches!(self.state.public_name, KeyringPublicName::Published(_))
            || self.state.member(self.app_key.app_id()).is_none()
        {
            return Ok(None);
        }
        let name = match self.state.sealed_name_for(self.app_key.app_id()) {
            Some(_)
                if self
                    .state
                    .members
                    .iter()
                    .all(|member| self.state.sealed_name_for(&member.keys.app_id).is_some()) =>
            {
                return Ok(None);
            }
            Some(sealed) => SealableKeyringName::try_from(self.app_key.open_utf8(sealed)?),
            None if self.state.sealed_name.is_empty() => SealableKeyringName::try_from(self.name),
            None => return Ok(None),
        };
        let Ok(name) = name else {
            return Ok(None);
        };
        Ok(Some(
            self.state
                .resealing_operation(KeyringResealing::Members(&name))?,
        ))
    }
}

/// What deleting a vault everywhere does for one keyring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultDeletionPlan {
    /// Record the removal in the keyring log; every device drops its copy.
    RecordRemoval,
    /// The keyring never registered the vault (or already removed it): only
    /// this browser's copy goes.
    LocalOnly,
    /// The vault is open in this session; it must be closed first.
    RefuseOpen,
}

/// Decides how one vault is deleted everywhere.
pub struct VaultDeletionRequest<'a> {
    pub state: &'a KeyringControlState,
    pub store_id: &'a StoreId,
    /// The vault open in this session, if any.
    pub open_store_id: Option<&'a StoreId>,
}

impl VaultDeletionRequest<'_> {
    #[must_use]
    pub fn plan(&self) -> VaultDeletionPlan {
        if self.open_store_id == Some(self.store_id) {
            return VaultDeletionPlan::RefuseOpen;
        }
        if self.state.vault(self.store_id).is_some() {
            VaultDeletionPlan::RecordRemoval
        } else {
            VaultDeletionPlan::LocalOnly
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        KeyringApprovalRequest, KeyringControlLog, KeyringControlOperation, KeyringControlSnapshot,
        KeyringControlSnapshotRequest, KeyringControlStanding, KeyringEvent, KeyringEventSigning,
        KeyringGenesisRequest, KeyringVaultRegistration, OpenedVaultDek, SigningIdentity,
        VaultRosterMember,
    };
    use nook_auth2::KeyringId;
    use nook_auth2::{IsoTimestamp, MemberLabel, VaultKeys};
    use nook_event_log::EventId;

    struct Member {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Member {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate()?,
                signer: SigningIdentity::generate()?.0,
            })
        }

        fn keys(&self, label: &str) -> KeyringMemberKeys {
            KeyringMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: self.signer.public_key(),
                label: MemberLabel::from(label.to_owned()),
            }
        }
    }

    struct Scenario {
        founder: Member,
        joiner: Member,
        store_id: StoreId,
        keys: VaultKeys,
        epoch: EventId,
        log: KeyringControlLog,
    }

    impl Scenario {
        fn approved() -> anyhow::Result<Self> {
            let founder = Member::new()?;
            let joiner = Member::new()?;
            let at = IsoTimestamp::parse("2026-10-12T00:00:00Z")?;
            let keyring_id = KeyringId::generate()?;
            let store_id = StoreId::generate()?;
            let keys = VaultKeys::generate()?;
            let epoch = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
            let founder_signing = KeyringEventSigning {
                signing_key: founder.signer.signing_key(),
                created_at: &at,
            };
            let mut log = KeyringControlLog::new(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: founder.keys("Laptop"),
                    signing: KeyringEventSigning {
                        signing_key: founder.signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let register = KeyringControlState::project(&log)?.vault_registration_operation(
                KeyringVaultRegistration {
                    dek: OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    },
                },
            )?;
            log = log
                .clone()
                .insert(log.build_append(vec![register], &founder_signing)?)?
                .log;
            let request = log.build_append(
                vec![KeyringControlOperation::MemberJoinRequested {
                    member: joiner.keys("Phone"),
                }],
                &KeyringEventSigning {
                    signing_key: joiner.signer.signing_key(),
                    created_at: &at,
                },
            )?;
            log = log.insert(request)?.log;
            let approve = KeyringControlState::project(&log)?.approval_operation(
                &KeyringApprovalRequest {
                    app_id: joiner.app.app_id(),
                    vaults: &[OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    }],
                },
            )?;
            log = log
                .clone()
                .insert(log.build_append(vec![approve], &founder_signing)?)?
                .log;
            Ok(Self {
                founder,
                joiner,
                store_id,
                keys,
                epoch,
                log,
            })
        }
    }

    #[test]
    fn approved_joiner_receives_members_and_its_own_vault_grant() -> anyhow::Result<()> {
        let scenario = Scenario::approved()?;
        let state = KeyringControlState::project(&scenario.log)?;
        let projection = ReplicatedMembershipRequest {
            state: &state,
            app_key: &scenario.joiner.app,
        }
        .project()?;
        assert_eq!(projection.members.len(), 2);
        let [grant] = projection.own_grants.as_slice() else {
            anyhow::bail!("the joiner holds exactly one vault grant");
        };
        assert_eq!(grant.store_id, scenario.store_id);
        assert_eq!(
            scenario
                .joiner
                .app
                .decrypt_envelope(&grant.secrets_envelope)?,
            scenario.keys.secrets_key
        );
        assert_eq!(
            KeyringVaultEpochStatus {
                state: &state,
                store_id: &scenario.store_id,
                key_epoch: &scenario.epoch,
            }
            .action(),
            KeyringVaultEpochAction::Current
        );
        let rotated = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        assert_eq!(
            KeyringVaultEpochStatus {
                state: &state,
                store_id: &scenario.store_id,
                key_epoch: &rotated,
            }
            .action(),
            KeyringVaultEpochAction::Rewrap
        );
        assert_eq!(
            KeyringVaultEpochStatus {
                state: &state,
                store_id: &StoreId::generate()?,
                key_epoch: &rotated,
            }
            .action(),
            KeyringVaultEpochAction::Register
        );
        Ok(())
    }

    #[test]
    fn the_log_name_wins_and_reaches_every_member() -> anyhow::Result<()> {
        let scenario = Scenario::approved()?;
        let at = IsoTimestamp::parse("2026-10-14T00:00:00Z")?;
        let status = |log: &KeyringControlLog, member: &Member, name: &str| {
            KeyringNameStatus {
                state: &KeyringControlState::project(log)?,
                app_key: &member.app,
                name,
            }
            .naming()
        };

        // An unnamed log takes the founder's name, sealed to both members.
        let Some(naming) = status(&scenario.log, &scenario.founder, "Personal")? else {
            anyhow::bail!("an unnamed log must take this device's name");
        };
        let named = scenario
            .log
            .clone()
            .insert(scenario.log.build_append(
                vec![naming],
                &KeyringEventSigning {
                    signing_key: scenario.founder.signer.signing_key(),
                    created_at: &at,
                },
            )?)?
            .log;
        let state = KeyringControlState::project(&named)?;
        for member in [&scenario.founder, &scenario.joiner] {
            let sealed = state
                .sealed_name_for(member.app.app_id())
                .ok_or_else(|| anyhow::anyhow!("every member must hold the name"))?;
            assert_eq!(
                SealableKeyringName::try_from(member.app.open_utf8(sealed)?)?,
                SealableKeyringName::try_from("Personal")?
            );
        }
        assert!(status(&named, &scenario.founder, "Personal")?.is_none());
        // Another device's own name never overwrites the log's.
        assert!(status(&named, &scenario.joiner, "Phone name")?.is_none());

        // A member that cannot read the name gets the log's name re-sealed,
        // not the local one of the device that re-seals it.
        let founder_only = KeyringControlOperation::KeyringNamed {
            recipients: vec![nook_event_log::MemberSealedName {
                app_id: scenario.founder.app.app_id().clone(),
                name_ciphertext: scenario.founder.app.public_key().seal_bytes(b"Personal")?,
            }],
        };
        let partial = named
            .clone()
            .insert(named.build_append(
                vec![founder_only],
                &KeyringEventSigning {
                    signing_key: scenario.founder.signer.signing_key(),
                    created_at: &at,
                },
            )?)?
            .log;
        assert!(status(&partial, &scenario.joiner, "Phone name")?.is_none());
        let Some(KeyringControlOperation::KeyringNamed { recipients }) =
            status(&partial, &scenario.founder, "Work")?
        else {
            anyhow::bail!("the founder must re-seal the name for the joiner");
        };
        let resealed = recipients
            .iter()
            .find(|sealed| &sealed.app_id == scenario.joiner.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the joiner must be a recipient"))?;
        assert_eq!(
            SealableKeyringName::try_from(
                scenario.joiner.app.open_utf8(&resealed.name_ciphertext)?
            )?,
            SealableKeyringName::try_from("Personal")?
        );
        Ok(())
    }

    #[test]
    fn keyring_revocation_is_due_only_where_the_vault_still_authorizes_the_app()
    -> anyhow::Result<()> {
        let scenario = Scenario::approved()?;
        let at = IsoTimestamp::parse("2026-10-13T00:00:00Z")?;
        let revoke = KeyringControlState::project(&scenario.log)?
            .revocation_operation(scenario.joiner.app.app_id())?;
        let log = scenario
            .log
            .clone()
            .insert(scenario.log.build_append(
                vec![revoke],
                &KeyringEventSigning {
                    signing_key: scenario.founder.signer.signing_key(),
                    created_at: &at,
                },
            )?)?
            .log;
        let state = KeyringControlState::project(&log)?;
        let roster_member = |member: &Member| VaultRosterMember {
            device_id: member.app.app_id().clone(),
            encryption_public_key: member.app.public_key(),
            signing_public_key: member.signer.public_key(),
            label: MemberLabel::from(String::new()),
        };
        let roster = VaultAuthorizedRoster {
            members: vec![
                roster_member(&scenario.founder),
                roster_member(&scenario.joiner),
            ],
            revoked: Vec::new(),
        };
        assert_eq!(
            VaultRevocationDue {
                state: &state,
                vault_roster: &roster,
            }
            .auth_ids()?,
            vec![scenario.joiner.app.auth_id()]
        );
        let cleared = VaultAuthorizedRoster {
            members: vec![roster_member(&scenario.founder)],
            revoked: vec![scenario.joiner.app.app_id().clone()],
        };
        assert!(
            VaultRevocationDue {
                state: &state,
                vault_roster: &cleared,
            }
            .auth_ids()?
            .is_empty()
        );
        assert_eq!(
            ReplicatedKeyringStanding::of(&state, scenario.joiner.app.app_id()),
            ReplicatedKeyringStanding::Revoked
        );
        Ok(())
    }

    #[test]
    fn snapshot_shows_each_installation_its_own_standing_and_grants() -> anyhow::Result<()> {
        let scenario = Scenario::approved()?;
        let joiner = KeyringControlSnapshot::project(&KeyringControlSnapshotRequest {
            log: &scenario.log,
            keyring_label: "Personal",
            app_key: &scenario.joiner.app,
            providers: &[],
        })?;
        assert_eq!(joiner.standing, KeyringControlStanding::Member);
        let crate::ProviderKeyringCreation::Verified { creator, .. } = &joiner.creation else {
            anyhow::bail!("an active member sees who founded this keyring");
        };
        assert_eq!(&creator.app_id, scenario.founder.app.app_id());
        assert_eq!(joiner.keyring_label, "Personal");
        let current = joiner
            .members
            .iter()
            .filter(|member| member.is_current_installation)
            .map(|member| member.label.as_str())
            .collect::<Vec<_>>();
        assert_eq!(current, vec!["Phone"]);
        let [vault] = joiner.vaults.as_slice() else {
            anyhow::bail!("the keyring owns exactly one vault");
        };
        assert_eq!(vault.store_id, scenario.store_id.as_str());
        assert!(vault.granted_to_current_installation);
        assert!(vault.members_missing_dek.is_empty());

        let outsider = AppKey::generate()?;
        let outsider_view = KeyringControlSnapshot::project(&KeyringControlSnapshotRequest {
            log: &scenario.log,
            keyring_label: "Personal",
            app_key: &outsider,
            providers: &[],
        })?;
        assert_eq!(outsider_view.standing, KeyringControlStanding::NotListed);
        assert_eq!(
            outsider_view.creation,
            crate::ProviderKeyringCreation::Unavailable
        );
        assert!(outsider_view.vaults.is_empty());
        assert!(outsider_view.members.is_empty());
        assert!(outsider_view.devices.is_empty());
        Ok(())
    }

    #[test]
    fn deletion_only_broadcasts_a_closed_vault_owned_by_this_keyring() -> anyhow::Result<()> {
        let scenario = Scenario::approved()?;
        let state = KeyringControlState::project(&scenario.log)?;
        let other = StoreId::generate()?;
        let deletion = |store_id, open_store_id| {
            VaultDeletionRequest {
                state: &state,
                store_id,
                open_store_id,
            }
            .plan()
        };
        assert_eq!(
            deletion(&scenario.store_id, Some(&other)),
            VaultDeletionPlan::RecordRemoval
        );
        assert_eq!(deletion(&other, None), VaultDeletionPlan::LocalOnly);
        assert_eq!(
            deletion(&scenario.store_id, Some(&scenario.store_id)),
            VaultDeletionPlan::RefuseOpen
        );
        assert_eq!(
            deletion(&other, Some(&other)),
            VaultDeletionPlan::RefuseOpen
        );
        Ok(())
    }
}
