//! How an enrollment-code invite binds this browser's app key.
//!
//! An invite joins with the app key the browser already protects. When that
//! key's local identity already belongs to another keyring, one passkey
//! holds one keyring, so the invite refuses with the message that says so.
//! A join by request instead stages a new key for the next keyring
//! ([`IdentityJoinKey::choose`]).
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{IdentityInvitationBinding, IdentityInvitationBindingRequest, MultiDeviceError};
use nook_i18n::keys;
use thiserror::Error;

use super::identity_join::IdentityJoinKey;

/// Why an invite does not bind this browser's app key.
#[derive(Debug, Error)]
pub enum InviteBindingRefusal {
    /// The app key's local identity already belongs to another keyring. Its
    /// message is its translation key, which the web shows as it is.
    #[error("{}", keys::ErrorsKey::IdentityJoinPasskeyInUse)]
    KeyInUse,
    /// The identity directory refused the binding for another reason.
    #[error(transparent)]
    Directory(MultiDeviceError),
}

impl IdentityJoinKey<'_> {
    /// Bind the current app key to the identity an invite names. A key that
    /// already holds another keyring is refused: an invite never stages a
    /// second key.
    pub fn invite_binding(&self) -> Result<IdentityInvitationBinding, InviteBindingRefusal> {
        self.directory
            .invitation_binding(&IdentityInvitationBindingRequest {
                app_key: self.app_key,
                invited: self.invited,
                local_log: self.local_log,
            })
            .map_err(|refused| match refused {
                MultiDeviceError::AppKeyBelongsToAnotherIdentity { .. } => {
                    InviteBindingRefusal::KeyInUse
                }
                other => InviteBindingRefusal::Directory(other),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProviderFailureMessageRequest;
    use nook_auth2::{
        AppKey, IdentityCreation, IdentityDirectory, IdentityId, LocalIdentityLog, MemberLabelState,
    };

    fn protected(app_key: &AppKey) -> anyhow::Result<(IdentityDirectory, IdentityId)> {
        let created = IdentityDirectory::empty().create_identity(IdentityCreation {
            label: "Browser",
            app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        Ok((created.directory, created.identity_id))
    }

    #[test]
    fn a_key_holding_another_keyring_shows_the_passkey_in_use_message() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let (directory, _) = protected(&key)?;
        let invited = IdentityId::generate()?;

        // The browser's earlier keyring already has a replicated log.
        let refused = IdentityJoinKey {
            directory: &directory,
            app_key: &key,
            invited: &invited,
            local_log: LocalIdentityLog::Replicated,
        }
        .invite_binding();

        let Err(refusal @ InviteBindingRefusal::KeyInUse) = refused else {
            anyhow::bail!("expected the key-in-use refusal, got {refused:?}");
        };
        let shown = ProviderFailureMessageRequest {
            message: refusal.to_string(),
            operation_failed_key: keys::AuthStorageKey::SyncFailed.as_str().to_owned(),
        };
        assert_eq!(
            shown.translation_key(),
            keys::ErrorsKey::IdentityJoinPasskeyInUse.as_str()
        );
        Ok(())
    }

    #[test]
    fn a_fresh_key_still_adopts_the_invited_identity() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let (directory, local) = protected(&key)?;
        let invited = IdentityId::generate()?;

        let binding = IdentityJoinKey {
            directory: &directory,
            app_key: &key,
            invited: &invited,
            local_log: LocalIdentityLog::Empty,
        }
        .invite_binding()?;

        assert_eq!(
            binding,
            IdentityInvitationBinding::Adopt {
                local_identity_id: local
            }
        );
        Ok(())
    }

    #[test]
    fn other_directory_refusals_keep_their_own_cause() -> anyhow::Result<()> {
        let key = AppKey::generate()?;

        let refused = IdentityJoinKey {
            directory: &IdentityDirectory::empty(),
            app_key: &key,
            invited: &IdentityId::generate()?,
            local_log: LocalIdentityLog::Empty,
        }
        .invite_binding();

        assert!(matches!(
            refused,
            Err(InviteBindingRefusal::Directory(
                MultiDeviceError::IdentityEnrollmentRequired
            ))
        ));
        Ok(())
    }
}
