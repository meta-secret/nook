//! Only a current member can answer. Only a member who opened every DEK
//! may grant access, and only an approved member can receive the name.
use nook_auth2::{AppId, AppKey, KeyringPublicName, SealableKeyringName};
use nook_event_log::{
    EventError, KeyringApprovalRequest, KeyringControlOperation, KeyringControlState,
    KeyringMemberAddition, KeyringMemberKeys, KeyringResealing, MemberDevice,
};

use super::super::opened_keyring_vaults::OpenedKeyringVaults;
use crate::{VaultError, VaultResult};

pub(super) struct RespondingInstallation<'a> {
    pub(super) state: &'a KeyringControlState,
    pub(super) key: &'a AppKey,
}

pub(super) struct RespondingMember<'a> {
    installation: RespondingInstallation<'a>,
    app_id: &'a AppId,
}

impl<'a> TryFrom<RespondingInstallation<'a>> for RespondingMember<'a> {
    type Error = VaultError;

    fn try_from(installation: RespondingInstallation<'a>) -> VaultResult<Self> {
        let member = installation
            .state
            .member(installation.key.app_id())
            .ok_or_else(|| {
                EventError::KeyringControlInvalid(
                    "only a member of the keyring answers its join requests".to_owned(),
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

pub(super) enum Applicant<'a> {
    Requested(&'a AppId),
    SameDevice(&'a KeyringMemberKeys),
}

pub(super) struct OpenedGrants<'a> {
    member: RespondingMember<'a>,
    opened: OpenedKeyringVaults,
}

impl<'a> TryFrom<RespondingMember<'a>> for OpenedGrants<'a> {
    type Error = VaultError;

    fn try_from(member: RespondingMember<'a>) -> VaultResult<Self> {
        let opened = OpenedKeyringVaults::open(member.installation.state, member.installation.key)?;
        Ok(Self { member, opened })
    }
}

impl OpenedGrants<'_> {
    pub(super) fn grant(
        self,
        applicant: Applicant<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let state = self.member.installation.state;
        let vaults = &Vec::from(&self.opened);
        let approval = match applicant {
            Applicant::Requested(app_id) => {
                state.approval_operation(&KeyringApprovalRequest { app_id, vaults })?
            }
            Applicant::SameDevice(member) => state.addition_operation(&KeyringMemberAddition {
                member,
                vaults,
                device: &MemberDevice::SameAs {
                    app_id: self.member.app_id.clone(),
                },
            })?,
        };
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
