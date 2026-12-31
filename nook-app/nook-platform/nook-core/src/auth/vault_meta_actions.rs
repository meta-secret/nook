//! Owned actions for replaying and projecting vault metadata.

mod reconciliation;

pub use reconciliation::{
    VaultReconciliation, VaultReconciliationCommit, VaultReconciliationRequest,
    VerifiedVaultReconciliation,
};

use crate::EventLookup;
use crate::MemberLabelState;
use crate::{
    EventGraph, EventGraphVaultArchitecture, MemberLabel, StoredSecretRecord, SymmetricKey,
    VaultMetaRecord, VaultOperation,
};
use nook_auth2::{
    AppId, AuthEnvelopes, AuthKeyId, DevicePublicKey, DeviceSigningPublicKey, IsoTimestamp,
    JoinRequest, MultiDeviceError, MultiDeviceResult, SentinelParticipantEntry,
    SentinelShareEnvelope, VaultMember, VaultMetaState,
};
use nook_auth2::{BuildMembersRecordsRequest, ResolveMemberRosterRequest};
use std::collections::BTreeMap;
use std::mem;

/// Inputs for applying one event-log operation to a metadata projection.
pub struct VaultMetaOperationRequest<'a> {
    pub operation: &'a VaultOperation,
    pub requested_at: &'a IsoTimestamp,
}

/// Owns the mutable metadata projection while event-log operations are replayed.
pub struct VaultMetaOperationApplier<'a> {
    state: &'a mut VaultMetaState,
}

impl<'a> VaultMetaOperationApplier<'a> {
    pub fn new(state: &'a mut VaultMetaState) -> Self {
        Self { state }
    }

    /// Apply one core event-log metadata operation.
    pub fn apply(&mut self, request: &VaultMetaOperationRequest<'_>) -> MultiDeviceResult<()> {
        let operation = request.operation;
        let requested_at = request.requested_at;
        match operation {
            VaultOperation::JoinRequested {
                device_id,
                encryption_public_key,
                signing_public_key,
                ..
            } => self.record_pending_join(&PendingJoinRequest {
                device_id,
                encryption_public_key,
                signing_public_key,
                requested_at: requested_at.as_str(),
            }),
            VaultOperation::JoinApproved {
                device_id,
                encryption_public_key,
                signing_public_key,
                secrets_key_ciphertext,
                members_key_ciphertext,
                ..
            } => self.apply_join_approved(&JoinApprovedReplay {
                device_id,
                encryption_public_key,
                signing_public_key,
                secrets_key_ciphertext,
                members_key_ciphertext,
                requested_at: requested_at.as_str(),
            })?,
            VaultOperation::SentinelParticipantEnrolled {
                device_id,
                encryption_public_key,
                signing_public_key,
                label,
            } => self.record_sentinel_participant(&SentinelParticipantRequest {
                device_id,
                encryption_public_key,
                signing_public_key,
                label,
                requested_at: requested_at.as_str(),
            }),
            VaultOperation::JoinDenied { device_id } => {
                self.state.joins.remove(device_id);
            }
            VaultOperation::SentinelSharesIssued { shares } => {
                self.apply_sentinel_shares(shares);
            }
            VaultOperation::MemberRenamed { device_id, label } => {
                if let Some(participant) = self.state.sentinel_participants.get_mut(device_id) {
                    label.as_str().clone_into(&mut participant.label);
                }
            }
            VaultOperation::DeviceRevoked { device_id } => {
                if let Some(enrolled) = self.state.enrolled_devices.get(device_id) {
                    let auth_id = enrolled.public_key.auth_id()?;
                    self.state.auth.remove(&auth_id);
                    self.state.enrolled_devices.remove(device_id);
                }
                self.state.sentinel_participants.remove(device_id);
                self.state.sentinel_shares.remove(device_id);
            }
            VaultOperation::EpochCheckpoint {
                rotated_meta_records,
                ..
            } => {
                let mut replacement = self.state.clone();
                replacement.auth.clear();
                replacement.members.clear();
                replacement.enrolled_devices.clear();
                for record in rotated_meta_records.records() {
                    replacement.apply_record(record)?;
                }
                *self.state = replacement;
            }
            VaultOperation::VaultImported { .. }
            | VaultOperation::SecretCreated { .. }
            | VaultOperation::SecretDeleted { .. }
            | VaultOperation::SecretReplaced { .. }
            | VaultOperation::SecretConflictResolved { .. }
            | VaultOperation::VaultCleared
            | VaultOperation::VaultNamed { .. } => {}
        }
        Ok(())
    }

