#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    AppKey, AuthEnvelopes, DeviceSigningPublicKey, JoinRequest, StoredRecordPayload,
    StoredSecretRecord, VaultKeys, VaultMetaRecord, VaultMetaState,
};
use crate::RecordTypeDeclarationV1;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppId, AuthKeyId, MemberLabel, SecretId};
use crate::{
    BuildMembersRecordsRequest, ResolveMemberRosterRequest, RosterAddMemberRequest, VaultMember,
};

/// Borrowed identity data awaiting one consuming join-request record issuance.
pub struct JoinRequestIssuance<'a> {
    identity: &'a AppKey,
    requested_at: &'a str,
    signing_public_key: DeviceSigningPublicKey,
}

impl<'a> JoinRequestIssuance<'a> {
    #[must_use]
    pub fn with_signing_key(
        identity: &'a AppKey,
        requested_at: &'a str,
        signing_public_key: &DeviceSigningPublicKey,
    ) -> Self {
        Self {
            identity,
            requested_at,
            signing_public_key: signing_public_key.clone(),
        }
    }

    /// Consume the issuance state into one stored join request.
    pub fn issue(self) -> MultiDeviceResult<StoredSecretRecord> {
        let request = JoinRequest {
            device_id: self.identity.app_id().to_owned(),
            public_key: self.identity.public_key(),
            signing_public_key: self.signing_public_key,
            requested_at: self.requested_at.to_owned(),
        };
        request.validate()?;
        Ok(StoredSecretRecord {
            key: SecretId::from(self.identity.app_id()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(
                serde_json::to_string(&request).map_err(MultiDeviceError::JoinRequestSerialize)?,
            ),
        })
    }
}

/// The caller supplies both vault keys as a single pair. Authority still
/// depends on an intact roster, a listed approver and a checked applicant.
pub struct JoinRequestApproval<'a> {
    pub keys: &'a VaultKeys,
    pub approver: &'a AppKey,
    pub join: JoinRequest,
}

/// Extension approval supplies its signed display label and requires that
/// the applicant has no outstanding in-band request.
pub struct ExtensionJoinApproval<'a> {
    pub approval: JoinRequestApproval<'a>,
    pub label: MemberLabel,
}

/// This publication receipt borrows the envelopes installed by the approval.
/// It cannot outlive or be reused after another metadata update.
pub struct JoinedVault<'a> {
    request: JoinRequest,
    label: MemberLabel,
    envelopes: &'a AuthEnvelopes,
}

impl JoinedVault<'_> {
    #[must_use]
    pub fn request(&self) -> &JoinRequest {
        &self.request
    }

    #[must_use]
    pub fn label(&self) -> &MemberLabel {
        &self.label
    }

    #[must_use]
    pub fn envelopes(&self) -> &AuthEnvelopes {
        self.envelopes
    }
}

/// Only roster admission below constructs this one-use grant. The destination
/// is exclusively borrowed through publication, including every failure path.
struct ApprovedJoin<'a> {
    state: &'a mut VaultMetaState,
    join: JoinRequest,
    auth_id: AuthKeyId,
    envelopes: AuthEnvelopes,
    member_records: Vec<StoredSecretRecord>,
}

impl JoinRequestApproval<'_> {
    fn authorize(self, state: &mut VaultMetaState) -> MultiDeviceResult<ApprovedJoin<'_>> {
        let member = VaultMember::try_from(self.join.clone())?;
        let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: &state.to_stored_records(),
            members_key: &self.keys.members_key,
        })?;
        let approver_id = self.approver.auth_id();
        let approver_key = self.approver.public_key();
        if !roster
            .iter()
            .any(|member| member.auth_id == approver_id && member.public_key == approver_key)
        {
            return Err(MultiDeviceError::KeyringEnrollmentRequired);
        }
        let auth_id = member.auth_id.clone();
        let envelopes = AuthEnvelopes {
            secrets_key: self.keys.secrets_key.seal_for(&member.public_key)?,
            members_key: self.keys.members_key.seal_for(&member.public_key)?,
        };
        let roster = VaultMember::roster_add_member(RosterAddMemberRequest { roster, member });
        let member_records = VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster,
            members_key: &self.keys.members_key,
        })?;
        Ok(ApprovedJoin {
            state,
            join: self.join,
            auth_id,
            envelopes,
            member_records,
        })
    }
}

impl<'a> ApprovedJoin<'a> {
    fn publish(self, label: MemberLabel) -> MultiDeviceResult<JoinedVault<'a>> {
        // Replacement validates every row before installing the roster.
        // Everything after that commit is infallible, as in JoinApproved replay.
        self.state.replace_member_records(&self.member_records)?;
        self.state.joins.remove(&self.join.device_id);
        let envelopes = self
            .state
            .auth
            .entry(self.auth_id)
            .insert_entry(self.envelopes)
            .into_mut();
        Ok(JoinedVault {
            request: self.join,
            label,
            envelopes,
        })
    }
}

impl VaultMetaState {
    /// Only the current request in the canonical projection can be approved.
    pub fn approve_pending_join(
        &mut self,
        approval: JoinRequestApproval<'_>,
    ) -> MultiDeviceResult<JoinedVault<'_>> {
        if self.joins.get(&approval.join.device_id) != Some(&approval.join) {
            return Err(MultiDeviceError::DeviceNotFound);
        }
        approval
            .authorize(self)?
            .publish(MemberLabel::from(String::new()))
    }

    /// JoinApproved replay removes a pending row for the same device. An
    /// extension may never acknowledge or supersede that pending request.
    pub fn approve_extension_join(
        &mut self,
        extension: ExtensionJoinApproval<'_>,
    ) -> MultiDeviceResult<JoinedVault<'_>> {
        if self.joins.contains_key(&extension.approval.join.device_id) {
            return Err(MultiDeviceError::InvalidMemberId);
        }
        extension.approval.authorize(self)?.publish(extension.label)
    }
}

