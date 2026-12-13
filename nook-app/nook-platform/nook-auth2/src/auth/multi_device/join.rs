#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    AppKey, AuthRecordIssuance, DeviceSigningPublicKey, JoinRequest, StoredRecordPayload,
    StoredSecretRecord, SymmetricKey,
};
use crate::RecordTypeDeclarationV1;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppId, SecretId};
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
            key: SecretId::from_vault_record(self.identity.app_id().as_str()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(
                serde_json::to_string(&request).map_err(MultiDeviceError::JoinRequestSerialize)?,
            ),
        })
    }
}

/// Borrowed vault state and pending request awaiting consuming approval.
pub struct JoinRequestApproval<'a> {
    secrets_key: &'a SymmetricKey,
    members_key: &'a SymmetricKey,
    join: JoinRequest,
    approver: &'a AppKey,
    records: &'a [StoredSecretRecord],
}

impl<'a> JoinRequestApproval<'a> {
    #[must_use]
    pub fn new(
        secrets_key: &'a SymmetricKey,
        members_key: &'a SymmetricKey,
        join: JoinRequest,
        approver: &'a AppKey,
        records: &'a [StoredSecretRecord],
    ) -> Self {
        Self {
            secrets_key,
            members_key,
            join,
            approver,
            records,
        }
    }

    /// Consume the approval state into the auth row, removed join key, and member rows.
    pub fn approve(
        self,
    ) -> MultiDeviceResult<(StoredSecretRecord, String, Vec<StoredSecretRecord>)> {
        self.join.validate()?;
        let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: self.records,
            members_key: self.members_key,
        })?;
        let approver_id = self.approver.auth_id();
        let approver_key = self.approver.public_key();
        if !roster
            .iter()
            .any(|member| member.auth_id == approver_id && member.public_key == approver_key)
        {
            return Err(MultiDeviceError::IdentityEnrollmentRequired);
        }
        let pk_id = self.join.public_key.auth_id()?;
        let auth_record = AuthRecordIssuance::new(
            &pk_id,
            self.secrets_key,
            self.members_key,
            &self.join.public_key,
        )
        .issue()?;
        let join_key = self.join.device_id.to_string();
        let roster = VaultMember::roster_add_member(RosterAddMemberRequest {
            roster,
            member: VaultMember::try_from(self.join)?,
        });
        let member_records = VaultMember::build_members_records(BuildMembersRecordsRequest {
            roster: roster,
            members_key: self.members_key,
        })?;
        Ok((auth_record, join_key, member_records))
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
        let join_key = self.join_device_id.to_string();
        self.records
            .iter()
            .filter(|record| record.key.as_str() != join_key)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MEMBER_RECORD_PREFIX, VaultKeys, VaultRecordView};

    #[test]
    fn approval_requires_an_intact_roster_and_matching_approver() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (owner, mut records) =
            super::super::fixtures::EnrollmentFixture { keys: &keys }.genesis_vault()?;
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
            JoinRequestApproval::new(
                &keys.secrets_key,
                &keys.members_key,
                join.clone(),
                approver,
                records,
            )
            .approve()
        };
        assert!(matches!(
            approve(&AppKey::generate()?, &records),
            Err(MultiDeviceError::IdentityEnrollmentRequired)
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
            Err(MultiDeviceError::IdentityEnrollmentRequired)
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