    fn record_pending_join(&mut self, request: &PendingJoinRequest<'_>) {
        self.state.joins.insert(
            request.device_id.clone(),
            JoinRequest {
                device_id: request.device_id.clone(),
                public_key: request.encryption_public_key.clone(),
                signing_public_key: request.signing_public_key.clone(),
                requested_at: request.requested_at.to_owned(),
            },
        );
    }

    fn record_sentinel_participant(&mut self, request: &SentinelParticipantRequest<'_>) {
        self.state.joins.remove(request.device_id);
        self.state.sentinel_participants.insert(
            request.device_id.clone(),
            SentinelParticipantEntry {
                device_id: request.device_id.clone(),
                encryption_public_key: request.encryption_public_key.clone(),
                signing_public_key: request.signing_public_key.clone(),
                label: request.label.as_str().to_owned(),
                enrolled_at: request.requested_at.to_owned(),
            },
        );
    }

    fn apply_join_approved(&mut self, approved: &JoinApprovedReplay<'_>) -> MultiDeviceResult<()> {
        if &approved.encryption_public_key.try_app_id()? != approved.device_id {
            return Err(MultiDeviceError::InvalidMemberId);
        }
        let auth_id = approved.encryption_public_key.auth_id()?;
        self.state.joins.remove(approved.device_id);
        self.state.enrolled_devices.insert(
            approved.device_id.clone(),
            JoinRequest {
                device_id: approved.device_id.clone(),
                public_key: approved.encryption_public_key.clone(),
                signing_public_key: approved.signing_public_key.clone(),
                requested_at: approved.requested_at.to_owned(),
            },
        );
        self.state.auth.insert(
            auth_id,
            AuthEnvelopes {
                secrets_key: approved.secrets_key_ciphertext.clone(),
                members_key: approved.members_key_ciphertext.clone(),
            },
        );
        Ok(())
    }

    fn apply_sentinel_shares(&mut self, shares: &[crate::SentinelShareIssuedPayload]) {
        for share in shares {
            self.state.sentinel_shares.insert(
                share.device_id.clone(),
                SentinelShareEnvelope {
                    version: share.version,
                    threshold: share.threshold,
                    required_participants: share.required_participants,
                    share_index: share.share_index,
                    ciphertext: share.ciphertext.clone(),
                },
            );
        }
    }
}

struct JoinApprovedReplay<'a> {
    device_id: &'a AppId,
    encryption_public_key: &'a DevicePublicKey,
    signing_public_key: &'a DeviceSigningPublicKey,
    secrets_key_ciphertext: &'a crate::AgeArmoredCiphertext,
    members_key_ciphertext: &'a crate::AgeArmoredCiphertext,
    requested_at: &'a str,
}

struct PendingJoinRequest<'a> {
    device_id: &'a AppId,
    encryption_public_key: &'a DevicePublicKey,
    signing_public_key: &'a DeviceSigningPublicKey,
    requested_at: &'a str,
}

struct SentinelParticipantRequest<'a> {
    device_id: &'a AppId,
    encryption_public_key: &'a DevicePublicKey,
    signing_public_key: &'a DeviceSigningPublicKey,
    label: &'a MemberLabel,
    requested_at: &'a str,
}

/// Owns event-graph replay into a disposable vault metadata projection.
pub struct VaultMetaGraphProjection<'a> {
    graph: &'a EventGraph,
}

impl<'a> VaultMetaGraphProjection<'a> {
    #[must_use]
    pub fn new(graph: &'a EventGraph) -> Self {
        Self { graph }
    }

    /// Rebuild graph-owned metadata while retaining the existing secret projection.
    pub fn materialize(&self, state: &mut VaultMetaState) -> MultiDeviceResult<()> {
        let mut rebuilt = self.replay()?.state;
        rebuilt.secrets = mem::take(&mut state.secrets);
        *state = rebuilt;
        Ok(())
    }

