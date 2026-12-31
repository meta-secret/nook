use crate::{
    AgeArmoredCiphertext, DeviceIdentitySecret, DevicePublicKey, DeviceSigningPublicKey, SecretId,
    SecretType, StoredRecordPayload, StoredSecretRecord, SymmetricKey,
};
use serde::{Deserialize, Serialize};

mod access;
mod compressed_json;
mod join;
mod key_actions;
mod roster;
mod sentinel;
mod state;

pub(super) use compressed_json::DeflatedJson;
pub use state::*;

pub use access::{ConnectAccessStatus, DeviceJoinStatus};
pub use join::{JoinRequestApproval, JoinRequestDenial, JoinRequestIssuance};
pub use key_actions::{AuthRecordIssuance, VaultRecordView};

pub use sentinel::{
    OpenedSentinelShare, SENTINEL_SHARE_RECORD_PREFIX, SentinelKeyReconstruction,
    SentinelShareEnvelope, SentinelShareOpening, SentinelShareVersion,
};

/// `secrets_key` encrypts user secrets; `members_key` encrypts member catalog entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultKeys {
    pub secrets_key: SymmetricKey,
    pub members_key: SymmetricKey,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthEnvelopes {
    pub secrets_key: AgeArmoredCiphertext,
    pub members_key: AgeArmoredCiphertext,
}

#[cfg(test)]
mod fixtures {
    use super::*;
    use crate::RecordTypeDeclarationV1;
    use std::io;

