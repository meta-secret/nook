//! Deterministic projection of a keyring control log.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::{BTreeMap, BTreeSet};

use nook_auth2::{
    AgeArmoredCiphertext, AppId, AuthKeyId, IsoTimestamp, KeyringId, KeyringPublicName,
    MemberLabel, RecoverySealedSecret, RecoveryStrength, StoreId,
};

use super::graph::{EffectiveMember, KeyringControlLog};
use super::wire::{
    KeyringControlOperation, KeyringMemberKeys, KeyringProviderMount, KeyringVaultDekGrant,
    MemberDevice, MemberSealedName, MemberVaultDek, ProviderMountId,
};
use crate::{EventError, EventId, EventResult};

/// A recovery passphrase on the keyring: its private keys sealed under its
/// words, and how many words it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringRecoveryMember {
    pub sealed_secret: RecoverySealedSecret,
    pub strength: RecoveryStrength,
}

/// What a member is: an app key on a device, or a recovery passphrase,
/// which is on no device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringMemberKind {
    App { device: MemberDevice },
    Recovery(KeyringRecoveryMember),
}

/// Who let a member in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringMemberApprover {
    /// It founded the keyring.
    Founder,
    /// It joined itself with a one-time invite a member issued.
    Invite,
    /// An app key of the keyring approved or added it.
    App { app_id: AppId },
    /// A recovery passphrase approved it, on a new device.
    RecoveryPassphrase { app_id: AppId, label: MemberLabel },
}

/// An active member of the keyring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringControlMember {
    pub keys: KeyringMemberKeys,
    pub approved_in: EventId,
    pub kind: KeyringMemberKind,
    pub approved_by: KeyringMemberApprover,
}

/// A join request no approval, denial, or revocation has resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringJoinRequest {
    pub member: KeyringMemberKeys,
    pub request_event: EventId,
    pub requested_at: IsoTimestamp,
}

/// DEK envelopes for one vault key epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringVaultEpochDeks {
    pub key_epoch: EventId,
    pub recipients: Vec<MemberVaultDek>,
    /// Members revoked from the keyring that held an envelope for this
    /// epoch. Whatever the vault writes under it they can read, so the vault
    /// rotates before its next write.
    pub revoked_holders: Vec<AppId>,
}

/// A vault owned by the keyring with its DEK envelopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringControlVault {
    pub store_id: StoreId,
    pub registered_in: EventId,
    /// Key epoch of the latest registration or rewrap in causal order.
    pub current_key_epoch: EventId,
    pub epochs: Vec<KeyringVaultEpochDeks>,
}

/// Envelope lookup result for one member, vault, and key epoch.
pub enum KeyringVaultDekLookup<'a> {
    Granted(&'a MemberVaultDek),
    NotGranted,
}

impl KeyringControlVault {
    #[must_use]
    pub fn dek_for(&self, app_id: &AppId, key_epoch: &EventId) -> KeyringVaultDekLookup<'_> {
        self.epochs
            .iter()
            .find(|epoch| &epoch.key_epoch == key_epoch)
            .and_then(|epoch| epoch.recipients.iter().find(|dek| &dek.app_id == app_id))
            .map_or(
                KeyringVaultDekLookup::NotGranted,
                KeyringVaultDekLookup::Granted,
            )
    }

    #[must_use]
    pub fn current_dek_for(&self, app_id: &AppId) -> KeyringVaultDekLookup<'_> {
        self.dek_for(app_id, &self.current_key_epoch)
    }

    /// Revoked members that hold this vault's DEK at `key_epoch`.
    #[must_use]
    pub fn revoked_holders(&self, key_epoch: &EventId) -> &[AppId] {
        self.epochs
            .iter()
            .find(|epoch| &epoch.key_epoch == key_epoch)
            .map_or(&[], |epoch| epoch.revoked_holders.as_slice())
    }
}