    /// Project the Simple vault's approved roster after the members key is unlocked.
    /// Only the latest checkpoint can be decrypted with the current key.
    pub fn project_member_records(
        &self,
        state: &VaultMetaState,
        members_key: &SymmetricKey,
    ) -> MultiDeviceResult<MemberRecordProjection> {
        self.replay()?.project_member_records(state, members_key)
    }

    /// Only authorized Simple history can issue direct grants. A Sentinel
    /// vault requires its ceremony even after the last share is revoked.
    pub(crate) fn rotation_members(
        self,
        members_key: &SymmetricKey,
    ) -> MultiDeviceResult<Vec<StoredSecretRecord>> {
        let replay = self.replay()?;
        let EventGraphVaultArchitecture::Simple = replay.architecture else {
            return Err(MultiDeviceError::SentinelCeremonyRequired);
        };
        match replay.project_member_records(&replay.state, members_key)? {
            MemberRecordProjection::Updated(records) => Ok(records),
            MemberRecordProjection::Unchanged => replay
                .state
                .members
                .into_iter()
                .map(|(id, value)| VaultMetaRecord::Member(id, value).to_stored())
                .collect(),
        }
    }

    /// Replay an unlocked Simple vault and restore its member rows in one pass.
    pub fn materialize_unlocked(
        &self,
        state: &mut VaultMetaState,
        members_key: &SymmetricKey,
    ) -> MultiDeviceResult<()> {
        let mut replay = self.replay()?;
        if let MemberRecordProjection::Updated(records) =
            replay.project_member_records(&replay.state, members_key)?
        {
            replay.state.replace_member_records(&records)?;
        }
        replay.state.secrets = mem::take(&mut state.secrets);
        *state = replay.state;
        Ok(())
    }