    pub(super) struct EnrollmentFixture<'a> {
        pub(super) keys: &'a VaultKeys,
    }

    pub(super) struct PendingEnrollment<'a> {
        pub(super) approver: &'a AppKey,
        pub(super) records: Vec<StoredSecretRecord>,
        pub(super) joiner: &'a AppKey,
    }

    impl EnrollmentFixture<'_> {
        pub(super) const ENROLLED_AT: &'static str = "2026-06-21T00:00:00Z";
        pub(super) fn genesis_vault(&self) -> anyhow::Result<(AppKey, Vec<StoredSecretRecord>)> {
            let genesis = AppKey::generate()?;
            let mut records =
                vec![genesis.auth_record(&self.keys.secrets_key, &self.keys.members_key)?];
            records.extend(VaultMember::genesis_members_records(
                GenesisMembersRecordsRequest {
                    identity: &genesis,
                    members_key: &self.keys.members_key,
                    enrolled_at: Self::ENROLLED_AT,
                },
            )?);
            Ok((genesis, records))
        }

        pub(super) fn approve_pending_join(
            &self,
            request: PendingEnrollment<'_>,
        ) -> anyhow::Result<Vec<StoredSecretRecord>> {
            let PendingEnrollment {
                approver,
                mut records,
                joiner,
            } = request;
            let join = match VaultMetaState::pending_join_for_device(PendingJoinForDeviceRequest {
                records: &records,
                device_id: joiner.app_id(),
            })? {
                DeviceJoinStatus::Pending(join) => join,
                DeviceJoinStatus::NotRequested => {
                    return Err(io::Error::other("pending join fixture must exist").into());
                }
            };
            let (auth_record, join_key, member_records) = JoinRequestApproval::new(
                &self.keys.secrets_key,
                &self.keys.members_key,
                join,
                approver,
                &records,
            )
            .approve()?;
            records.retain(|record| record.key.as_str() != join_key);
            records.push(auth_record);
            VaultMember::replace_member_records(ReplaceMemberRecordsRequest {
                records: &mut records,
                member_records,
            })?;
            Ok(records)
        }
    }

    pub(super) struct LoginRecord<'a> {
        pub(super) id: &'a str,
        pub(super) value: &'a str,
    }
    impl From<LoginRecord<'_>> for StoredSecretRecord {
        fn from(login: LoginRecord<'_>) -> Self {
            Self {
                key: SecretId::from_vault_record(login.id),
                secret_type: RecordTypeDeclarationV1::Secret(SecretType::Login),
                value: login.value.to_owned().into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{EnrollmentFixture, LoginRecord, PendingEnrollment};
    use std::io;

    use super::*;
    use crate::DeviceSigningPublicKey;
    use crate::errors::{MultiDeviceError, VaultCryptoError};

    #[test]
    fn genesis_device_can_decrypt_vault_keys() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (genesis, records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        assert_eq!(
            VaultRecordView::from(records.as_slice()).secrets_key(&genesis)?,
            keys.secrets_key
        );
        assert_eq!(
            VaultRecordView::from(records.as_slice()).members_key(&genesis)?,
            keys.members_key
        );
        Ok(())
    }

    #[test]
    fn second_device_join_request_and_approval_roundtrips_key_access() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (genesis, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;

        let joiner = AppKey::generate()?;
        records.push(
            JoinRequestIssuance::with_signing_key(
                &joiner,
                EnrollmentFixture::ENROLLED_AT,
                &crate::DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            )
            .issue()?,
        );

        records = EnrollmentFixture { keys: &keys }.approve_pending_join(PendingEnrollment {
            approver: &genesis,
            records,
            joiner: &joiner,
        })?;

        assert_eq!(
            VaultRecordView::from(records.as_slice()).secrets_key(&joiner)?,
            keys.secrets_key
        );
        assert_eq!(
            VaultRecordView::from(records.as_slice()).members_key(&joiner)?,
            keys.members_key
        );
        assert!(matches!(
            VaultMetaState::pending_join_for_device(PendingJoinForDeviceRequest {
                records: &records,
                device_id: joiner.app_id(),
            })?,
            DeviceJoinStatus::NotRequested
        ));
        let roster = VaultMember::resolve_member_roster(ResolveMemberRosterRequest {
            records: &records,
            members_key: &keys.members_key,
        })?;
        assert_eq!(roster.len(), 2);
        for member in [&genesis, &joiner] {
            assert!(roster.iter().any(|entry| entry.auth_id == member.auth_id()
                && entry.public_key == member.public_key()));
        }
        Ok(())
    }

    #[test]
    fn vault_meta_state_classifies_roundtrips_and_removes_every_record_kind() -> anyhow::Result<()>
    {
        let keys = VaultKeys::generate()?;
        let (genesis, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        let joiner = AppKey::generate()?;
        let sentinel_participant = AppKey::generate()?;
        let sentinel_record = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
                participants: &[genesis.clone(), sentinel_participant.clone()],
                threshold: 2.into(),
            },
        )?
        .1
        .pop()
        .ok_or_else(|| io::Error::other("sentinel share record must exist"))?;
        let join_record = JoinRequestIssuance::with_signing_key(
            &joiner,
            EnrollmentFixture::ENROLLED_AT,
            &DeviceSigningPublicKey::from_trusted("a".repeat(64)),
        )
        .issue()?;
        let user_secret = StoredSecretRecord::from(LoginRecord {
            id: "secret_login001abc",
            value: "encrypted-user-secret",
        });
        records.push(join_record.clone());
        records.push(sentinel_record.clone());
        records.push(user_secret.clone());

        let mut state = VaultMetaState::try_from(records.as_slice())?;
        assert_eq!(state.secrets.len(), 1);
        assert_eq!(state.auth.len(), 1);
        assert_eq!(state.joins.len(), 1);
        assert_eq!(state.members.len(), 1);
        assert_eq!(state.sentinel_shares.len(), 1);
        assert_eq!(
            state
                .joins
                .get(joiner.app_id())
                .ok_or_else(|| io::Error::other("joining member must exist"))?
                .signing_public_key
                .as_str(),
            "a".repeat(64)
        );

        let flattened = state.to_stored_records();
        assert_eq!(VaultMetaState::try_from(flattened.as_slice())?, state);
        assert_eq!(
            VaultRecordView::from(flattened.as_slice()).user_records()?,
            vec![user_secret.clone()]
        );

        state.remove_key(user_secret.key.as_str());
        state.remove_key(genesis.auth_id().as_str());
        state.remove_key(&genesis.auth_id().member_record_key());
        state.remove_key(joiner.app_id().as_str());
        state.remove_key(sentinel_record.key.as_str());
        assert!(state.is_empty());

        assert!(matches!(
            VaultMetaRecord::try_from(&user_secret)?,
            VaultMetaRecord::Secret(_, SecretType::Login, _)
        ));
        assert!(matches!(
            VaultMetaRecord::try_from(&join_record)?,
            VaultMetaRecord::Join(_, _)
        ));
        assert!(matches!(
            VaultMetaRecord::try_from(&sentinel_record)?,
            VaultMetaRecord::SentinelShare(_, _)
        ));

        let mut invalid_sentinel = sentinel_record;
        let mut share: serde_json::Value = serde_json::from_str(invalid_sentinel.value.as_str())?;
        let version = share
            .get_mut("version")
            .ok_or_else(|| anyhow::anyhow!("missing share version"))?;
        assert_eq!(
            *version,
            serde_json::to_value(SentinelShareVersion::CURRENT)?
        );
        *version = serde_json::json!(1);
        invalid_sentinel.value = StoredRecordPayload::from(serde_json::to_string(&share)?);
        let before = state.clone();
        assert!(matches!(
            VaultMetaRecord::try_from(&invalid_sentinel),
            Err(MultiDeviceError::SentinelShareJson(_))
        ));
        assert!(matches!(
            state.apply_record(&invalid_sentinel),
            Err(MultiDeviceError::SentinelShareJson(_))
        ));
        assert_eq!(state, before);
        assert!(matches!(
            VaultMetaState::try_from([invalid_sentinel].as_slice()),
            Err(MultiDeviceError::SentinelShareJson(_))
        ));
        Ok(())
    }

    #[test]
    fn merge_remote_join_records_replaces_only_pending_join_bucket() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (genesis, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        records.push(StoredSecretRecord::from(LoginRecord {
            id: "secret_api001abcde",
            value: "encrypted-user-secret",
        }));

        let stale_joiner = AppKey::generate()?;
        records.push(
            JoinRequestIssuance::with_signing_key(
                &stale_joiner,
                "2026-06-20T00:00:00Z",
                &crate::DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            )
            .issue()?,
        );
        let mut state = VaultMetaState::try_from(records.as_slice())?;

        let fresh_joiner = AppKey::generate()?;
        let fresh_records = vec![
            JoinRequestIssuance::with_signing_key(
                &fresh_joiner,
                EnrollmentFixture::ENROLLED_AT,
                &crate::DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            )
            .issue()?,
        ];
        state.replace_join_records(&fresh_records)?;

        assert_eq!(state.secrets.len(), 1);
        assert_eq!(state.auth.len(), 1);
        assert_eq!(state.members.len(), 1);
        assert!(!state.joins.contains_key(stale_joiner.app_id()));
        assert_eq!(
            state.joins.keys().collect::<Vec<_>>(),
            vec![fresh_joiner.app_id()]
        );
        assert_eq!(
            VaultRecordView::from(state.to_stored_records().as_slice()).secrets_key(&genesis)?,
            keys.secrets_key
        );
        Ok(())
    }

    #[test]
    fn approve_join_rejects_missing_and_undecryptable_rosters() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let genesis = AppKey::generate()?;
        let joiner = AppKey::generate()?;
        let mut records = vec![
            JoinRequestIssuance::with_signing_key(
                &joiner,
                EnrollmentFixture::ENROLLED_AT,
                &DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            )
            .issue()?,
        ];
        let join = match VaultMetaState::pending_join_for_device(PendingJoinForDeviceRequest {
            records: &records,
            device_id: joiner.app_id(),
        })? {
            DeviceJoinStatus::Pending(join) => join,
            DeviceJoinStatus::NotRequested => {
                return Err(io::Error::other("pending join must exist").into());
            }
        };

        assert!(matches!(
            JoinRequestApproval::new(
                &keys.secrets_key,
                &keys.members_key,
                join.clone(),
                &genesis,
                &records
            )
            .approve(),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));

        let wrong_members_key = SymmetricKey::generate()?;
        records.extend(VaultMember::genesis_members_records(
            GenesisMembersRecordsRequest {
                identity: &genesis,
                members_key: &wrong_members_key,
                enrolled_at: EnrollmentFixture::ENROLLED_AT,
            },
        )?);
        assert!(matches!(
            JoinRequestApproval::new(
                &keys.secrets_key,
                &keys.members_key,
                join,
                &genesis,
                &records
            )
            .approve(),
            Err(MultiDeviceError::VaultCrypto(VaultCryptoError::Decrypt(_)))
        ));
        Ok(())
    }
}

pub use roster::{
    BuildMembersRecordsRequest, DecryptMemberEntryRequest, EncryptMemberEntryRequest,
    GenesisMembersRecordsRequest, MemberFromIdentityRequest, RenameVaultMemberRequest,
    ReplaceMemberRecordsRequest, ResolveMemberRosterRequest, RevokeVaultMemberRequest,
};

pub use access::{
    AssessConnectAccessRequest, DeviceIsEnrolledRequest, PendingJoinForDeviceRequest,
};

pub use roster::RosterAddMemberRequest;

pub use sentinel::{
    CreateSentinelRootShareRecordsForRecipientsRequest, CreateSentinelRootShareRecordsRequest,
};