/// Replicated keyring state derived from the applicable control log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyringControlState {
    pub keyring_id: KeyringId,
    /// Every active member: app keys and recovery passphrases.
    pub members: Vec<KeyringControlMember>,
    pub revoked: Vec<AppId>,
    pub pending_joins: Vec<KeyringJoinRequest>,
    /// Apps that never became members, are not asking again, and whose join
    /// request a causally later denial answered.
    pub denied_joins: Vec<AppId>,
    pub vaults: Vec<KeyringControlVault>,
    /// Vaults deleted from the keyring. Each device drops its local copy.
    pub removed_vaults: Vec<StoreId>,
    pub mounts: Vec<KeyringProviderMount>,
    /// The keyring's latest name, sealed to each member that still holds
    /// keys; empty when no member named it.
    pub sealed_name: Vec<MemberSealedName>,
    /// The latest explicitly published name in canonical causal order.
    pub public_name: KeyringPublicName,
    pub heads: Vec<EventId>,
}

#[derive(Default)]
struct VaultAccumulator {
    registered_in: Option<EventId>,
    current_key_epoch: Option<EventId>,
    epochs: BTreeMap<EventId, BTreeMap<AppId, MemberVaultDek>>,
}

impl VaultAccumulator {
    /// The registered vault with each epoch's envelopes split between the
    /// active members and the revoked ones that held them. A vault granted
    /// but never registered is not one.
    fn project(
        self,
        store_id: StoreId,
        active: &BTreeMap<AppId, EffectiveMember>,
    ) -> Option<KeyringControlVault> {
        let registered_in = self.registered_in?;
        let current_key_epoch = self.current_key_epoch?;
        let epochs = self
            .epochs
            .into_iter()
            .map(|(key_epoch, recipients)| {
                let (recipients, revoked): (Vec<_>, Vec<_>) = recipients
                    .into_values()
                    .partition(|dek| active.contains_key(&dek.app_id));
                KeyringVaultEpochDeks {
                    key_epoch,
                    recipients,
                    revoked_holders: revoked.into_iter().map(|dek| dek.app_id).collect(),
                }
            })
            .collect();
        Some(KeyringControlVault {
            store_id,
            registered_in,
            current_key_epoch,
            epochs,
        })
    }
}

/// Who admitted a member, as the fold sees it: the founder, an invite, or
/// the signing key of the member that approved it.
#[derive(Clone)]
enum AdmittingActor {
    Founder,
    Invite,
    Member(AuthKeyId),
}

/// A member as the fold last admitted it.
struct AdmittedMember {
    keys: KeyringMemberKeys,
    approved_in: EventId,
    kind: KeyringMemberKind,
    admitted_by: AdmittingActor,
}

#[derive(Default)]
struct ProjectionAccumulator {
    created: bool,
    member_keys: BTreeMap<AppId, AdmittedMember>,
    /// The app every admitted signing key belongs to.
    signers: BTreeMap<AuthKeyId, AppId>,
    requests: Vec<KeyringJoinRequest>,
    resolutions: Vec<(EventId, AppId)>,
    denials: Vec<(EventId, AppId)>,
    vaults: BTreeMap<StoreId, VaultAccumulator>,
    /// Tombstones: removal wins over any grant, in whatever order replicas
    /// apply the same events.
    removed_vaults: BTreeSet<StoreId>,
    mounts: BTreeMap<ProviderMountId, KeyringProviderMount>,
    sealed_name: Vec<MemberSealedName>,
    public_name: KeyringPublicName,
}

#[derive(Clone, Copy)]
struct VaultRecipients<'a> {
    store_id: &'a StoreId,
    key_epoch: &'a EventId,
    recipients: &'a [MemberVaultDek],
}

/// A member admitted by one event, with the DEKs that event grants it.
struct MemberAdmission<'a> {
    event: &'a EventId,
    member: &'a KeyringMemberKeys,
    vault_deks: &'a [KeyringVaultDekGrant],
    kind: KeyringMemberKind,
    admitted_by: AdmittingActor,
}

/// The event one operation belongs to.
struct AppliedEvent<'a> {
    id: &'a EventId,
    created_at: &'a IsoTimestamp,
    actor_id: &'a AuthKeyId,
}