    fn replay(&self) -> MultiDeviceResult<ApprovedProjection<'a>> {
        let authorized = self
            .graph
            .authorized_roster()
            .map_err(|error| MultiDeviceError::InvalidDeviceIdentity(error.to_string()))?;
        let mut state = VaultMetaState::default();
        let mut active = BTreeMap::<AppId, ApprovedMember>::new();
        let mut checkpoint: &[StoredSecretRecord] = &[];
        // Quarantined and pending operations cannot select the replay policy.
        let mut architecture = EventGraphVaultArchitecture::Simple;
        let order = self
            .graph
            .topological_order()
            .map_err(|error| MultiDeviceError::InvalidDeviceIdentity(error.to_string()))?;
        for event_id in order {
            let event = match self.graph.get(&event_id) {
                EventLookup::Recorded(event) => event,
                EventLookup::UnknownEvent => {
                    return Err(MultiDeviceError::InvalidDeviceIdentity(format!(
                        "Missing event {event_id} in graph."
                    )));
                }
            };
            for operation in &event.body.operations {
                VaultMetaOperationApplier::new(&mut state).apply(&VaultMetaOperationRequest {
                    operation,
                    requested_at: &event.body.created_at,
                })?;
                match operation {
                    VaultOperation::JoinApproved {
                        device_id,
                        encryption_public_key,
                        signing_public_key,
                        label,
                        ..
                    } => {
                        let member = VaultMember {
                            auth_id: encryption_public_key.auth_id()?,
                            device_id: device_id.clone(),
                            public_key: encryption_public_key.clone(),
                            enrolled_at: event.body.created_at.as_str().to_owned(),
                            label: ApprovedMember::label(label),
                        };
                        active.insert(
                            device_id.clone(),
                            ApprovedMember {
                                member,
                                signing_public_key: signing_public_key.clone(),
                                source: MemberSource::Approval,
                            },
                        );
                    }
                    VaultOperation::DeviceRevoked { device_id } => {
                        active.remove(device_id);
                    }
                    VaultOperation::EpochCheckpoint {
                        rotated_meta_records,
                        ..
                    } => {
                        checkpoint = rotated_meta_records.records();
                        if !state.sentinel_shares.is_empty() {
                            architecture = EventGraphVaultArchitecture::Sentinel;
                        }
                        active.retain(|_, approved| {
                            approved.source = MemberSource::Checkpoint;
                            state.auth.contains_key(&approved.member.auth_id)
                        });
                    }
                    VaultOperation::SentinelParticipantEnrolled { .. }
                    | VaultOperation::SentinelSharesIssued { .. } => {
                        architecture = EventGraphVaultArchitecture::Sentinel;
                    }
                    VaultOperation::MemberRenamed { device_id, label } => {
                        if let Some(approved) = active.get_mut(device_id) {
                            approved.member.label = ApprovedMember::label(label);
                            if approved.source == MemberSource::Checkpoint {
                                approved.source = MemberSource::RenamedAfterCheckpoint;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // A concurrent revocation wins even when the approval sorts last.
        active.retain(|id, approved| {
            authorized.members.iter().any(|signed| {
                &signed.device_id == id
                    && signed.encryption_public_key == approved.member.public_key
                    && signed.signing_public_key == approved.signing_public_key
            })
        });
        Ok(ApprovedProjection {
            architecture,
            state,
            active,
            checkpoint,
        }
        .with_active_members())
    }
}

/// Changes to the encrypted Simple-vault member rows.
#[derive(Debug, PartialEq, Eq)]
pub enum MemberRecordProjection {
    Unchanged,
    Updated(Vec<StoredSecretRecord>),
}

struct ApprovedProjection<'a> {
    architecture: EventGraphVaultArchitecture,
    state: VaultMetaState,
    active: BTreeMap<AppId, ApprovedMember>,
    checkpoint: &'a [StoredSecretRecord],
}

impl ApprovedProjection<'_> {
    fn with_active_members(mut self) -> Self {
        let state = &mut self.state;
        state.enrolled_devices.clear();
        for (id, approved) in &self.active {
            state.enrolled_devices.insert(
                id.clone(),
                JoinRequest {
                    device_id: id.clone(),
                    public_key: approved.member.public_key.clone(),
                    signing_public_key: approved.signing_public_key.clone(),
                    requested_at: approved.member.enrolled_at.clone(),
                },
            );
        }
        state.auth.retain(|id, _| {
            self.active
                .values()
                .any(|approved| &approved.member.auth_id == id)
        });
        if self.architecture == EventGraphVaultArchitecture::Simple {
            state.members.retain(|id, _| state.auth.contains_key(id));
        }
        self
    }

    fn project_member_records(
        &self,
        state: &VaultMetaState,
        members_key: &SymmetricKey,
    ) -> MultiDeviceResult<MemberRecordProjection> {
        if self.architecture == EventGraphVaultArchitecture::Sentinel {
            return Ok(MemberRecordProjection::Unchanged);
        }
        if self.state.auth != state.auth {
            return Err(MultiDeviceError::InvalidMemberId);
        }
        let checkpoint = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: self.checkpoint,
            members_key,
        })?;
        let mut roster = Vec::with_capacity(self.active.len());
        for approved in self.active.values() {
            let mut member = approved.member.clone();
            if approved.source != MemberSource::Approval {
                let original = checkpoint
                    .iter()
                    .find(|row| {
                        row.auth_id == member.auth_id
                            && row.device_id == member.device_id
                            && row.public_key == member.public_key
                    })
                    .ok_or(MultiDeviceError::InvalidMemberId)?;
                member.enrolled_at.clone_from(&original.enrolled_at);
                if approved.source == MemberSource::Checkpoint {
                    member.label.clone_from(&original.label);
                }
            }
            roster.push(member);
        }
        roster.sort_by(|left, right| left.auth_id.cmp(&right.auth_id));
        let records = state
            .members
            .iter()
            .map(|(id, value)| VaultMetaRecord::Member(id.clone(), value.clone()).to_stored())
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        let existing = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: &records,
            members_key,
        })?;
        if existing == roster {
            return Ok(MemberRecordProjection::Unchanged);
        }
        VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster,
            members_key,
        })
        .map(MemberRecordProjection::Updated)
    }
}

#[derive(PartialEq, Eq)]
enum MemberSource {
    Approval,
    Checkpoint,
    RenamedAfterCheckpoint,
}

struct ApprovedMember {
    member: VaultMember,
    signing_public_key: DeviceSigningPublicKey,
    source: MemberSource,
}

impl ApprovedMember {
    fn label(label: &MemberLabel) -> MemberLabelState {
        if label.as_str().is_empty() {
            MemberLabelState::Unnamed
        } else {
            MemberLabelState::Named(label.as_str().to_owned())
        }
    }
}

