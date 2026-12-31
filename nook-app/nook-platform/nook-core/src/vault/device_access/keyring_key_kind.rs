//! Which kind of key this browser holds for a keyring.

use wasm_bindgen::prelude::wasm_bindgen;

use super::{DeviceAccessCredentialKind, DeviceAccessProtectionKind};

/// The key a keyring's card and overview name, read from the wrapped app
/// key this browser stores for one of its members.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyringKeyKind {
    /// This browser stores no key for any member of the keyring.
    NotOnThisBrowser,
    Passkey,
    DevicePassphrase,
}

impl KeyringKeyKind {
    /// A browser stores at most one key for a keyring. Members stored
    /// elsewhere, and a borrowed companion session, hold no key here.
    #[must_use]
    pub fn of_member_protections(
        protections: impl IntoIterator<Item = DeviceAccessProtectionKind>,
    ) -> Self {
        protections
            .into_iter()
            .find_map(
                |protection| match DeviceAccessCredentialKind::from(protection) {
                    DeviceAccessCredentialKind::Passkey => Some(Self::Passkey),
                    DeviceAccessCredentialKind::DevicePassphrase => Some(Self::DevicePassphrase),
                    DeviceAccessCredentialKind::Unavailable
                    | DeviceAccessCredentialKind::CompanionSession => None,
                },
            )
            .unwrap_or(Self::NotOnThisBrowser)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeviceAccessProtectionKind::{
        CompanionSession, DevicePassphrase, Missing, PasskeyAntiHacker, PasskeyStandard,
    };

    #[test]
    fn a_device_passphrase_keyring_is_not_reported_as_a_passkey() {
        assert_eq!(
            KeyringKeyKind::of_member_protections([Missing, DevicePassphrase]),
            KeyringKeyKind::DevicePassphrase
        );
    }

    #[test]
    fn both_passkey_modes_name_a_passkey() {
        for protection in [PasskeyStandard, PasskeyAntiHacker] {
            assert_eq!(
                KeyringKeyKind::of_member_protections([Missing, protection]),
                KeyringKeyKind::Passkey
            );
        }
    }

    #[test]
    fn members_without_a_local_key_leave_the_keyring_without_one_here() {
        assert_eq!(
            KeyringKeyKind::of_member_protections([]),
            KeyringKeyKind::NotOnThisBrowser
        );
        assert_eq!(
            KeyringKeyKind::of_member_protections([Missing, CompanionSession, Missing]),
            KeyringKeyKind::NotOnThisBrowser
        );
    }
}