impl ProjectionAccumulator {
    fn admit(&mut self, admission: MemberAdmission<'_>) -> EventResult<()> {
        let MemberAdmission {
            event,
            member,
            vault_deks,
            kind,
            admitted_by,
        } = admission;
        self.signers
            .insert(member.signing_actor()?, member.app_id.clone());
        self.member_keys.insert(
            member.app_id.clone(),
            AdmittedMember {
                keys: member.clone(),
                approved_in: event.clone(),
                kind,
                admitted_by,
            },
        );
        self.resolutions
            .push((event.clone(), member.app_id.clone()));
        for grant in vault_deks {
            let vault = self.vaults.entry(grant.store_id.clone()).or_default();
            vault
                .epochs
                .entry(grant.key_epoch.clone())
                .or_default()
                .insert(
                    member.app_id.clone(),
                    MemberVaultDek {
                        app_id: member.app_id.clone(),
                        secrets_key_ciphertext: grant.secrets_key_ciphertext.clone(),
                        members_key_ciphertext: grant.members_key_ciphertext.clone(),
                    },
                );
        }
        Ok(())
    }

    fn grant(&mut self, request: VaultRecipients<'_>) {
        let vault = self.vaults.entry(request.store_id.clone()).or_default();
        vault.current_key_epoch = Some(request.key_epoch.clone());
        let epoch = vault.epochs.entry(request.key_epoch.clone()).or_default();
        for recipient in request.recipients {
            epoch.insert(recipient.app_id.clone(), recipient.clone());
        }
    }

    fn apply(
        &mut self,
        event: &AppliedEvent<'_>,
        operation: &KeyringControlOperation,
    ) -> EventResult<()> {
        let id = event.id;
        match operation {
            KeyringControlOperation::KeyringCreated { founder } => {
                self.created = true;
                self.admit(MemberAdmission {
                    event: id,
                    member: founder,
                    vault_deks: &[],
                    kind: KeyringMemberKind::App {
                        device: MemberDevice::Own,
                    },
                    admitted_by: AdmittingActor::Founder,
                })?;
            }
            KeyringControlOperation::MemberJoinRequested { member } => {
                self.requests.push(KeyringJoinRequest {
                    member: member.clone(),
                    request_event: id.clone(),
                    requested_at: event.created_at.clone(),
                });
            }
            KeyringControlOperation::MemberApproved {
                member,
                vault_deks,
                device,
            } => self.admit(MemberAdmission {
                event: id,
                member,
                vault_deks,
                kind: KeyringMemberKind::App {
                    device: device.clone(),
                },
                admitted_by: AdmittingActor::Member(event.actor_id.clone()),
            })?,
            // The invite holder joins from wherever it typed the code.
            KeyringControlOperation::MemberJoinedByInvite {
                member, vault_deks, ..
            } => self.admit(MemberAdmission {
                event: id,
                member,
                vault_deks,
                kind: KeyringMemberKind::App {
                    device: MemberDevice::Own,
                },
                admitted_by: AdmittingActor::Invite,
            })?,
            KeyringControlOperation::RecoveryKeyAdded {
                member,
                sealed_secret,
                strength,
            } => self.admit(MemberAdmission {
                event: id,
                member,
                vault_deks: &[],
                kind: KeyringMemberKind::Recovery(KeyringRecoveryMember {
                    sealed_secret: sealed_secret.clone(),
                    strength: *strength,
                }),
                admitted_by: AdmittingActor::Member(event.actor_id.clone()),
            })?,
            KeyringControlOperation::MemberJoinDenied { app_id } => {
                self.resolutions.push((id.clone(), app_id.clone()));
                self.denials.push((id.clone(), app_id.clone()));
            }
            KeyringControlOperation::MemberRevoked { app_id } => {
                self.resolutions.push((id.clone(), app_id.clone()));
            }
            // An invite grants nothing until its holder joins with it.
            KeyringControlOperation::MemberInvited { .. } => {}
            KeyringControlOperation::MemberRenamed { app_id, label } => {
                if let Some(admitted) = self.member_keys.get_mut(app_id) {
                    admitted.keys.label = label.clone();
                }
            }
            KeyringControlOperation::VaultRegistered { .. }
            | KeyringControlOperation::VaultDekGranted { .. }
            | KeyringControlOperation::VaultRemoved { .. } => self.apply_vault(id, operation),
            KeyringControlOperation::ProviderMounted { mount } => {
                self.mounts.insert(mount.mount_id.clone(), mount.clone());
            }
            KeyringControlOperation::ProviderUnmounted { mount_id } => {
                self.mounts.remove(mount_id);
            }
            KeyringControlOperation::KeyringNamed { recipients } => {
                self.sealed_name.clone_from(recipients);
            }
            KeyringControlOperation::KeyringPublicNameSet { name } => {
                self.public_name = KeyringPublicName::Published(name.clone());
            }
        }
        Ok(())
    }