/// Identifies the exact device key tuple whose active graph grant is queried.
pub struct EventGraphDeviceAccessRequest<'a> {
    pub expected_device_id: &'a AppId,
    pub expected_public_key: &'a DevicePublicKey,
    pub expected_signing_public_key: &'a DeviceSigningPublicKey,
}

/// Authorization for the exact active encryption and signing key tuple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceAuthorization {
    Granted(AuthEnvelopes),
    NotGranted,
}

/// Owns graph-based authorization queries for one event log.
pub struct EventGraphDeviceAccess<'a> {
    graph: &'a EventGraph,
}

impl<'a> EventGraphDeviceAccess<'a> {
    #[must_use]
    pub fn new(graph: &'a EventGraph) -> Self {
        Self { graph }
    }

    pub fn has_access(
        &self,
        request: &EventGraphDeviceAccessRequest<'_>,
    ) -> MultiDeviceResult<bool> {
        Ok(matches!(
            self.active_envelopes(request)?,
            DeviceAuthorization::Granted(_)
        ))
    }

    /// Return DEK envelopes only for the exact active device key tuple.
    pub fn active_envelopes(
        &self,
        request: &EventGraphDeviceAccessRequest<'_>,
    ) -> MultiDeviceResult<DeviceAuthorization> {
        let derived_device_id = request.expected_public_key.try_app_id()?;
        if &derived_device_id != request.expected_device_id {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "Extension device_id does not match its encryption public key.".to_owned(),
            ));
        }
        let replay = VaultMetaGraphProjection::new(self.graph).replay()?;
        let Some(approved) = replay.active.get(request.expected_device_id) else {
            return Ok(DeviceAuthorization::NotGranted);
        };
        if &approved.member.public_key != request.expected_public_key
            || &approved.signing_public_key != request.expected_signing_public_key
        {
            return Ok(DeviceAuthorization::NotGranted);
        }
        match replay.state.auth.get(&approved.member.auth_id) {
            Some(envelopes) => Ok(DeviceAuthorization::Granted(envelopes.clone())),
            None => Ok(DeviceAuthorization::NotGranted),
        }
    }
}

/// Owns the active authorization-recipient projection for an event graph.
pub struct EventGraphAuthorizationProjection<'a> {
    graph: &'a EventGraph,
}

impl<'a> EventGraphAuthorizationProjection<'a> {
    #[must_use]
    pub fn new(graph: &'a EventGraph) -> Self {
        Self { graph }
    }

    pub fn active_auth_ids(&self) -> MultiDeviceResult<Vec<AuthKeyId>> {
        let replay = VaultMetaGraphProjection::new(self.graph).replay()?;
        let mut auth_ids = replay
            .active
            .into_values()
            .map(|grant| grant.member.auth_id)
            .collect::<Vec<_>>();
        auth_ids.sort();
        Ok(auth_ids)
    }
}

/// Inputs for reconstructing encrypted member records from a public roster.
pub struct SentinelMemberRecordProjectionRequest<'a> {
    pub state: &'a VaultMetaState,
    pub members_key: &'a SymmetricKey,
}

/// Owns the Sentinel member-record projection after quorum unlock.
pub struct SentinelMemberRecordProjection<'a> {
    state: &'a VaultMetaState,
    members_key: &'a SymmetricKey,
}

impl<'a> SentinelMemberRecordProjection<'a> {
    #[must_use]
    pub fn new(request: &SentinelMemberRecordProjectionRequest<'a>) -> Self {
        Self {
            state: request.state,
            members_key: request.members_key,
        }
    }

    /// Rebuild encrypted `members:` rows while preserving deterministic roster order.
    pub fn build(&self) -> MultiDeviceResult<Vec<crate::StoredSecretRecord>> {
        let mut roster = self
            .state
            .sentinel_participants
            .values()
            .map(|participant| {
                Ok(VaultMember {
                    auth_id: participant.encryption_public_key.auth_id()?,
                    device_id: participant.device_id.clone(),
                    public_key: participant.encryption_public_key.clone(),
                    enrolled_at: participant.enrolled_at.clone(),
                    label: if participant.label.is_empty() {
                        MemberLabelState::Unnamed
                    } else {
                        MemberLabelState::Named(participant.label.clone())
                    },
                })
            })
            .collect::<MultiDeviceResult<Vec<_>>>()?;
        roster.sort_by(|left, right| left.auth_id.cmp(&right.auth_id));
        VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster,
            members_key: self.members_key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppKey, CreateSentinelRootShareRecordsRequest, SigningIdentity, VaultKeys};

