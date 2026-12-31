//! Every vault of a keyring opened at its current key epoch through one
//! member's own envelopes: what an approving member, a member adding an app,
//! or a recovery passphrase wraps to the app it admits.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{AppId, AppKey, RecoverySealedSecret, RecoveryStrength, StoreId, VaultKeys};
use nook_event_log::{
    EventError, EventId, KeyringApprovalRequest, KeyringControlOperation, KeyringControlState,
    KeyringMemberAddition, KeyringMemberKeys, KeyringRecoveryAddition, KeyringRecoveryApproval,
    KeyringVaultDekLookup, MemberDevice, OpenedVaultDek,
};

use crate::errors::VaultResult;

struct OpenedKeyringVault<'a> {
    store_id: &'a StoreId,
    key_epoch: &'a EventId,
    keys: VaultKeys,
}

impl<'a> From<&'a OpenedKeyringVault<'_>> for OpenedVaultDek<'a> {
    fn from(vault: &'a OpenedKeyringVault<'_>) -> Self {
        Self {
            store_id: vault.store_id,
            key_epoch: vault.key_epoch,
            keys: &vault.keys,
        }
    }
}

/// Current keys cannot be detached from the state or the app that opened them.
pub(super) struct OpenedKeyringVaults<'a> {
    state: &'a KeyringControlState,
    opener: &'a AppId,
    vaults: Vec<OpenedKeyringVault<'a>>,
}

pub(super) enum Applicant<'a> {
    Requested(&'a AppId),
    SameDevice(&'a KeyringMemberKeys),
    Recovered(&'a KeyringMemberKeys),
}

pub(super) struct RecoveryEnrollment<'a> {
    pub(super) member: &'a KeyringMemberKeys,
    pub(super) sealed_secret: RecoverySealedSecret,
    pub(super) strength: RecoveryStrength,
}

impl<'a> OpenedKeyringVaults<'a> {
    /// A missing current envelope prevents granting access to any vault.
    pub(super) fn open(state: &'a KeyringControlState, app_key: &'a AppKey) -> VaultResult<Self> {
        let vaults = state
            .vaults
            .iter()
            .map(|vault| match vault.current_dek_for(app_key.app_id()) {
                KeyringVaultDekLookup::Granted(dek) => Ok(OpenedKeyringVault {
                    store_id: &vault.store_id,
                    key_epoch: &vault.current_key_epoch,
                    keys: VaultKeys {
                        secrets_key: app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                        members_key: app_key.decrypt_envelope(&dek.members_key_ciphertext)?,
                    },
                }),
                KeyringVaultDekLookup::NotGranted => Err(EventError::KeyringApprovalIncomplete {
                    store_id: vault.store_id.as_str().to_owned(),
                }
                .into()),
            })
            .collect::<VaultResult<Vec<_>>>()?;
        Ok(Self {
            state,
            opener: app_key.app_id(),
            vaults,
        })
    }

    pub(super) fn approve(self, applicant: &Applicant<'_>) -> VaultResult<KeyringControlOperation> {
        let vaults = &self
            .vaults
            .iter()
            .map(OpenedVaultDek::from)
            .collect::<Vec<_>>();
        Ok(match applicant {
            Applicant::Requested(app_id) => self
                .state
                .approval_operation(&KeyringApprovalRequest { app_id, vaults })?,
            Applicant::SameDevice(member) => {
                self.state.addition_operation(&KeyringMemberAddition {
                    member,
                    vaults,
                    device: &MemberDevice::SameAs {
                        app_id: self.opener.clone(),
                    },
                })?
            }
            Applicant::Recovered(member) => {
                self.state
                    .recovery_approval_operation(&KeyringRecoveryApproval {
                        recovery: self.opener,
                        member,
                        vaults,
                    })?
            }
        })
    }

    pub(super) fn enroll(
        self,
        enrollment: &RecoveryEnrollment<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let vaults = &self
            .vaults
            .iter()
            .map(OpenedVaultDek::from)
            .collect::<Vec<_>>();
        Ok(self
            .state
            .recovery_addition_operations(&KeyringRecoveryAddition {
                member: enrollment.member,
                sealed_secret: &enrollment.sealed_secret,
                strength: enrollment.strength,
                vaults,
            })?)
    }
}
