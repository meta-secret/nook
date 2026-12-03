//! Causal identity control graph with actor authorization.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::collections::{BTreeMap, BTreeSet};

use nook_auth2::{AppId, AuthKeyId, IdentityId, IdentityInviteId};
use nook_replication::{CausalEventInsertion, CausalGraph, CausalInsertStatus, CausalQuarantine};

use super::wire::{
    IdentityControlOperation, IdentityEvent, IdentityInvite, IdentityInviteProof, MemberDevice,
};
use crate::{EventError, EventId, EventResult, EventStorageBytes};

/// Outcome of inserting one identity control event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityEventInsertStatus {
    Applied,
    Pending { missing_parents: Vec<EventId> },
    Quarantined { reason: String },
    Duplicate,
}

/// Validated, causally indexed identity control events for one identity.
#[derive(Debug, Clone)]
pub struct IdentityControlLog {
    identity_id: IdentityId,
    events: BTreeMap<EventId, IdentityEvent>,
    causal: CausalGraph<EventId>,
}

/// A rejected insertion returns the unchanged log with its cause.
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
pub struct IdentityControlRejection {
    pub log: Box<IdentityControlLog>,
    #[source]
    pub cause: EventError,
}

/// Result of inserting one event: the updated log and its status.
#[derive(Debug)]
pub struct IdentityControlInsertion {
    pub log: IdentityControlLog,
    pub status: IdentityEventInsertStatus,
}

/// What a member may sign: an app key acts for the identity; a recovery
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
    operation: &'a IdentityControlOperation,
    members: &'a BTreeMap<AppId, EffectiveMember>,
}

/// A member effective in one causal past: its signing keys and its role.
/// An app admitted as a recovery passphrase keeps the recovery role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EffectiveMember {
    pub(super) actors: BTreeSet<AuthKeyId>,
    pub(super) role: MemberRole,
}

impl IdentityControlLog {
    #[must_use]
    pub fn new(identity_id: IdentityId) -> Self {
        Self {
            identity_id,
            events: BTreeMap::new(),
            causal: CausalGraph::new(),
        }
    }

