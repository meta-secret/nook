//! How an enrollment-code invite binds this browser's app key.
//!
//! An invite joins with the app key the browser already protects. When that
//! key's local keyring already belongs to another keyring, one passkey
//! holds one keyring, so the directory refuses with
//! [`MultiDeviceError::AppKeyBelongsToAnotherKeyring`](nook_auth2::MultiDeviceError::AppKeyBelongsToAnotherKeyring), which every host
//! reports as [`InviteRefusal::KeyInUse`](crate::InviteRefusal::KeyInUse).
//! A join by request instead stages a new key for the next keyring
//! ([`KeyringJoinKey::choose`]).
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use nook_auth2::{KeyringInvitationBinding, KeyringInvitationBindingRequest, MultiDeviceResult};

use super::keyring_join::KeyringJoinKey;

impl KeyringJoinKey<'_> {
    /// Bind the current app key to the keyring an invite names. A key that
    /// already holds another keyring is refused: an invite never stages a
    /// second key.
    pub fn invite_binding(&self) -> MultiDeviceResult<KeyringInvitationBinding> {
        self.directory
            .invitation_binding(&KeyringInvitationBindingRequest {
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
        AppKey, KeyringCreation, KeyringDirectory, KeyringDirectoryResolution, KeyringId,
        LocalKeyringLog, MemberLabelState, MultiDeviceErrorKind,
    };
    use nook_i18n::keys;

    impl KeyringJoinKey<'_> {
        fn protected(app_key: &AppKey) -> anyhow::Result<KeyringDirectoryResolution> {
            Ok(KeyringDirectory::empty().create_keyring(KeyringCreation {
                label: "Browser",
                app_key,
                member_label: MemberLabelState::Unnamed,
            })?)
        }
    }

    #[test]
    fn a_key_holding_another_keyring_shows_the_passkey_in_use_message() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let KeyringDirectoryResolution { directory, .. } = KeyringJoinKey::protected(&key)?;
        let invited = KeyringId::generate()?;

        // The browser's earlier keyring already has a replicated log.
        let refused = KeyringJoinKey {
            directory: &directory,
            app_key: &key,
            invited: &invited,
            local_log: LocalKeyringLog::Replicated,
        }
        .invite_binding();

        let Err(refusal @ MultiDeviceError::AppKeyBelongsToAnotherKeyring { .. }) = refused else {
            anyhow::bail!("expected the key-in-use refusal, got {refused:?}");
        };
        let failure = NookFailure::from(&refusal);
        assert_eq!(
            failure,
            NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse))
        );
        let report = failure.report(MessageKey::from(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::from(keys::ErrorsKey::IdentityJoinPasskeyInUse)
        );
        Ok(())
    }

    #[test]
    fn a_fresh_key_still_adopts_the_invited_keyring() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let KeyringDirectoryResolution {
            directory,
            keyring_id: local,
        } = KeyringJoinKey::protected(&key)?;
        let invited = KeyringId::generate()?;

        let binding = KeyringJoinKey {
            directory: &directory,
            app_key: &key,
            invited: &invited,
            local_log: LocalKeyringLog::Empty,
        }
        .invite_binding()?;

        assert_eq!(
            binding,
            KeyringInvitationBinding::Adopt {
                local_keyring_id: local
            }
        );
        Ok(())
    }

    #[test]
    fn other_directory_refusals_keep_their_own_cause() -> anyhow::Result<()> {
        let key = AppKey::generate()?;

        let refused = KeyringJoinKey {
            directory: &KeyringDirectory::empty(),
            app_key: &key,
            invited: &KeyringId::generate()?,
            local_log: LocalKeyringLog::Empty,
        }
        .invite_binding();

        let Err(refusal) = refused else {
            anyhow::bail!("expected a refusal, got {refused:?}");
        };
        assert!(matches!(
            refusal,
            MultiDeviceError::KeyringEnrollmentRequired
        ));
        assert_eq!(
            NookFailure::from(&refusal),
            NookFailure::Vault(VaultFailure::MultiDevice(
                MultiDeviceErrorKind::KeyringEnrollmentRequired
            ))
        );
        Ok(())
    }
}
