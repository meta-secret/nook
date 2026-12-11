//! How an enrollment-code invite binds this browser's app key.
//!
//! An invite joins with the app key the browser already protects. When that
//! key's local identity already belongs to another keyring, one passkey
//! holds one keyring, so the directory refuses with
//! [`MultiDeviceError::AppKeyBelongsToAnotherIdentity`](nook_auth2::MultiDeviceError::AppKeyBelongsToAnotherIdentity), which every host
//! reports as [`InviteRefusal::KeyInUse`](crate::InviteRefusal::KeyInUse).
//! A join by request instead stages a new key for the next keyring
//! ([`IdentityJoinKey::choose`]).
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{IdentityInvitationBinding, IdentityInvitationBindingRequest, MultiDeviceResult};

use super::identity_join::IdentityJoinKey;

impl IdentityJoinKey<'_> {
    /// Bind the current app key to the identity an invite names. A key that
    /// already holds another keyring is refused: an invite never stages a
    /// second key.
    pub fn invite_binding(&self) -> MultiDeviceResult<IdentityInvitationBinding> {
        self.directory
            .invitation_binding(&IdentityInvitationBindingRequest {
                app_key: self.app_key,
                invited: self.invited,
                local_log: self.local_log,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InviteRefusal, MessageKey, NookFailure, Refusal, VaultFailure};
    use nook_auth2::MultiDeviceError;
    use nook_auth2::{
        AppKey, IdentityCreation, IdentityDirectory, IdentityDirectoryResolution, IdentityId,
        LocalIdentityLog, MemberLabelState, MultiDeviceErrorKind,
    };
    use nook_i18n::keys;

    impl IdentityJoinKey<'_> {
        fn protected(app_key: &AppKey) -> anyhow::Result<IdentityDirectoryResolution> {
            Ok(
                IdentityDirectory::empty().create_identity(IdentityCreation {
                    label: "Browser",
                    app_key,
                    member_label: MemberLabelState::Unnamed,
                })?,
            )
        }
    }

    #[test]
    fn a_key_holding_another_keyring_shows_the_passkey_in_use_message() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let IdentityDirectoryResolution { directory, .. } = IdentityJoinKey::protected(&key)?;
        let invited = IdentityId::generate()?;

        // The browser's earlier keyring already has a replicated log.
        let refused = IdentityJoinKey {
            directory: &directory,
            app_key: &key,
            invited: &invited,
            local_log: LocalIdentityLog::Replicated,
        }
        .invite_binding();

        let Err(refusal @ MultiDeviceError::AppKeyBelongsToAnotherIdentity { .. }) = refused else {
            anyhow::bail!("expected the key-in-use refusal, got {refused:?}");
        };
        let failure = NookFailure::from(&refusal);
        assert_eq!(
            failure,
            NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse))
        );
        let report = failure.report(MessageKey::of(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::of(keys::ErrorsKey::IdentityJoinPasskeyInUse)
        );
        Ok(())
    }

    #[test]
    fn a_fresh_key_still_adopts_the_invited_identity() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let IdentityDirectoryResolution {
            directory,
            identity_id: local,
        } = IdentityJoinKey::protected(&key)?;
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

        let Err(refusal) = refused else {
            anyhow::bail!("expected a refusal, got {refused:?}");
        };
        assert!(matches!(
            refusal,
            MultiDeviceError::IdentityEnrollmentRequired
        ));
        assert_eq!(
            NookFailure::from(&refusal),
            NookFailure::Vault(VaultFailure::MultiDevice(
                MultiDeviceErrorKind::IdentityEnrollmentRequired
            ))
        );
        Ok(())
    }
}
