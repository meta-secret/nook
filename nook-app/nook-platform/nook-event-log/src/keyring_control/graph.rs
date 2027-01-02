//! Causal keyring control graph with actor authorization.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod invite;

use crate::KeyringControlError;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use nook_auth2::{AppId, AuthKeyId, KeyringId, KeyringInviteId};
use nook_replication::{CausalEventInsertion, CausalGraph, CausalInsertStatus, CausalQuarantine};

use super::wire::{KeyringControlOperation, KeyringEvent, MemberDevice};
use crate::graph::ManifestClosure;
use crate::{
    EventCopyComparison, EventError, EventErrorKind, EventId, EventResult, EventStorageBytes,
};

pub type KeyringQuarantineReason = nook_replication::CausalQuarantineReason<KeyringEventRejection>;

/// Graph snapshots share the original rejection of an immutable signed history.
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct KeyringEvidenceFailure {
    event: EventId,
    #[source]
    cause: EventError,
}

impl PartialEq for KeyringEvidenceFailure {
    fn eq(&self, other: &Self) -> bool {
        self.event == other.event
            && EventErrorKind::from(&self.cause) == EventErrorKind::from(&other.cause)
    }
}

impl Eq for KeyringEvidenceFailure {}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyringEventRejection {
    #[error("A recovery passphrase must be a new member of the keyring")]
    RecoveryAlreadyMember,
    #[error("Keyring actor {0} was not a keyring member in causal history")]
    NonMember(AuthKeyId),
    #[error("Invite {0} was already used")]
    InviteUsed(KeyringInviteId),
    #[error("Invite {invite_id} was not issued in causal history or its proof does not verify")]
    InvalidInvite {
        invite_id: KeyringInviteId,
        #[source]
        proof: Option<Arc<KeyringEvidenceFailure>>,
    },
    #[error(
        "Recovery passphrase {0} may only approve a new app key on its own device or remove itself"
    )]
    RecoveryActionDenied(AppId),
    #[error(
        "Recovery passphrase {recovery} was removed by {revocation}, which this event does not precede"
    )]
    RecoveryRevoked {
        recovery: AppId,
        revocation: EventId,
    },
    #[error("{0}")]
    InvalidHistory(#[source] Arc<KeyringEvidenceFailure>),
}

/// Outcome of inserting one keyring control event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringEventInsertStatus {
    Applied,
    Pending { missing_parents: Vec<EventId> },
    Quarantined { reason: KeyringQuarantineReason },
    Duplicate,
}

/// Validated, causally indexed keyring control events for one keyring.
#[derive(Debug, Clone)]
pub struct KeyringControlLog {
    keyring_id: KeyringId,
    events: BTreeMap<EventId, KeyringEvent>,
    causal: CausalGraph<EventId, KeyringEventRejection>,
}

/// A rejected insertion returns the unchanged log with its cause.
#[derive(thiserror::Error)]
#[error("{cause}")]
pub struct KeyringControlRejection {
    pub log: Box<KeyringControlLog>,
    #[source]
    pub cause: EventError,
}

impl fmt::Debug for KeyringControlRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyringControlRejection")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}

/// Result of inserting one event: the updated log and its status.
#[derive(Debug)]
pub struct KeyringControlInsertion {
    pub log: KeyringControlLog,
    pub status: KeyringEventInsertStatus,
}

/// What a member may sign: an app key acts for the keyring; a recovery
/// passphrase may only approve a new app key or remove itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberRole {
    App,
    Recovery,
}

/// One admission of a member's signing key, by the event that admitted it.
struct MemberApproval {
    event: EventId,
    app_id: AppId,
    actor: AuthKeyId,
    role: MemberRole,
}

/// Membership-changing operations observed in one causal past.
struct MembershipHistory {
    approvals: Vec<MemberApproval>,
    revocations: Vec<(EventId, AppId)>,
}

