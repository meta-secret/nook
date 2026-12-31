use super::{AppKey, JoinRequest, VaultMetaState, VaultRecordView};
use crate::errors::MultiDeviceResult;
use crate::{AppId, StoredSecretRecord};

/// Named values required by VaultMetaState::assess_connect_access.
pub struct AssessConnectAccessRequest<'a> {
    pub records: &'a [StoredSecretRecord],
    pub identity: &'a AppKey,
}

/// Named values required by VaultMetaState::device_is_enrolled.
pub struct DeviceIsEnrolledRequest<'a> {
    pub records: &'a [StoredSecretRecord],
    pub identity: &'a AppKey,
}

/// A device has either requested enrollment or has no pending request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceJoinStatus {
    Pending(JoinRequest),
    NotRequested,
}

/// Named values required by VaultMetaState::pending_join_for_device.
pub struct PendingJoinForDeviceRequest<'a> {
    pub records: &'a [StoredSecretRecord],
    pub device_id: &'a AppId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectAccessStatus {
    Ready,
    NeedsEnrollment,
    JoinPending,
}

impl VaultMetaState {
    pub fn assess_connect_access(
        request: AssessConnectAccessRequest<'_>,
    ) -> MultiDeviceResult<ConnectAccessStatus> {
        let AssessConnectAccessRequest { records, identity } = request;
        let state = VaultMetaState::try_from(records)?;
        if state.auth.contains_key(&identity.auth_id())
            || state.members.contains_key(&identity.auth_id())
            || state.sentinel_shares.contains_key(identity.app_id())
        {
            Ok(ConnectAccessStatus::Ready)
        } else if state.joins.contains_key(identity.app_id()) {
            Ok(ConnectAccessStatus::JoinPending)
        } else {
            Ok(ConnectAccessStatus::NeedsEnrollment)
        }
    }
}

impl VaultMetaState {
    pub fn device_is_enrolled(request: DeviceIsEnrolledRequest<'_>) -> MultiDeviceResult<bool> {
        let DeviceIsEnrolledRequest { records, identity } = request;
        Ok(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: records,
                identity: identity,
            })? == ConnectAccessStatus::Ready,
        )
    }
}

impl VaultMetaState {
    pub fn pending_join_for_device(
        request: PendingJoinForDeviceRequest<'_>,
    ) -> MultiDeviceResult<DeviceJoinStatus> {
        let PendingJoinForDeviceRequest { records, device_id } = request;
        VaultRecordView::from(records)
            .list_join_requests()
            .map(
                |joins| match joins.into_iter().find(|join| join.device_id == *device_id) {
                    Some(join) => DeviceJoinStatus::Pending(join),
                    None => DeviceJoinStatus::NotRequested,
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::EnrollmentFixture;

    use super::super::{JoinRequestIssuance, VaultKeys, VaultRecordView};
    use super::*;
    use crate::{GenesisMembersRecordsRequest, VaultMember};

    #[test]
    fn sentinel_member_row_without_auth_counts_as_enrolled() -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let participant = AppKey::generate()?;
        let members = VaultMember::genesis_members_records(GenesisMembersRecordsRequest {
            identity: &participant,
            members_key: &keys.members_key,
            enrolled_at: EnrollmentFixture::ENROLLED_AT,
        })?;
        assert!(VaultMetaState::device_is_enrolled(
            DeviceIsEnrolledRequest {
                records: &members,
                identity: &participant
            }
        )?);
        assert_eq!(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: &members,
                identity: &participant
            })?,
            ConnectAccessStatus::Ready
        );
        assert!(
            VaultRecordView::from(members.as_slice())
                .secrets_key(&participant)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn connect_access_status_distinguishes_ready_pending_and_unenrolled_devices()
    -> anyhow::Result<()> {
        let keys = VaultKeys::generate()?;
        let (genesis, mut records) = EnrollmentFixture { keys: &keys }.genesis_vault()?;
        let pending = AppKey::generate()?;
        let stranger = AppKey::generate()?;

        records.push(
            JoinRequestIssuance::with_signing_key(
                &pending,
                EnrollmentFixture::ENROLLED_AT,
                &crate::DeviceSigningPublicKey::parse(&"ab".repeat(32))?,
            )
            .issue()?,
        );

        assert_eq!(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: &records,
                identity: &genesis
            })?,
            ConnectAccessStatus::Ready
        );
        assert_eq!(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: &records,
                identity: &pending
            })?,
            ConnectAccessStatus::JoinPending
        );
        assert_eq!(
            VaultMetaState::assess_connect_access(AssessConnectAccessRequest {
                records: &records,
                identity: &stranger
            })?,
            ConnectAccessStatus::NeedsEnrollment
        );
        Ok(())
    }
}