    /// Apply a vault registration, rewrap, or removal.
    fn apply_vault(&mut self, id: &EventId, operation: &KeyringControlOperation) {
        match operation {
            KeyringControlOperation::VaultRegistered {
                store_id,
                key_epoch,
                recipients,
            } => {
                self.grant(VaultRecipients {
                    store_id,
                    key_epoch,
                    recipients,
                });
                if let Some(vault) = self.vaults.get_mut(store_id) {
                    vault.registered_in = Some(id.clone());
                }
            }
            KeyringControlOperation::VaultDekGranted {
                store_id,
                key_epoch,
                recipients,
            } => self.grant(VaultRecipients {
                store_id,
                key_epoch,
                recipients,
            }),
            KeyringControlOperation::VaultRemoved { store_id } => {
                self.removed_vaults.insert(store_id.clone());
            }
            KeyringControlOperation::KeyringCreated { .. }
            | KeyringControlOperation::MemberJoinRequested { .. }
            | KeyringControlOperation::MemberApproved { .. }
            | KeyringControlOperation::MemberJoinDenied { .. }
            | KeyringControlOperation::MemberInvited { .. }
            | KeyringControlOperation::MemberJoinedByInvite { .. }
            | KeyringControlOperation::RecoveryKeyAdded { .. }
            | KeyringControlOperation::MemberRevoked { .. }
            | KeyringControlOperation::MemberRenamed { .. }
            | KeyringControlOperation::ProviderMounted { .. }
            | KeyringControlOperation::ProviderUnmounted { .. }
            | KeyringControlOperation::KeyringNamed { .. }
            | KeyringControlOperation::KeyringPublicNameSet { .. } => {}
        }
    }

    /// Who let a member in, by name: the approving member's app, and for a
    /// recovery passphrase its label, even after it was removed.
    fn approver(&self, admitted_by: &AdmittingActor) -> EventResult<KeyringMemberApprover> {
        let actor = match admitted_by {
            AdmittingActor::Founder => return Ok(KeyringMemberApprover::Founder),
            AdmittingActor::Invite => return Ok(KeyringMemberApprover::Invite),
            AdmittingActor::Member(actor) => actor,
        };
        let approver = self
            .signers
            .get(actor)
            .and_then(|app_id| self.member_keys.get(app_id))
            .ok_or_else(|| {
                EventError::KeyringControlInvalid(format!(
                    "member approver {actor} is not a member of the keyring"
                ))
            })?;
        Ok(match &approver.kind {
            KeyringMemberKind::App { .. } => KeyringMemberApprover::App {
                app_id: approver.keys.app_id.clone(),
            },
            KeyringMemberKind::Recovery(_) => KeyringMemberApprover::RecoveryPassphrase {
                app_id: approver.keys.app_id.clone(),
                label: approver.keys.label.clone(),
            },
        })
    }
}

/// Named values required to find answered-by-denial join requests.
struct DeniedJoins<'a> {
    log: &'a KeyringControlLog,
    pending: &'a [KeyringJoinRequest],
}