/// One operation a recovery passphrase signed, and the members before it.
struct RecoveryAction<'a> {
    recovery: &'a AppId,
    operation: &'a KeyringControlOperation,
    members: &'a BTreeMap<AppId, EffectiveMember>,
}

/// A member effective in one causal past: its signing keys and its role.
/// An app admitted as a recovery passphrase keeps the recovery role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EffectiveMember {
    pub(super) actors: BTreeSet<AuthKeyId>,
    pub(super) role: MemberRole,
}

impl From<KeyringId> for KeyringControlLog {
    fn from(keyring_id: KeyringId) -> Self {
        Self {
            keyring_id,
            events: BTreeMap::new(),
            causal: CausalGraph::new(),
        }
    }
}

impl KeyringControlLog {
    /// A local ancestor cannot make a partial remote keyring history complete.
    pub fn validate_manifest(&self, ids: &BTreeSet<EventId>) -> EventResult<()> {
        ManifestClosure(&self.causal).validate(ids)
    }

    #[must_use]
    pub fn keyring_id(&self) -> &KeyringId {
        &self.keyring_id
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    #[must_use]
    pub fn contains(&self, id: &EventId) -> bool {
        self.events.contains_key(id)
    }

    #[must_use]
    pub fn event(&self, id: &EventId) -> Option<&KeyringEvent> {
        self.events.get(id)
    }

    #[must_use]
    pub fn quarantined(&self) -> &BTreeMap<EventId, KeyringQuarantineReason> {
        self.causal.quarantined()
    }

    /// Every stored event id, including pending and quarantined events, so a
    /// provider union never loses bytes another replica may still resolve.
    #[must_use]
    pub fn event_ids(&self) -> Vec<EventId> {
        self.events.keys().cloned().collect()
    }

    /// Insert one event after envelope validation; unauthorized actors are
    /// quarantined together with their causal descendants.
    pub fn insert(
        mut self,
        event: KeyringEvent,
    ) -> Result<KeyringControlInsertion, KeyringControlRejection> {
        let id = match event.validate_envelope(&self.keyring_id) {
            Ok(id) => id,
            Err(cause) => {
                return Err(KeyringControlRejection {
                    log: Box::new(self),
                    cause,
                });
            }
        };
        if let Some(existing) = self.events.get_mut(&id) {
            // Unrecorded and annotated copies share a signed body. Keep verified
            // evidence regardless of arrival order, without replaying the operation.
            match existing.compare_copy(&event) {
                EventCopyComparison::KeepExisting => {}
                EventCopyComparison::PreferIncoming => *existing = event,
                EventCopyComparison::Diverged => {
                    return Err(KeyringControlRejection {
                        log: Box::new(self),
                        cause: KeyringControlError::DivergentCopies.into(),
                    });
                }
            }
            return Ok(KeyringControlInsertion {
                log: self,
                status: KeyringEventInsertStatus::Duplicate,
            });
        }
        if event.body.is_genesis() && self.genesis_id().is_some() {
            return Err(KeyringControlRejection {
                log: Box::new(self),
                cause: EventError::MultipleGenesisRoots,
            });
        }
        let Self {
            keyring_id,
            mut events,
            causal,
        } = self;
        let insertion = causal.insert(CausalEventInsertion {
            id: id.clone(),
            parents: event.body.parents.clone(),
        });
        events.insert(id.clone(), event);
        let log = Self {
            keyring_id,
            events,
            causal: insertion.graph,
        }
        .quarantine_unauthorized();
        let status = match (log.causal.quarantined().get(&id), insertion.status) {
            (Some(reason), _) => KeyringEventInsertStatus::Quarantined {
                reason: reason.clone(),
            },
            (None, CausalInsertStatus::Pending { missing_parents }) => {
                KeyringEventInsertStatus::Pending { missing_parents }
            }
            (None, CausalInsertStatus::Quarantined { reason }) => {
                KeyringEventInsertStatus::Quarantined { reason }
            }
            (None, CausalInsertStatus::Duplicate | CausalInsertStatus::Conflict) => {
                KeyringEventInsertStatus::Duplicate
            }
            (None, CausalInsertStatus::Applied) => KeyringEventInsertStatus::Applied,
        };
        Ok(KeyringControlInsertion { log, status })
    }

    /// Union stored or remote event bytes into the log.
    pub fn union_storage_bytes(
        self,
        batch: &[EventStorageBytes],
    ) -> Result<Self, KeyringControlRejection> {
        let mut log = self;
        for bytes in batch {
            let event = match KeyringEvent::parse_storage_bytes(bytes) {
                Ok(event) => event,
                Err(cause) => {
                    return Err(KeyringControlRejection {
                        log: Box::new(log),
                        cause,
                    });
                }
            };
            log = log.insert(event)?.log;
        }
        Ok(log)
    }

    #[must_use]
    pub fn genesis_id(&self) -> Option<&EventId> {
        self.events
            .iter()
            .find(|(_, event)| event.body.is_genesis())
            .map(|(id, _)| id)
    }

    /// Heads of the applicable (authorized, fully resolved) graph.
    #[must_use]
    pub fn applicable_heads(&self) -> Vec<EventId> {
        self.causal.applicable_history().heads()
    }

    /// Applicable events in deterministic causal order.
    pub fn ordered_applicable_events(&self) -> EventResult<Vec<(&EventId, &KeyringEvent)>> {
        let order = self
            .causal
            .applicable_history()
            .topological_order()
            .map_err(EventError::GraphCycle)?;
        order
            .iter()
            .map(|id| {
                self.events
                    .get_key_value(id)
                    .ok_or_else(|| EventError::MissingEvent {
                        event_id: id.clone(),
                    })
            })
            .collect()
    }

    #[must_use]
    pub fn is_ancestor(&self, ancestor: &EventId, descendant: &EventId) -> bool {
        self.causal.is_ancestor(ancestor, descendant)
    }

    fn ancestry(&self, parents: &[EventId]) -> BTreeSet<EventId> {
        let mut visited = BTreeSet::new();
        let mut stack = parents.to_vec();
        while let Some(id) = stack.pop() {
            if !visited.insert(id.clone()) {
                continue;
            }
            if let Some(event) = self.events.get(&id) {
                stack.extend(event.body.parents.iter().cloned());
            }
        }
        visited
    }

    fn membership_history(&self, events: &BTreeSet<EventId>) -> EventResult<MembershipHistory> {
        let mut approvals = Vec::new();
        let mut revocations = Vec::new();
        for id in events {
            let Some(event) = self.events.get(id) else {
                continue;
            };
            for operation in &event.body.operations {
                let (member, role) = match operation {
                    KeyringControlOperation::KeyringCreated { founder: member }
                    | KeyringControlOperation::MemberApproved { member, .. }
                    | KeyringControlOperation::MemberJoinedByInvite { member, .. } => {
                        (member, MemberRole::App)
                    }
                    KeyringControlOperation::RecoveryKeyAdded { member, .. } => {
                        (member, MemberRole::Recovery)
                    }
                    KeyringControlOperation::MemberRevoked { app_id } => {
                        revocations.push((id.clone(), app_id.clone()));
                        continue;
                    }
                    KeyringControlOperation::MemberJoinRequested { .. }
                    | KeyringControlOperation::MemberJoinDenied { .. }
                    | KeyringControlOperation::MemberInvited { .. }
                    | KeyringControlOperation::MemberRenamed { .. }
                    | KeyringControlOperation::VaultRegistered { .. }
                    | KeyringControlOperation::VaultDekGranted { .. }
                    | KeyringControlOperation::VaultRemoved { .. }
                    | KeyringControlOperation::ProviderMounted { .. }
                    | KeyringControlOperation::ProviderUnmounted { .. }
                    | KeyringControlOperation::KeyringNamed { .. }
                    | KeyringControlOperation::KeyringPublicNameSet { .. } => continue,
                };
                approvals.push(MemberApproval {
                    event: id.clone(),
                    app_id: member.app_id.clone(),
                    actor: member.signing_actor()?,
                    role,
                });
            }
        }
        Ok(MembershipHistory {
            approvals,
            revocations,
        })
    }

    /// Members whose latest approval in `events` causally follows every
    /// revocation of the same app. A concurrent revocation wins.
    pub(super) fn effective_members(
        &self,
        events: &BTreeSet<EventId>,
    ) -> EventResult<BTreeMap<AppId, EffectiveMember>> {
        let history = self.membership_history(events)?;
        let mut members: BTreeMap<AppId, EffectiveMember> = BTreeMap::new();
        for approval in history.approvals {
            let survives = history
                .revocations
                .iter()
                .filter(|(_, revoked)| *revoked == approval.app_id)
                .all(|(revocation, _)| self.causal.is_ancestor(revocation, &approval.event));
            if survives {
                let member = members
                    .entry(approval.app_id)
                    .or_insert_with(|| EffectiveMember {
                        actors: BTreeSet::new(),
                        role: approval.role,
                    });
                member.actors.insert(approval.actor);
                // An app admitted as a recovery passphrase keeps that role.
                member.role = match (member.role, approval.role) {
                    (MemberRole::App, MemberRole::App) => MemberRole::App,
                    (MemberRole::Recovery, MemberRole::App | MemberRole::Recovery)
                    | (MemberRole::App, MemberRole::Recovery) => MemberRole::Recovery,
                };
            }
        }
        Ok(members)
    }

    /// Why a member's event is refused: a recovery passphrase signs anything
    /// but an approval of a new app key on its own device or its own removal,
    /// or a recovery passphrase is added under an app that is a member.
    fn validate_member_action(
        event: &KeyringEvent,
        members: &BTreeMap<AppId, EffectiveMember>,
    ) -> Result<(), KeyringEventRejection> {
        let actor = &event.body.actor_id;
        let (acting_app, acting) = members
            .iter()
            .find(|(_, member)| member.actors.contains(actor))
            .ok_or_else(|| KeyringEventRejection::NonMember(actor.clone()))?;
        let mut operations = event.body.operations.iter();
        match acting.role {
            MemberRole::Recovery => operations
                .find(|operation| {
                    Self::refused_for_recovery(&RecoveryAction {
                        recovery: acting_app,
                        operation,
                        members,
                    })
                })
                .map_or(Ok(()), |_| {
                    Err(KeyringEventRejection::RecoveryActionDenied(
                        acting_app.clone(),
                    ))
                }),
            MemberRole::App => operations
                .find(|operation| match operation {
                    KeyringControlOperation::RecoveryKeyAdded { member, .. } => {
                        members.contains_key(&member.app_id)
                    }
                    KeyringControlOperation::KeyringCreated { .. }
                    | KeyringControlOperation::MemberJoinRequested { .. }
                    | KeyringControlOperation::MemberApproved { .. }
                    | KeyringControlOperation::MemberJoinDenied { .. }
                    | KeyringControlOperation::MemberInvited { .. }
                    | KeyringControlOperation::MemberJoinedByInvite { .. }
                    | KeyringControlOperation::MemberRevoked { .. }
                    | KeyringControlOperation::MemberRenamed { .. }
                    | KeyringControlOperation::VaultRegistered { .. }
                    | KeyringControlOperation::VaultDekGranted { .. }
                    | KeyringControlOperation::VaultRemoved { .. }
                    | KeyringControlOperation::ProviderMounted { .. }
                    | KeyringControlOperation::ProviderUnmounted { .. }
                    | KeyringControlOperation::KeyringNamed { .. }
                    | KeyringControlOperation::KeyringPublicNameSet { .. } => false,
                })
                .map_or(Ok(()), |_| {
                    Err(KeyringEventRejection::RecoveryAlreadyMember)
                }),
        }
    }

    /// Whether a recovery passphrase may not sign this operation: it may
    /// approve an app key that is no member, on its own device, and revoke
    /// itself; nothing else.
    fn refused_for_recovery(action: &RecoveryAction<'_>) -> bool {
        match action.operation {
            KeyringControlOperation::MemberApproved {
                member,
                device: MemberDevice::Own,
                ..
            } => action.members.contains_key(&member.app_id),
            KeyringControlOperation::MemberRevoked { app_id } => app_id != action.recovery,
            KeyringControlOperation::MemberApproved {
                device: MemberDevice::SameAs { .. },
                ..
            }
            | KeyringControlOperation::KeyringCreated { .. }
            | KeyringControlOperation::MemberJoinRequested { .. }
            | KeyringControlOperation::MemberJoinDenied { .. }
            | KeyringControlOperation::MemberInvited { .. }
            | KeyringControlOperation::MemberJoinedByInvite { .. }
            | KeyringControlOperation::RecoveryKeyAdded { .. }
            | KeyringControlOperation::MemberRenamed { .. }
            | KeyringControlOperation::VaultRegistered { .. }
            | KeyringControlOperation::VaultDekGranted { .. }
            | KeyringControlOperation::VaultRemoved { .. }
            | KeyringControlOperation::ProviderMounted { .. }
            | KeyringControlOperation::ProviderUnmounted { .. }
            | KeyringControlOperation::KeyringNamed { .. }
            | KeyringControlOperation::KeyringPublicNameSet { .. } => true,
        }
    }

    fn validate_authorization(&self, id: &EventId) -> Result<(), KeyringEventRejection> {
        let Some(event) = self.events.get(id) else {
            return Ok(());
        };
        if event.body.is_genesis() || event.is_self_signed_join_request() {
            return Ok(());
        }
        if event.invite_join().is_some() {
            return self.validate_invite_join(id, event);
        }
        let members = self
            .effective_members(&self.ancestry(&event.body.parents))
            .map_err(|cause| {
                KeyringEventRejection::InvalidHistory(Arc::new(KeyringEvidenceFailure {
                    event: id.clone(),
                    cause,
                }))
            })?;
        Self::validate_member_action(event, &members)?;
        self.validate_recovery_authority(id, event, &members)
    }

    /// Why an event a recovery passphrase signed is refused although its
    /// causal past still lists it: the log holds an authorized revocation of
    /// that passphrase the event does not causally precede. A revoked
    /// passphrase's words cannot add a device by building on heads from
    /// before its removal.
    fn validate_recovery_authority(
        &self,
        id: &EventId,
        event: &KeyringEvent,
        members: &BTreeMap<AppId, EffectiveMember>,
    ) -> Result<(), KeyringEventRejection> {
        let actor = &event.body.actor_id;
        let Some((recovery, _)) = members.iter().find(|(_, member)| {
            member.actors.contains(actor) && matches!(member.role, MemberRole::Recovery)
        }) else {
            return Ok(());
        };
        for revocation_id in self.causal.applicable_history().ids() {
            if revocation_id == id || self.causal.is_ancestor(id, revocation_id) {
                continue;
            }
            let Some(revocation) = self.events.get(revocation_id) else {
                continue;
            };
            let revokes = revocation.body.operations.iter().any(|operation| {
                matches!(operation, KeyringControlOperation::MemberRevoked { app_id } if app_id == recovery)
            });
            if !revokes {
                continue;
            }
            // Only a revocation its signer was entitled to make counts.
            let signer_was_member = self
                .effective_members(&self.ancestry(&revocation.body.parents))
                .map_err(|cause| {
                    KeyringEventRejection::InvalidHistory(Arc::new(KeyringEvidenceFailure {
                        event: revocation_id.clone(),
                        cause,
                    }))
                })?
                .values()
                .any(|member| member.actors.contains(&revocation.body.actor_id));
            if signer_was_member {
                return Err(KeyringEventRejection::RecoveryRevoked {
                    recovery: recovery.clone(),
                    revocation: revocation_id.clone(),
                });
            }
        }
        Ok(())
    }

    fn quarantine_unauthorized(mut self) -> Self {
        loop {
            let candidates = self
                .causal
                .applicable_history()
                .ids()
                .cloned()
                .collect::<Vec<_>>();
            let mut changed = false;
            for id in candidates {
                let Err(reason) = self.validate_authorization(&id) else {
                    continue;
                };
                self.causal = self.causal.quarantine(CausalQuarantine {
                    id,
                    reason: KeyringQuarantineReason::Policy(reason),
                });
                changed = true;
            }
            if !changed {
                return self;
            }
        }
    }

    /// Stored bytes for every event, for provider unions.
    pub fn storage_bytes(&self) -> EventResult<Vec<(EventId, EventStorageBytes)>> {
        self.events
            .iter()
            .map(|(id, event)| Ok((id.clone(), event.serialize_storage_yaml()?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {

    use crate::keyring_control::test_fixtures::*;
    use nook_auth2::{KeyringPublicName, PublicKeyringLabel};
    use std::collections::BTreeSet;

    #[test]
    fn keyring_manifest_requires_admitted_ancestry_even_on_a_warm_device() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let mut incomplete = fixture.log.event_ids().into_iter().collect::<BTreeSet<_>>();
        let joiner = Installation::new();
        fixture.request_join(&joiner)?;
        let founder = fixture.founder();
        let (renamed, _) = fixture.append(
            &founder,
            vec![rename(fixture.founder.app.app_id(), "New label")],
        )?;
        incomplete.insert(renamed.id()?);
        assert!(fixture.log.validate_manifest(&incomplete).is_err());
        let complete = fixture.log.event_ids().into_iter().collect();
        fixture.log.validate_manifest(&complete)?;
        let outsider = Installation::new();
        fixture.append(
            &outsider,
            vec![rename(fixture.founder.app.app_id(), "Taken over")],
        )?;
        fixture.log.validate_manifest(&complete)?;
        assert!(
            fixture
                .log
                .validate_manifest(&fixture.log.event_ids().into_iter().collect())
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn outsiders_can_only_request_to_join() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let outsider = Installation::new();
        let (_, status) = fixture.append(
            &outsider,
            vec![rename(fixture.founder.app.app_id(), "Taken over")],
        )?;
        assert!(matches!(
            status,
            KeyringEventInsertStatus::Quarantined {
                reason: KeyringQuarantineReason::Policy(KeyringEventRejection::NonMember(_))
            }
        ));
        assert_eq!(
            member_label(&fixture.state()?, fixture.founder.app.app_id()),
            "Laptop"
        );

        // A join request must be signed by the member it names.
        let impersonated = fixture.log.build_append(
            vec![KeyringControlOperation::MemberJoinRequested {
                member: Installation::new().keys("Someone else"),
            }],
            &outsider.signing(&fixture.at),
        )?;
        assert!(fixture.log.clone().insert(impersonated).is_err());

        // An outsider cannot approve itself.
        let self_approval = fixture.log.build_append(
            vec![KeyringControlOperation::MemberApproved {
                member: outsider.keys("Intruder"),
                vault_deks: Vec::new(),
                device: MemberDevice::Own,
            }],
            &outsider.signing(&fixture.at),
        )?;
        let inserted = fixture.log.clone().insert(self_approval)?;
        assert!(matches!(
            inserted.status,
            KeyringEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            KeyringControlState::project(&inserted.log)?.members.len(),
            1
        );
        Ok(())
    }

    #[test]
    fn a_public_name_requires_a_causally_active_app_member() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let founder = fixture.founder();
        let phone = Installation::new();
        let name = PublicKeyringLabel::parse("Team")?;
        let operation = KeyringControlOperation::KeyringPublicNameSet { name: name.clone() };
        let (_, outsider) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            outsider,
            KeyringEventInsertStatus::Quarantined { .. }
        ));

        fixture.request_join(&phone)?;
        let (_, pending) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            pending,
            KeyringEventInsertStatus::Quarantined { .. }
        ));
        let denied = fixture.state()?.denial_operation(phone.app.app_id())?;
        fixture.append(&founder, vec![denied])?;
        let (_, denied) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            denied,
            KeyringEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(fixture.state()?.public_name, KeyringPublicName::Unpublished);

        let approval = fixture
            .state()?
            .addition_operation(&KeyringMemberAddition {
                member: &phone.keys("Phone"),
                device: &MemberDevice::Own,
                vaults: &[],
            })?;
        fixture.append(&founder, vec![approval])?;
        let (_, active) = fixture.append(&phone, vec![operation])?;
        assert_eq!(active, KeyringEventInsertStatus::Applied);

        let revoke = fixture.state()?.revocation_operation(phone.app.app_id())?;
        fixture.append(&founder, vec![revoke])?;
        let (_, revoked) = fixture.append(
            &phone,
            vec![KeyringControlOperation::KeyringPublicNameSet {
                name: PublicKeyringLabel::parse("Spoofed")?,
            }],
        )?;
        assert!(matches!(
            revoked,
            KeyringEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            fixture.state()?.public_name,
            KeyringPublicName::Published(name)
        );
        Ok(())
    }

    #[test]
    fn signed_public_names_converge_and_tampering_fails() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let sign = fixture.founder.signing(&fixture.at);
        let operation = |label| {
            Ok::<_, anyhow::Error>(KeyringControlOperation::KeyringPublicNameSet {
                name: PublicKeyringLabel::parse(label)?,
            })
        };
        let first = fixture.log.build_append(vec![operation("First")?], &sign)?;
        let second = fixture
            .log
            .build_append(vec![operation("Second")?], &sign)?;
        let mut forged = first.clone();
        forged.body.operations = vec![operation("Forged")?];
        assert!(fixture.log.clone().insert(forged).is_err());
        let forward = fixture
            .log
            .clone()
            .insert(first.clone())?
            .log
            .insert(second.clone())?
            .log;
        let backward = fixture.log.insert(second)?.log.insert(first)?.log;
        assert_eq!(
            KeyringControlState::project(&forward)?,
            KeyringControlState::project(&backward)?
        );
        let name = PublicKeyringLabel::parse("Latest")?;
        let latest = forward.build_append(
            vec![KeyringControlOperation::KeyringPublicNameSet { name: name.clone() }],
            &sign,
        )?;
        let final_log = forward.insert(latest)?.log;
        assert_eq!(
            KeyringControlState::project(&final_log)?.public_name,
            KeyringPublicName::Published(name)
        );
        Ok(())
    }

    #[test]
    fn concurrent_revocation_wins_over_concurrent_reapproval() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let second = Installation::new();
        fixture.request_join(&second)?;
        let approval = fixture
            .state()?
            .approval_operation(&KeyringApprovalRequest {
                app_id: second.app.app_id(),
                vaults: &[],
            })?;
        let founder = fixture.founder();
        fixture.append(&founder, vec![approval])?;

        // Two members act concurrently from the same heads.
        let base = fixture.log.clone();
        let revoke = base.build_append(
            vec![KeyringControlOperation::MemberRevoked {
                app_id: second.app.app_id().clone(),
            }],
            &founder.signing(&fixture.at),
        )?;
        let reapprove = base.build_append(
            vec![KeyringControlOperation::MemberApproved {
                member: second.keys("Phone"),
                vault_deks: Vec::new(),
                device: MemberDevice::Own,
            }],
            &second.signing(&fixture.at),
        )?;
        let one_order = base
            .clone()
            .insert(revoke.clone())?
            .log
            .insert(reapprove.clone())?
            .log;
        let other_order = base.insert(reapprove)?.log.insert(revoke)?.log;
        let first = KeyringControlState::project(&one_order)?;
        let second_state = KeyringControlState::project(&other_order)?;
        assert_eq!(first, second_state);
        assert!(first.member(second.app.app_id()).is_none());
        Ok(())
    }
}
