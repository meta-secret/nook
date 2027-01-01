//! Only a current member can answer. Only a member who opened every DEK
//! may grant access, and only an approved member can receive the name.
use nook_auth2::{AppId, AppKey, KeyringPublicName, SealableKeyringName};
use nook_event_log::{EventError, KeyringControlOperation, KeyringControlState, KeyringResealing};

use super::super::opened_keyring_vaults::{Applicant, OpenedKeyringVaults, RecoveryEnrollment};
use crate::{VaultError, VaultResult};

pub(in crate::auth) struct RespondingInstallation<'a> {
    pub(in crate::auth) state: &'a KeyringControlState,
    pub(in crate::auth) key: &'a AppKey,
}

pub(in crate::auth) struct RespondingMember<'a> {
    installation: RespondingInstallation<'a>,
    app_id: &'a AppId,
}

impl<'a> TryFrom<RespondingInstallation<'a>> for RespondingMember<'a> {
    type Error = VaultError;

    fn try_from(installation: RespondingInstallation<'a>) -> VaultResult<Self> {
        let (member, _) = installation
            .state
            .app_members()
            .find(|(member, _)| {
                &member.keys.app_id == installation.key.app_id()
                    && member.keys.encryption_public_key == installation.key.public_key()
            })
            .ok_or_else(|| {
                EventError::KeyringControlInvalid(
                    "only an active app can answer joins or enroll a recovery passphrase"
                        .to_owned(),
                )
            })?;
        Ok(Self {
            installation,
            app_id: &member.keys.app_id,
        })
    }
}

impl RespondingMember<'_> {
    pub(super) fn deny(self, app_id: &AppId) -> VaultResult<KeyringControlOperation> {
        Ok(self.installation.state.denial_operation(app_id)?)
    }
}

pub(in crate::auth) struct OpenedGrants<'a> {
    member: RespondingMember<'a>,
    opened: OpenedKeyringVaults<'a>,
}

impl<'a> TryFrom<RespondingMember<'a>> for OpenedGrants<'a> {
    type Error = VaultError;

    fn try_from(member: RespondingMember<'a>) -> VaultResult<Self> {
        let opened = OpenedKeyringVaults::open(member.installation.state, member.installation.key)?;
        Ok(Self { member, opened })
    }
}

impl OpenedGrants<'_> {
    pub(in crate::auth) fn enroll(
        self,
        enrollment: &RecoveryEnrollment<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        self.opened.enroll(enrollment)
    }

    pub(super) fn grant(
        self,
        applicant: &Applicant<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let approval = self.opened.approve(applicant)?;
        self.member.share_name(approval)
    }
}

impl RespondingMember<'_> {
    fn share_name(
        self,
        approval: KeyringControlOperation,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let state = self.installation.state;
        let KeyringPublicName::Unpublished = state.public_name else {
            return Ok(vec![approval]);
        };
        let Some(sealed) = state.sealed_name_for(self.app_id) else {
            return Ok(vec![approval]);
        };
        let KeyringControlOperation::MemberApproved { member, .. } = &approval else {
            return Err(EventError::KeyringControlInvalid(
                "expected a keyring approval".to_owned(),
            )
            .into());
        };
        let name = SealableKeyringName::try_from(self.installation.key.open_utf8(sealed)?)
            .map_err(|error| EventError::KeyringControlInvalid(error.to_string()))?;
        let naming = state.resealing_operation(KeyringResealing::Joining {
            name: &name,
            member,
        })?;
        Ok(vec![approval, naming])
    }
}