    #[test]
    fn malformed_join_leaves_enrollment_and_sentinel_state_intact_until_revocation()
    -> anyhow::Result<()> {
        let participants = [AppKey::generate()?, AppKey::generate()?];
        let [member, _] = &participants;
        let (_, shares) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
                participants: &participants,
                threshold: 2.into(),
            },
        )?;
        let mut state = VaultMetaState::from_stored_records(&shares)?;
        let (signing, _) = SigningIdentity::generate()?;
        let requested_at = IsoTimestamp::parse("2026-08-15T00:00:00Z")?;
        let device_id = member.app_id();
        VaultMetaOperationApplier::new(&mut state).apply(&VaultMetaOperationRequest {
            operation: &VaultOperation::SentinelParticipantEnrolled {
                device_id: device_id.clone(),
                encryption_public_key: member.public_key(),
                signing_public_key: signing.public_key(),
                label: MemberLabel::from_trusted("Member".to_owned()),
            },
            requested_at: &requested_at,
        })?;
        state.enrolled_devices.insert(
            device_id.clone(),
            JoinRequest {
                device_id: device_id.clone(),
                public_key: member.public_key(),
                signing_public_key: signing.public_key(),
                requested_at: requested_at.as_str().to_owned(),
            },
        );
        let before = state.clone();
        let malformed = serde_json::json!({
            "device_id": device_id,
            "public_key": "invalid recipient",
            "signing_public_key": signing.public_key(),
            "requested_at": requested_at,
        });
        let record = serde_json::from_value(serde_json::json!({
            "id": device_id,
            "data": serde_json::to_string(&malformed)?,
        }))?;
        assert!(matches!(
            state.apply_record(&record),
            Err(MultiDeviceError::JoinRequestJson(_))
        ));
        assert_eq!(state, before);

        let revoke = VaultOperation::DeviceRevoked {
            device_id: device_id.clone(),
        };
        let request = VaultMetaOperationRequest {
            operation: &revoke,
            requested_at: &requested_at,
        };
        VaultMetaOperationApplier::new(&mut state).apply(&request)?;
        assert!(!state.enrolled_devices.contains_key(device_id));
        assert!(!state.sentinel_participants.contains_key(device_id));
        assert!(!state.sentinel_shares.contains_key(device_id));
        assert_eq!(state.sentinel_shares.len(), 1);
        Ok(())
    }

    #[test]
    fn mismatched_approval_leaves_the_join_pending() -> anyhow::Result<()> {
        let applicant = AppKey::generate()?;
        let other = AppKey::generate()?;
        let (signing, _) = SigningIdentity::generate()?;
        let requested_at = IsoTimestamp::parse("2026-08-15T00:00:00Z")?;
        let pending = crate::JoinRequestIssuance::with_signing_key(
            &applicant,
            requested_at.as_str(),
            &signing.public_key(),
        )
        .issue()?;
        let mut state = VaultMetaState::from_stored_records(&[pending])?;
        let before = state.clone();
        let keys = VaultKeys::generate()?;
        let auth = other.auth_record(&keys.secrets_key, &keys.members_key)?;
        let envelopes = AuthEnvelopes::parse(auth.value.as_str())?;
        let approval = VaultOperation::JoinApproved {
            device_id: applicant.app_id().clone(),
            encryption_public_key: other.public_key(),
            signing_public_key: signing.public_key(),
            label: MemberLabel::from_trusted("Applicant".to_owned()),
            secrets_key_ciphertext: envelopes.secrets_key,
            members_key_ciphertext: envelopes.members_key,
        };
        assert!(matches!(
            VaultMetaOperationApplier::new(&mut state).apply(&VaultMetaOperationRequest {
                operation: &approval,
                requested_at: &requested_at,
            }),
            Err(MultiDeviceError::InvalidMemberId)
        ));
        assert_eq!(state, before);
        Ok(())
    }
}