/// Borrowed stored records and device identifier awaiting consuming denial.
pub struct JoinRequestDenial<'a> {
    records: &'a [StoredSecretRecord],
    join_device_id: &'a AppId,
}

impl<'a> JoinRequestDenial<'a> {
    #[must_use]
    pub fn new(records: &'a [StoredSecretRecord], join_device_id: &'a AppId) -> Self {
        Self {
            records,
            join_device_id,
        }
    }

    #[must_use]
    pub fn apply(self) -> Vec<StoredSecretRecord> {
        let join_key = SecretId::from(self.join_device_id);
        self.records
            .iter()
            .filter(|record| record.key != join_key)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::EnrollmentFixture;
    use super::*;
    use crate::{MEMBER_RECORD_PREFIX, VaultKeys, VaultRecordView};

    #[test]
    fn only_the_matching_pending_approval_removes_a_request() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (owner, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        let joiner = AppKey::generate()?;
        let signer = DeviceSigningPublicKey::parse(&"ab".repeat(32))?;
        records.push(
            JoinRequestIssuance::with_signing_key(&joiner, "2026-06-21T00:00:00Z", &signer)
                .issue()?,
        );
        let mut state = VaultMetaState::from_stored_records(&records)?;
        let earlier = state
            .joins
            .get(joiner.app_id())
            .ok_or_else(|| anyhow::anyhow!("missing first request"))?
            .clone();
        records.push(
            JoinRequestIssuance::with_signing_key(
                &joiner,
                "2026-06-21T01:00:00Z",
                &DeviceSigningPublicKey::parse(&"cd".repeat(32))?,
            )
            .issue()?,
        );
        state = VaultMetaState::from_stored_records(&records)?;
        let before = state.clone();
        let approval = |join| JoinRequestApproval {
            keys: &keys,
            approver: &owner,
            join,
        };
        assert!(matches!(
            state.approve_pending_join(approval(earlier.clone())),
            Err(MultiDeviceError::DeviceNotFound)
        ));
        assert!(matches!(
            state.approve_extension_join(ExtensionJoinApproval {
                approval: approval(earlier),
                label: MemberLabel::from("Extension".to_owned()),
            }),
            Err(MultiDeviceError::InvalidMemberId)
        ));
        assert_eq!(state, before);
        let current = before
            .joins
            .get(joiner.app_id())
            .ok_or_else(|| anyhow::anyhow!("missing current request"))?;
        let accepted = state.approve_pending_join(approval(current.clone()))?;
        assert_eq!(accepted.request(), current);
        assert_eq!(
            joiner.decrypt_envelope(&accepted.envelopes().members_key)?,
            keys.members_key
        );
        assert!(state.joins.is_empty());
        assert!(matches!(
            state.approve_pending_join(approval(current.clone())),
            Err(MultiDeviceError::DeviceNotFound)
        ));
        Ok(())
    }

    #[test]
    fn approval_requires_an_intact_roster_and_matching_approver() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (owner, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        let joiner = AppKey::generate()?;
        let signer = DeviceSigningPublicKey::parse(&"ab".repeat(32))?;
        records.push(
            JoinRequestIssuance::with_signing_key(&joiner, "2026-06-21T00:00:00Z", &signer)
                .issue()?,
        );
        let join = VaultRecordView::new(&records)
            .list_join_requests()?
            .pop()
            .ok_or_else(|| anyhow::anyhow!("expected one request"))?;
        let approve = |approver: &AppKey, records: &[StoredSecretRecord]| {
            let mut state = VaultMetaState::from_stored_records(records)?;
            state
                .approve_pending_join(JoinRequestApproval {
                    keys: &keys,
                    join: join.clone(),
                    approver,
                })
                .map(|_| ())
        };
        assert!(matches!(
            approve(&AppKey::generate()?, &records),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        let member = records
            .iter_mut()
            .find(|row| row.key.as_str().starts_with(MEMBER_RECORD_PREFIX))
            .ok_or_else(|| anyhow::anyhow!("expected a roster row"))?;
        member.value = StoredRecordPayload::from_trusted("damaged".to_owned());
        assert!(approve(&owner, &records).is_err());
        records.retain(|row| !row.key.as_str().starts_with(MEMBER_RECORD_PREFIX));
        assert!(matches!(
            approve(&owner, &records),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        Ok(())
    }

    #[test]
    fn join_admission_requires_a_signer_and_matching_app_key() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let invalid = JoinRequestIssuance::with_signing_key(
            &app,
            "2026-06-21T00:00:00Z",
            &DeviceSigningPublicKey::Unavailable,
        );
        assert!(invalid.issue().is_err());
        let mut request = JoinRequest {
            device_id: AppKey::generate()?.app_id().clone(),
            public_key: app.public_key(),
            signing_public_key: DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            requested_at: "2026-06-21T00:00:00Z".to_owned(),
        };
        assert!(JoinRequest::parse_json(&serde_json::to_string(&request)?).is_err());
        request.device_id = app.app_id().clone();
        request.signing_public_key = DeviceSigningPublicKey::Unavailable;
        assert!(JoinRequest::parse_json(&serde_json::to_string(&request)?).is_err());
        let unsigned = serde_json::json!({"device_id": app.app_id(), "public_key": app.public_key(), "requested_at": request.requested_at});
        assert!(JoinRequest::parse_json(&unsigned.to_string()).is_err());
        Ok(())
    }
}