impl ProjectionAccumulator {
    /// Apps that never became members and are not asking again, whose
    /// request a causally later denial answered.
    fn denied_joins(&self, request: &DeniedJoins<'_>) -> Vec<AppId> {
        self.requests
            .iter()
            .filter(|asked| {
                let app_id = &asked.member.app_id;
                !self.member_keys.contains_key(app_id)
                    && !request
                        .pending
                        .iter()
                        .any(|pending| &pending.member.app_id == app_id)
                    && self.denials.iter().any(|(denial, denied)| {
                        denied == app_id && request.log.is_ancestor(&asked.request_event, denial)
                    })
            })
            .map(|asked| asked.member.app_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

impl KeyringControlState {
    /// Project the applicable events. The result is independent of the order
    /// in which replicas received the same event set.
    pub fn project(log: &KeyringControlLog) -> EventResult<Self> {
        let ordered = log.ordered_applicable_events()?;
        let applicable = ordered
            .iter()
            .map(|(id, _)| (*id).clone())
            .collect::<BTreeSet<_>>();
        let mut accumulator = ProjectionAccumulator::default();
        for (id, event) in &ordered {
            let applied = AppliedEvent {
                id,
                created_at: &event.body.created_at,
                actor_id: &event.body.actor_id,
            };
            for operation in &event.body.operations {
                accumulator.apply(&applied, operation)?;
            }
        }
        if !accumulator.created {
            return Err(EventError::KeyringControlInvalid(
                "keyring log has no applicable genesis".to_owned(),
            ));
        }
        let active = log.effective_members(&applicable)?;
        let members = accumulator
            .member_keys
            .iter()
            .filter(|(app_id, _)| active.contains_key(*app_id))
            .map(|(_, admitted)| {
                Ok(KeyringControlMember {
                    keys: admitted.keys.clone(),
                    approved_in: admitted.approved_in.clone(),
                    kind: admitted.kind.clone(),
                    approved_by: accumulator.approver(&admitted.admitted_by)?,
                })
            })
            .collect::<EventResult<Vec<_>>>()?;
        let revoked = accumulator
            .member_keys
            .keys()
            .filter(|app_id| !active.contains_key(*app_id))
            .cloned()
            .collect::<Vec<_>>();
        let pending_joins = accumulator
            .requests
            .iter()
            .filter(|request| {
                !active.contains_key(&request.member.app_id)
                    && !accumulator.resolutions.iter().any(|(resolution, app_id)| {
                        *app_id == request.member.app_id
                            && log.is_ancestor(&request.request_event, resolution)
                    })
            })
            .cloned()
            .collect::<Vec<_>>();
        let denied_joins = accumulator.denied_joins(&DeniedJoins {
            log,
            pending: &pending_joins,
        });
        let removed_vaults = accumulator.removed_vaults;
        let vaults = accumulator
            .vaults
            .into_iter()
            .filter(|(store_id, _)| !removed_vaults.contains(store_id))
            .filter_map(|(store_id, vault)| vault.project(store_id, &active))
            .collect();
        Ok(Self {
            keyring_id: log.keyring_id().clone(),
            members,
            revoked,
            pending_joins,
            denied_joins,
            vaults,
            removed_vaults: removed_vaults.into_iter().collect(),
            mounts: accumulator.mounts.into_values().collect(),
            sealed_name: accumulator
                .sealed_name
                .into_iter()
                .filter(|sealed| active.contains_key(&sealed.app_id))
                .collect(),
            public_name: accumulator.public_name,
            heads: log.applicable_heads(),
        })
    }

    /// The keyring's name as sealed to one member, where a member named it.
    #[must_use]
    pub fn sealed_name_for(&self, app_id: &AppId) -> Option<&AgeArmoredCiphertext> {
        self.sealed_name
            .iter()
            .find(|sealed| &sealed.app_id == app_id)
            .map(|sealed| &sealed.name_ciphertext)
    }

    #[must_use]
    pub fn member(&self, app_id: &AppId) -> Option<&KeyringControlMember> {
        self.members
            .iter()
            .find(|member| &member.keys.app_id == app_id)
    }

    /// The app-key members, each with the device it runs on.
    pub fn app_members(&self) -> impl Iterator<Item = (&KeyringControlMember, &MemberDevice)> {
        self.members.iter().filter_map(|member| match &member.kind {
            KeyringMemberKind::App { device } => Some((member, device)),
            KeyringMemberKind::Recovery(_) => None,
        })
    }

    /// The recovery passphrases on the keyring.
    pub fn recovery_members(
        &self,
    ) -> impl Iterator<Item = (&KeyringControlMember, &KeyringRecoveryMember)> {
        self.members.iter().filter_map(|member| match &member.kind {
            KeyringMemberKind::Recovery(recovery) => Some((member, recovery)),
            KeyringMemberKind::App { .. } => None,
        })
    }

    /// The recovery passphrase that is the member `app_id`, if it is one.
    #[must_use]
    pub fn recovery_member(
        &self,
        app_id: &AppId,
    ) -> Option<(&KeyringControlMember, &KeyringRecoveryMember)> {
        self.recovery_members()
            .find(|(member, _)| &member.keys.app_id == app_id)
    }

    /// Whether two members' apps run on one device: one was added on the
    /// other's device.
    #[must_use]
    pub fn share_a_device(&self, app: &AppId, other: &AppId) -> bool {
        let added_beside = |member: &AppId, beside: &AppId| {
            self.app_members().any(|(member_app, device)| {
                &member_app.keys.app_id == member
                    && matches!(device, MemberDevice::SameAs { app_id } if app_id == beside)
            })
        };
        added_beside(app, other) || added_beside(other, app)
    }

    /// One member per device the keyring's apps run on. A member on another
    /// member's device adds none: losing that device loses both. Once that
    /// member is gone, the device is its own again. A recovery passphrase is
    /// on no device.
    pub fn device_members(&self) -> impl Iterator<Item = &KeyringControlMember> {
        self.app_members()
            .filter(|(_, device)| match device {
                MemberDevice::Own => true,
                MemberDevice::SameAs { app_id } => self.member(app_id).is_none(),
            })
            .map(|(member, _)| member)
    }

    #[must_use]
    pub fn vault(&self, store_id: &StoreId) -> Option<&KeyringControlVault> {
        self.vaults.iter().find(|vault| &vault.store_id == store_id)
    }

    #[must_use]
    pub fn pending_join(&self, app_id: &AppId) -> Option<&KeyringJoinRequest> {
        self.pending_joins
            .iter()
            .find(|request| &request.member.app_id == app_id)
    }

    /// Active members that hold no envelope for a vault's current key epoch.
    /// Any member holding that DEK can close the gap with a rewrap.
    #[must_use]
    pub fn members_missing_current_dek(&self, store_id: &StoreId) -> Vec<&KeyringControlMember> {
        let Some(vault) = self.vault(store_id) else {
            return Vec::new();
        };
        self.members
            .iter()
            .filter(|member| {
                matches!(
                    vault.current_dek_for(&member.keys.app_id),
                    KeyringVaultDekLookup::NotGranted
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]

    use crate::keyring_control::test_fixtures::*;

    #[test]
    fn founder_creates_keyring_and_owns_it_alone() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let state = fixture.state()?;
        assert_eq!(member_label(&state, fixture.founder.app.app_id()), "Laptop");
        assert_eq!(state.members.len(), 1);
        assert!(state.member(fixture.founder.app.app_id()).is_some());
        assert!(state.pending_joins.is_empty());
        assert_eq!(state.heads.len(), 1);
        Ok(())
    }

    #[test]
    fn projection_is_independent_of_delivery_order_and_resolves_pending_parents()
    -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let store_id = StoreId::generate()?;
        fixture.register_vault(&VaultKeys::generate()?, &store_id)?;
        let joiner = Installation::new()?;
        fixture.request_join(&joiner)?;
        let founder = fixture.founder();
        let mount = KeyringProviderMount {
            mount_id: ProviderMountId::generate()?,
            label: "Backup repo".to_owned(),
            target: KeyringMountTarget::Github {
                repository: "owner/nook-backup".to_owned(),
            },
        };
        fixture.append(
            &founder,
            vec![KeyringControlOperation::ProviderMounted {
                mount: mount.clone(),
            }],
        )?;
        let expected = fixture.state()?;
        assert_eq!(expected.mounts, vec![mount.clone()]);

        let mut stored = fixture
            .log
            .storage_bytes()?
            .into_iter()
            .map(|(_, bytes)| bytes)
            .collect::<Vec<EventStorageBytes>>();
        stored.reverse();
        let reversed =
            KeyringControlLog::from(fixture.keyring_id.clone()).union_storage_bytes(&stored)?;
        assert_eq!(KeyringControlState::project(&reversed)?, expected);

        // A child that arrives before its parent stays pending, then applies.
        let child = fixture.log.build_append(
            vec![KeyringControlOperation::ProviderUnmounted {
                mount_id: mount.mount_id.clone(),
            }],
            &founder.signing(&fixture.at),
        )?;
        let grandchild_parent = child.id()?;
        let without_parent =
            KeyringControlLog::from(fixture.keyring_id.clone()).union_storage_bytes(&stored)?;
        let mut detached = without_parent.clone();
        let orphan = {
            let mut log_with_child = fixture.log.clone().insert(child.clone())?.log;
            let orphan = log_with_child.build_append(
                vec![rename(founder.app.app_id(), "Renamed")],
                &founder.signing(&fixture.at),
            )?;
            log_with_child = log_with_child.insert(orphan.clone())?.log;
            assert_eq!(
                member_label(
                    &KeyringControlState::project(&log_with_child)?,
                    founder.app.app_id()
                ),
                "Renamed"
            );
            orphan
        };
        assert!(orphan.body.parents.contains(&grandchild_parent));
        let pending = detached.insert(orphan)?;
        assert!(matches!(
            pending.status,
            KeyringEventInsertStatus::Pending { .. }
        ));
        detached = pending.log;
        assert_eq!(KeyringControlState::project(&detached)?, expected);
        detached = detached.insert(child)?.log;
        let resolved = KeyringControlState::project(&detached)?;
        assert!(resolved.mounts.is_empty());
        assert_eq!(member_label(&resolved, founder.app.app_id()), "Renamed");
        Ok(())
    }

    #[test]
    fn removing_a_vault_drops_it_and_records_the_tombstone() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let kept = StoreId::generate()?;
        let removed = StoreId::generate()?;
        fixture.register_vault(&VaultKeys::generate()?, &kept)?;
        fixture.register_vault(&VaultKeys::generate()?, &removed)?;
        let founder = fixture.founder();
        fixture.append(
            &founder,
            vec![KeyringControlOperation::VaultRemoved {
                store_id: removed.clone(),
            }],
        )?;
        let state = fixture.state()?;
        assert!(state.vault(&removed).is_none());
        assert!(state.vault(&kept).is_some());
        assert_eq!(state.removed_vaults, vec![removed]);
        Ok(())
    }

    #[test]
    fn a_later_grant_does_not_bring_a_removed_vault_back() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let store_id = StoreId::generate()?;
        fixture.register_vault(&VaultKeys::generate()?, &store_id)?;
        let founder = fixture.founder();
        let rotated = VaultKeys::generate()?;
        let rotated_epoch = epoch_id("after-removal")?;
        let regrant = fixture.state()?.vault_rewrap_operation(&OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &rotated_epoch,
            keys: &rotated,
        })?;
        fixture.append(
            &founder,
            vec![KeyringControlOperation::VaultRemoved {
                store_id: store_id.clone(),
            }],
        )?;
        fixture.append(&founder, vec![regrant])?;
        let state = fixture.state()?;
        assert!(state.vault(&store_id).is_none());
        assert_eq!(state.removed_vaults, vec![store_id]);
        Ok(())
    }

    #[test]
    fn removal_wins_over_a_concurrent_grant_in_any_delivery_order() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = fixture.register_vault(&keys, &store_id)?;
        let founder = fixture.founder();
        // A rewrap built on the same parents as the removal: concurrent.
        let rewrap = fixture.state()?.vault_rewrap_operation(&OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &epoch,
            keys: &keys,
        })?;
        let concurrent = fixture
            .log
            .build_append(vec![rewrap], &founder.signing(&fixture.at))?;
        fixture.append(
            &founder,
            vec![KeyringControlOperation::VaultRemoved {
                store_id: store_id.clone(),
            }],
        )?;
        let merged = fixture.log.clone().insert(concurrent)?.log;
        let state = KeyringControlState::project(&merged)?;
        assert!(state.vault(&store_id).is_none());