    #[must_use]
    pub fn identity_id(&self) -> &IdentityId {
        &self.identity_id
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
    pub fn event(&self, id: &EventId) -> Option<&IdentityEvent> {
        self.events.get(id)
    }

    #[must_use]
    pub fn quarantined(&self) -> &BTreeMap<EventId, String> {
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
        self,
        event: IdentityEvent,
    ) -> Result<IdentityControlInsertion, IdentityControlRejection> {
        let id = match event.validate_envelope(&self.identity_id) {
            Ok(id) => id,
            Err(cause) => {
                return Err(IdentityControlRejection {
                    log: Box::new(self),
                    cause,
                });
            }
        };
        if self.events.contains_key(&id) {
            return Ok(IdentityControlInsertion {
                log: self,
                status: IdentityEventInsertStatus::Duplicate,
            });
        }
        if event.body.is_genesis() && self.genesis_id().is_some() {
            return Err(IdentityControlRejection {
                log: Box::new(self),
                cause: EventError::MultipleGenesisRoots,
            });
        }
        let Self {
            identity_id,
            mut events,
            causal,
        } = self;
        let insertion = causal.insert(CausalEventInsertion {
            id: id.clone(),
            parents: event.body.parents.clone(),
        });
        events.insert(id.clone(), event);
        let log = Self {
            identity_id,
            events,
            causal: insertion.graph,
        }
        .quarantine_unauthorized();
        let status = match (log.causal.quarantined().get(&id), insertion.status) {
            (Some(reason), _) => IdentityEventInsertStatus::Quarantined {
                reason: reason.clone(),
            },
            (None, CausalInsertStatus::Pending { missing_parents }) => {
                IdentityEventInsertStatus::Pending { missing_parents }
            }
            (None, CausalInsertStatus::Quarantined { reason }) => {
                IdentityEventInsertStatus::Quarantined { reason }
            }
            (None, CausalInsertStatus::Duplicate | CausalInsertStatus::Conflict) => {
                IdentityEventInsertStatus::Duplicate
            }
            (None, CausalInsertStatus::Applied) => IdentityEventInsertStatus::Applied,
        };
        Ok(IdentityControlInsertion { log, status })
    }

    /// Union stored or remote event bytes into the log.
    pub fn union_storage_bytes(
        self,
        batch: &[EventStorageBytes],
    ) -> Result<Self, IdentityControlRejection> {
        let mut log = self;
        for bytes in batch {
            let event = match IdentityEvent::parse_storage_bytes(bytes) {
                Ok(event) => event,
                Err(cause) => {
                    return Err(IdentityControlRejection {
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
        let applicable = self
            .causal
            .applicable_ids()
            .into_iter()
            .cloned()
            .collect::<BTreeSet<_>>();
        let referenced = applicable
            .iter()
            .filter_map(|id| self.events.get(id))
            .flat_map(|event| event.body.parents.iter().cloned())
            .collect::<BTreeSet<_>>();
        applicable
            .into_iter()
            .filter(|id| !referenced.contains(id))
            .collect()
    }

    /// Applicable events in deterministic causal order.
    pub fn ordered_applicable_events(&self) -> EventResult<Vec<(&EventId, &IdentityEvent)>> {
        let order = self
            .causal
            .topological_order()
            .map_err(|_| EventError::GraphCycle)?;
        order
            .iter()
            .map(|id| {
                self.events
                    .get_key_value(id)
                    .ok_or_else(|| EventError::MissingEvent {
                        event_id: id.as_str().to_owned(),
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
                    IdentityControlOperation::IdentityCreated { founder: member }
                    | IdentityControlOperation::MemberApproved { member, .. }
                    | IdentityControlOperation::MemberJoinedByInvite { member, .. } => {
                        (member, MemberRole::App)
                    }
                    IdentityControlOperation::RecoveryKeyAdded { member, .. } => {
                        (member, MemberRole::Recovery)
                    }
                    IdentityControlOperation::MemberRevoked { app_id } => {
                        revocations.push((id.clone(), app_id.clone()));
                        continue;
                    }
                    IdentityControlOperation::MemberJoinRequested { .. }
                    | IdentityControlOperation::MemberJoinDenied { .. }
                    | IdentityControlOperation::MemberInvited { .. }
                    | IdentityControlOperation::MemberRenamed { .. }
                    | IdentityControlOperation::VaultRegistered { .. }
                    | IdentityControlOperation::VaultDekGranted { .. }
                    | IdentityControlOperation::VaultRemoved { .. }
                    | IdentityControlOperation::ProviderMounted { .. }
                    | IdentityControlOperation::ProviderUnmounted { .. }
                    | IdentityControlOperation::IdentityNamed { .. }
                    | IdentityControlOperation::IdentityPublicNameSet { .. } => continue,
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
    fn member_action_rejection(
        event: &IdentityEvent,
        members: &BTreeMap<AppId, EffectiveMember>,
    ) -> Option<String> {
        let actor = &event.body.actor_id;
        let (acting_app, acting) = members
            .iter()
            .find(|(_, member)| member.actors.contains(actor))?;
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
                .map(|_| {
                    format!(
                        "Recovery passphrase {acting_app} may only approve a new app key on its own device or remove itself"
                    )
                }),
            MemberRole::App => operations
                .find(|operation| match operation {
                    IdentityControlOperation::RecoveryKeyAdded { member, .. } => {
                        members.contains_key(&member.app_id)
                    }
                    IdentityControlOperation::IdentityCreated { .. }
                    | IdentityControlOperation::MemberJoinRequested { .. }
                    | IdentityControlOperation::MemberApproved { .. }
                    | IdentityControlOperation::MemberJoinDenied { .. }
                    | IdentityControlOperation::MemberInvited { .. }
                    | IdentityControlOperation::MemberJoinedByInvite { .. }
                    | IdentityControlOperation::MemberRevoked { .. }
                    | IdentityControlOperation::MemberRenamed { .. }
                    | IdentityControlOperation::VaultRegistered { .. }
                    | IdentityControlOperation::VaultDekGranted { .. }
                    | IdentityControlOperation::VaultRemoved { .. }
                    | IdentityControlOperation::ProviderMounted { .. }
                    | IdentityControlOperation::ProviderUnmounted { .. }
                    | IdentityControlOperation::IdentityNamed { .. }
                    | IdentityControlOperation::IdentityPublicNameSet { .. } => false,
                })
                .map(|_| "A recovery passphrase must be a new member of the identity".to_owned()),
        }
    }

    /// Whether a recovery passphrase may not sign this operation: it may
    /// approve an app key that is no member, on its own device, and revoke
    /// itself; nothing else.
    fn refused_for_recovery(action: &RecoveryAction<'_>) -> bool {
        match action.operation {
            IdentityControlOperation::MemberApproved {
                member,
                device: MemberDevice::Own,
                ..
            } => action.members.contains_key(&member.app_id),
            IdentityControlOperation::MemberRevoked { app_id } => app_id != action.recovery,
            IdentityControlOperation::MemberApproved {
                device: MemberDevice::SameAs { .. },
                ..
            }
            | IdentityControlOperation::IdentityCreated { .. }
            | IdentityControlOperation::MemberJoinRequested { .. }
            | IdentityControlOperation::MemberJoinDenied { .. }
            | IdentityControlOperation::MemberInvited { .. }
            | IdentityControlOperation::MemberJoinedByInvite { .. }
            | IdentityControlOperation::RecoveryKeyAdded { .. }
            | IdentityControlOperation::MemberRenamed { .. }
            | IdentityControlOperation::VaultRegistered { .. }
            | IdentityControlOperation::VaultDekGranted { .. }
            | IdentityControlOperation::VaultRemoved { .. }
            | IdentityControlOperation::ProviderMounted { .. }
            | IdentityControlOperation::ProviderUnmounted { .. }
            | IdentityControlOperation::IdentityNamed { .. }
            | IdentityControlOperation::IdentityPublicNameSet { .. } => true,
        }
    }

    /// The invite a member issued in `parents`' causal history.
    fn issued_invite(
        &self,
        parents: &[EventId],
        invite_id: &IdentityInviteId,
    ) -> Option<&IdentityInvite> {
        self.ancestry(parents)
            .iter()
            .filter_map(|ancestor| self.events.get(ancestor))
            .flat_map(|event| event.body.operations.iter())
            .find_map(|operation| match operation {
                IdentityControlOperation::MemberInvited { invite }
                    if &invite.invite_id == invite_id =>
                {
                    Some(invite)
                }
                _ => None,
            })
    }

    /// The invite a member issued in this log's applicable history.
    #[must_use]
    pub fn issued_invite_now(&self, invite_id: &IdentityInviteId) -> Option<&IdentityInvite> {
        self.issued_invite(&self.applicable_heads(), invite_id)
    }

    /// The installation that redeemed the invite in the applicable signed history.
    #[must_use]
    pub fn invite_claimant(&self, invite_id: &IdentityInviteId) -> Option<&AppId> {
        self.causal
            .applicable_ids()
            .into_iter()
            .filter_map(|id| self.events.get(id)?.invite_join())
            .find_map(|(joined, member, _)| (joined == invite_id).then_some(&member.app_id))
    }

    /// An invite join stands when its invite was issued before it and the
    /// invite key proves the joiner's keys.
    fn invite_join_holds(&self, event: &IdentityEvent) -> bool {
        let Some((invite_id, member, signature)) = event.invite_join() else {
            return false;
        };
        self.issued_invite(&event.body.parents, invite_id)
            .is_some_and(|invite| {
                IdentityInviteProof {
                    identity_id: &self.identity_id,
                    invite_id,
                    member,
                }
                .verify(invite, signature)
                .is_ok()
            })
    }

    /// Why an invite join is refused: no issued invite, a failed proof, or
    /// an invite another join already used. Of several joins on one invite,
    /// the lowest event id wins, so every replica keeps the same one.
    fn invite_join_rejection(&self, id: &EventId, event: &IdentityEvent) -> Option<String> {
        let (invite_id, _, _) = event.invite_join()?;
        if !self.invite_join_holds(event) {
            return Some(format!(
                "Invite {invite_id} was not issued in causal history or its proof does not verify"
            ));
        }
        let used_first = self.events.iter().any(|(other_id, other)| {
            other_id < id
                && other
                    .invite_join()
                    .is_some_and(|(other_invite, _, _)| other_invite == invite_id)
                && self.invite_join_holds(other)
        });
        used_first.then(|| format!("Invite {invite_id} was already used"))
    }

    #[expect(
        clippy::match_bool,
        reason = "membership in the causal past is matched through a native pattern"
    )]
    fn unauthorized_reason(&self, id: &EventId) -> EventResult<Option<String>> {
        let Some(event) = self.events.get(id) else {
            return Ok(None);
        };
        if event.body.is_genesis() || event.is_self_signed_join_request() {
            return Ok(None);
        }
        if event.invite_join().is_some() {
            return Ok(self.invite_join_rejection(id, event));
        }
        let members = self.effective_members(&self.ancestry(&event.body.parents))?;
        let is_member = members
            .values()
            .any(|member| member.actors.contains(&event.body.actor_id));
        match is_member {
            true => match Self::member_action_rejection(event, &members) {
                Some(reason) => Ok(Some(reason)),
                None => self.revoked_recovery_rejection(id, event, &members),
            },
            false => Ok(Some(format!(
                "Identity actor {} was not an identity member in causal history",
                event.body.actor_id
            ))),
        }
    }

    /// Why an event a recovery passphrase signed is refused although its
    /// causal past still lists it: the log holds an authorized revocation of
    /// that passphrase the event does not causally precede. A revoked
    /// passphrase's words cannot add a device by building on heads from
    /// before its removal.
    fn revoked_recovery_rejection(
        &self,
        id: &EventId,
        event: &IdentityEvent,
        members: &BTreeMap<AppId, EffectiveMember>,
    ) -> EventResult<Option<String>> {
        let actor = &event.body.actor_id;
        let Some((recovery, _)) = members.iter().find(|(_, member)| {
            member.actors.contains(actor) && matches!(member.role, MemberRole::Recovery)
        }) else {
            return Ok(None);
        };
        let applicable = self.causal.applicable_ids();
        for revocation_id in applicable {
            if revocation_id == id || self.causal.is_ancestor(id, revocation_id) {
                continue;
            }
            let Some(revocation) = self.events.get(revocation_id) else {
                continue;
            };
            let revokes = revocation.body.operations.iter().any(|operation| {
                matches!(operation, IdentityControlOperation::MemberRevoked { app_id } if app_id == recovery)
            });
            if !revokes {
                continue;
            }
            // Only a revocation its signer was entitled to make counts.
            let signer_was_member = self
                .effective_members(&self.ancestry(&revocation.body.parents))?
                .values()
                .any(|member| member.actors.contains(&revocation.body.actor_id));
            if signer_was_member {
                return Ok(Some(format!(
                    "Recovery passphrase {recovery} was removed by {revocation_id}, which this event does not precede"
                )));
            }
        }
        Ok(None)
    }

    fn quarantine_unauthorized(mut self) -> Self {
        loop {
            let candidates = self
                .causal
                .applicable_ids()
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
            let mut changed = false;
            for id in candidates {
                let reason = match self.unauthorized_reason(&id) {
                    Ok(Some(reason)) => reason,
                    Ok(None) => continue,
                    Err(error) => error.to_string(),
                };
                self.causal = self.causal.quarantine(CausalQuarantine { id, reason });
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
    #![allow(clippy::too_many_lines)]

    use crate::identity_control::test_fixtures::*;
    use nook_auth2::{IdentityPublicName, PublicKeyringLabel};

    #[test]
    fn outsiders_can_only_request_to_join() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let outsider = Installation::new()?;
        let (_, status) = fixture.append(
            &outsider,
            vec![rename(fixture.founder.app.app_id(), "Taken over")],
        )?;
        assert!(matches!(
            status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            member_label(&fixture.state()?, fixture.founder.app.app_id()),
            "Laptop"
        );

        // A join request must be signed by the member it names.
        let impersonated = fixture.log.build_append(
            vec![IdentityControlOperation::MemberJoinRequested {
                member: Installation::new()?.keys("Someone else"),
            }],
            &outsider.signing(&fixture.at),
        )?;
        assert!(fixture.log.clone().insert(impersonated).is_err());

        // An outsider cannot approve itself.
        let self_approval = fixture.log.build_append(
            vec![IdentityControlOperation::MemberApproved {
                member: outsider.keys("Intruder"),
                vault_deks: Vec::new(),
                device: MemberDevice::Own,
            }],
            &outsider.signing(&fixture.at),
        )?;
        let inserted = fixture.log.clone().insert(self_approval)?;
        assert!(matches!(
            inserted.status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            IdentityControlState::project(&inserted.log)?.members.len(),
            1
        );
        Ok(())
    }

    #[test]
    fn a_public_name_requires_a_causally_active_app_member() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let founder = fixture.founder();
        let phone = Installation::new()?;
        let name = PublicKeyringLabel::parse("Team")?;
        let operation = IdentityControlOperation::IdentityPublicNameSet { name: name.clone() };
        let (_, outsider) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            outsider,
            IdentityEventInsertStatus::Quarantined { .. }
        ));

        fixture.request_join(&phone)?;
        let (_, pending) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            pending,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        let denied = fixture.state()?.denial_operation(phone.app.app_id())?;
        fixture.append(&founder, vec![denied])?;
        let (_, denied) = fixture.append(&phone, vec![operation.clone()])?;
        assert!(matches!(
            denied,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            fixture.state()?.public_name,
            IdentityPublicName::Unpublished
        );

        let approval = fixture
            .state()?
            .addition_operation(&IdentityMemberAddition {
                member: &phone.keys("Phone"),
                device: &MemberDevice::Own,
                vaults: &[],
            })?;
        fixture.append(&founder, vec![approval])?;
        let (_, active) = fixture.append(&phone, vec![operation])?;
        assert_eq!(active, IdentityEventInsertStatus::Applied);

        let revoke = fixture.state()?.revocation_operation(phone.app.app_id())?;
        fixture.append(&founder, vec![revoke])?;
        let (_, revoked) = fixture.append(
            &phone,
            vec![IdentityControlOperation::IdentityPublicNameSet {
                name: PublicKeyringLabel::parse("Spoofed")?,
            }],
        )?;
        assert!(matches!(
            revoked,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert_eq!(
            fixture.state()?.public_name,
            IdentityPublicName::Published(name)
        );
        Ok(())
    }

    #[test]
    fn signed_public_names_converge_and_tampering_fails() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let sign = fixture.founder.signing(&fixture.at);
        let operation = |label| {
            Ok::<_, anyhow::Error>(IdentityControlOperation::IdentityPublicNameSet {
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
            IdentityControlState::project(&forward)?,
            IdentityControlState::project(&backward)?
        );
        let name = PublicKeyringLabel::parse("Latest")?;
        let latest = forward.build_append(
            vec![IdentityControlOperation::IdentityPublicNameSet { name: name.clone() }],
            &sign,
        )?;
        let final_log = forward.insert(latest)?.log;
        assert_eq!(
            IdentityControlState::project(&final_log)?.public_name,
            IdentityPublicName::Published(name)
        );
        Ok(())
    }

    #[test]
    fn concurrent_revocation_wins_over_concurrent_reapproval() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let second = Installation::new()?;
        fixture.request_join(&second)?;
        let approval = fixture
            .state()?
            .approval_operation(&IdentityApprovalRequest {
                app_id: second.app.app_id(),
                vaults: &[],
            })?;
        let founder = fixture.founder();
        fixture.append(&founder, vec![approval])?;

        // Two members act concurrently from the same heads.
        let base = fixture.log.clone();
        let revoke = base.build_append(
            vec![IdentityControlOperation::MemberRevoked {
                app_id: second.app.app_id().clone(),
            }],
            &founder.signing(&fixture.at),
        )?;
        let reapprove = base.build_append(
            vec![IdentityControlOperation::MemberApproved {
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
        let first = IdentityControlState::project(&one_order)?;
        let second_state = IdentityControlState::project(&other_order)?;
        assert_eq!(first, second_state);
        assert!(first.member(second.app.app_id()).is_none());
        Ok(())
    }

    #[test]
    fn an_invite_holder_joins_with_its_vault_keys_and_no_approval() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = fixture.register_vault(&keys, &store_id)?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        assert!(fixture.log.issued_invite_now(&invite_id).is_some());
        assert_eq!(fixture.log.invite_claimant(&invite_id), None);

        assert_eq!(fixture.state()?.device_members().count(), 1);
        let joiner = Installation::new()?;
        let vaults = [OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &epoch,
            keys: &keys,
        }];
        let join = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &invite_id,
                invite_key: &invite_key,
                vaults: &vaults,
            },
        )?;
        let inserted = fixture.log.clone().insert(join.clone())?;
        assert_eq!(inserted.status, IdentityEventInsertStatus::Applied);
        assert_eq!(
            IdentityControlState::project(&inserted.log)?
                .device_members()
                .count(),
            2
        );
        // Replaying the same signed claim on refresh must not add another device.
        fixture.log = inserted.log.insert(join)?.log;

        let state = fixture.state()?;
        assert_eq!(
            fixture.log.invite_claimant(&invite_id),
            Some(joiner.app.app_id())
        );
        assert!(state.member(joiner.app.app_id()).is_some());
        assert!(state.pending_joins.is_empty());
        assert_eq!(state.device_members().count(), 2);
        let Some(vault) = state.vault(&store_id) else {
            anyhow::bail!("the vault stays registered");
        };
        let IdentityVaultDekLookup::Granted(dek) = vault.current_dek_for(joiner.app.app_id())
        else {
            anyhow::bail!("the joiner holds the vault's current DEK");
        };
        assert_eq!(
            joiner
                .app
                .decrypt_envelope(&dek.secrets_key_ciphertext)?
                .as_str(),
            keys.secrets_key.as_str()
        );
        // Now a member, the joiner may act on the identity.
        let (_, status) = fixture.append(&joiner, vec![rename(joiner.app.app_id(), "Phone 2")])?;
        assert_eq!(status, IdentityEventInsertStatus::Applied);
        let revoke = fixture.state()?.revocation_operation(joiner.app.app_id())?;
        fixture.append(&fixture.founder(), vec![revoke])?;
        assert_eq!(fixture.state()?.device_members().count(), 1);
        Ok(())
    }

    #[test]
    fn a_join_needs_an_invite_a_member_issued_and_its_key() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let joiner = Installation::new()?;

        // No invite was issued for this id.
        let unissued = IdentityInviteId::generate()?;
        let stray_key = signing_key();
        let join = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &unissued,
                invite_key: &stray_key,
                vaults: &[],
            },
        )?;
        let inserted = fixture.log.clone().insert(join)?;
        assert!(matches!(
            inserted.status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));

        // The invite exists, but the proof is made with another key.
        let (invite_id, _) = fixture.issue_invite()?;
        let forged = fixture.invite_join_event(
            &joiner,
            &InviteJoinFixture {
                invite_id: &invite_id,
                invite_key: &stray_key,
                vaults: &[],
            },
        )?;
        let inserted = fixture.log.clone().insert(forged)?;
        assert!(matches!(
            inserted.status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert!(
            IdentityControlState::project(&inserted.log)?
                .member(joiner.app.app_id())
                .is_none()
        );

        // An outsider cannot issue an invite and then use it.
        let outsider = Installation::new()?;
        let outsider_invite = IdentityInviteId::generate()?;
        let outsider_key = signing_key();
        let expires_at = IsoTimestamp::from_trusted("2026-10-13T00:00:00Z".to_owned());
        let (_, status) = fixture.append(
            &outsider,
            vec![
                IdentityInviteIssue {
                    invite_id: &outsider_invite,
                    invite_key: &outsider_key,
                    expires_at: &expires_at,
                }
                .operation(),
            ],
        )?;
        assert!(matches!(
            status,
            IdentityEventInsertStatus::Quarantined { .. }
        ));
        assert!(fixture.log.issued_invite_now(&outsider_invite).is_none());
        Ok(())
    }

    #[test]
    fn an_invite_join_is_signed_by_the_member_it_adds() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        let joiner = Installation::new()?;
        let impostor = Installation::new()?;
        let operation = IdentityInviteJoin {
            identity_id: &fixture.identity_id,
            invite_id: &invite_id,
            invite_key: &invite_key,
            member: &joiner.keys("Phone"),
            vaults: &[],
        }
        .operation()?;
        let event = fixture
            .log
            .build_append(vec![operation], &impostor.signing(&fixture.at))?;
        assert!(fixture.log.clone().insert(event).is_err());
        Ok(())
    }

    #[test]
    fn an_invite_admits_one_device_in_any_delivery_order() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let (invite_id, invite_key) = fixture.issue_invite()?;
        let first = Installation::new()?;
        let second = Installation::new()?;
        let join = InviteJoinFixture {
            invite_id: &invite_id,
            invite_key: &invite_key,
            vaults: &[],
        };
        // Both joins build on the same heads: concurrent uses of one invite.
        let one = fixture.invite_join_event(&first, &join)?;
        let other = fixture.invite_join_event(&second, &join)?;
        let base = fixture.log.clone();
        let forward = base
            .clone()
            .insert(one.clone())?
            .log
            .insert(other.clone())?
            .log;
        let backward = base.insert(other)?.log.insert(one)?.log;
        let forward_state = IdentityControlState::project(&forward)?;
        assert_eq!(forward_state, IdentityControlState::project(&backward)?);
        let admitted = [first.app.app_id(), second.app.app_id()]
            .into_iter()
            .filter(|app_id| forward_state.member(app_id).is_some())
            .collect::<Vec<_>>();
        assert_eq!(admitted.len(), 1);
        for log in [&forward, &backward] {
            assert_eq!(log.invite_claimant(&invite_id).as_slice(), admitted);
        }
        Ok(())
    }
}