        let mut stored = merged
            .storage_bytes()?
            .into_iter()
            .map(|(_, bytes)| bytes)
            .collect::<Vec<EventStorageBytes>>();
        stored.reverse();
        let reversed =
            KeyringControlLog::from(fixture.keyring_id.clone()).union_storage_bytes(&stored)?;
        assert_eq!(KeyringControlState::project(&reversed)?, state);
        Ok(())
    }

    #[test]
    fn denied_and_rerequested_joins_follow_causal_resolution() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let joiner = Installation::new()?;
        fixture.request_join(&joiner)?;
        let deny = fixture.state()?.denial_operation(joiner.app.app_id())?;
        let founder = fixture.founder();
        fixture.append(&founder, vec![deny])?;
        assert!(fixture.state()?.pending_joins.is_empty());
        assert_eq!(
            fixture.state()?.denied_joins,
            vec![joiner.app.app_id().clone()]
        );
        assert!(
            fixture
                .state()?
                .denial_operation(joiner.app.app_id())
                .is_err()
        );

        fixture.request_join(&joiner)?;
        let state = fixture.state()?;
        assert_eq!(state.pending_joins.len(), 1);
        // Asking again is a new question, no longer an answered one.
        assert!(state.denied_joins.is_empty());
        assert!(
            state
                .members_missing_current_dek(&StoreId::generate()?)
                .is_empty()
        );
        Ok(())
    }
}
