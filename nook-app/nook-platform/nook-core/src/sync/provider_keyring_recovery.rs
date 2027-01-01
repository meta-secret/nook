//! Whether a keyring a sync provider lists can be recovered with one of its
//! recovery passphrases: offered beside asking to join wherever this browser
//! may join it and its log lists one. A provider holding one vault lists that
//! vault's keyring for the user's choice too when it can.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::{
    KeyringDecision, KeyringSession, KeyringSetup, KeyringStanding, ProviderKeyringLog,
    ProviderLogCount,
};

/// Whether setup offers to recover a keyring with one of its recovery
/// passphrases, beside asking to join it. It does when this browser may join
/// the keyring and its log lists a passphrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringRecoveryOffer {
    Offered,
    NotOffered,
}

/// Recovery is possible only while asking or waiting. A member that
/// syncs through an observed vault can finish setup, but only signed
/// membership offers the same action on the recovery screen.
pub(super) enum KeyringRoute {
    InUse,
    Unavailable,
    FinishSetupOnly,
    Continue(Continuation),
    Ask(KeyringRecoveryOffer),
    CheckOrAsk(KeyringRecoveryOffer),
    Waiting(KeyringRecoveryOffer),
}

pub(super) enum Continuation {
    FinishJoining,
    CheckedPasskey,
    PasskeyInUse,
}

impl From<&Continuation> for KeyringDecision {
    fn from(action: &Continuation) -> Self {
        match action {
            Continuation::FinishJoining => Self::FinishJoining,
            Continuation::CheckedPasskey => Self::AddToBrowser,
            Continuation::PasskeyInUse => Self::AddWithPasskeyInUse,
        }
    }
}

pub(super) struct KeyringEligibility<'a> {
    pub(super) standing: &'a KeyringStanding,
    pub(super) session: KeyringSession,
    pub(super) log: ProviderKeyringLog,
}

impl KeyringEligibility<'_> {
    fn recovery(&self) -> KeyringRecoveryOffer {
        match self.log {
            ProviderKeyringLog::Read {
                recovery_passphrases,
                ..
            } if recovery_passphrases != ProviderLogCount::default() => {
                KeyringRecoveryOffer::Offered
            }
            ProviderKeyringLog::Absent | ProviderKeyringLog::Read { .. } => {
                KeyringRecoveryOffer::NotOffered
            }
        }
    }

    pub(super) fn resolve(self) -> KeyringRoute {
        match self.standing {
            KeyringStanding::ThisBrowser => match self.session {
                KeyringSession::KeyringInUse => KeyringRoute::InUse,
                KeyringSession::NoKeyring => self.member_route(),
            },
            KeyringStanding::OtherKeyringHere { .. } => KeyringRoute::Unavailable,
            KeyringStanding::JoinApproved => KeyringRoute::Continue(Continuation::FinishJoining),
            KeyringStanding::OpenedByPasskey { .. } => {
                KeyringRoute::Continue(Continuation::CheckedPasskey)
            }
            KeyringStanding::PasskeyInUse => KeyringRoute::Continue(Continuation::PasskeyInUse),
            KeyringStanding::JoinRequested => KeyringRoute::Waiting(self.recovery()),
            KeyringStanding::Unchecked if self.session == KeyringSession::NoKeyring => {
                KeyringRoute::CheckOrAsk(self.recovery())
            }
            KeyringStanding::Unchecked
            | KeyringStanding::NotOpened
            | KeyringStanding::DeviceKeyNotMember
            | KeyringStanding::JoinDenied => KeyringRoute::Ask(self.recovery()),
        }
    }

    fn member_route(&self) -> KeyringRoute {
        match self.log {
            ProviderKeyringLog::Read {
                this_browser: true, ..
            } => KeyringRoute::Continue(Continuation::FinishJoining),
            ProviderKeyringLog::Read {
                this_browser: false,
                ..
            }
            | ProviderKeyringLog::Absent => KeyringRoute::FinishSetupOnly,
        }
    }
}

impl From<&KeyringRoute> for KeyringSetup {
    fn from(route: &KeyringRoute) -> Self {
        match route {
            KeyringRoute::InUse => Self::InUse,
            KeyringRoute::Unavailable => Self::Unavailable,
            KeyringRoute::FinishSetupOnly => Self::Continue {
                decision: KeyringDecision::FinishJoining,
            },
            KeyringRoute::Continue(action) => Self::Continue {
                decision: action.into(),
            },
            KeyringRoute::Ask(_) | KeyringRoute::CheckOrAsk(_) => Self::RequestToJoin,
            KeyringRoute::Waiting(_) => Self::Waiting,
        }
    }
}

impl From<&KeyringRoute> for KeyringRecoveryOffer {
    fn from(route: &KeyringRoute) -> Self {
        match route {
            KeyringRoute::Ask(offer)
            | KeyringRoute::CheckOrAsk(offer)
            | KeyringRoute::Waiting(offer) => *offer,
            KeyringRoute::InUse
            | KeyringRoute::Unavailable
            | KeyringRoute::FinishSetupOnly
            | KeyringRoute::Continue(_) => Self::NotOffered,
        }
    }
}

impl From<KeyringRoute> for Vec<KeyringDecision> {
    fn from(route: KeyringRoute) -> Self {
        use KeyringDecision::{AddToBrowser, AskToJoin, RecoverWithPassphrase};
        use KeyringRecoveryOffer::{NotOffered, Offered};
        match route {
            KeyringRoute::InUse
            | KeyringRoute::Unavailable
            | KeyringRoute::FinishSetupOnly
            | KeyringRoute::Waiting(NotOffered) => Self::new(),
            KeyringRoute::Continue(action) => vec![KeyringDecision::from(&action)],
            KeyringRoute::Ask(NotOffered) => vec![AskToJoin],
            KeyringRoute::Ask(Offered) => vec![RecoverWithPassphrase, AskToJoin],
            KeyringRoute::CheckOrAsk(NotOffered) => vec![AddToBrowser, AskToJoin],
            KeyringRoute::CheckOrAsk(Offered) => {
                vec![AddToBrowser, RecoverWithPassphrase, AskToJoin]
            }
            KeyringRoute::Waiting(Offered) => vec![RecoverWithPassphrase],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        FilingKeyring, KeyringDecision, KeyringId, KeyringSession, KeyringWords,
        ProviderKeyringChoice, ProviderKeyringChoices, ProviderKeyringDetails, ProviderKeyringJoin,
        ProviderListedKeyring, ProviderVaultName, ProviderVaultTime,
    };

    const OTHER: &str = "idn_otherabcdef";

    struct Fixture;

    impl Fixture {
        fn at(
            choices: &[ProviderKeyringChoice],
            index: usize,
        ) -> anyhow::Result<&ProviderKeyringChoice> {
            choices
                .get(index)
                .ok_or_else(|| anyhow::anyhow!("no keyring at {index}"))
        }

        fn keyring(raw: &str, log: ProviderKeyringLog) -> anyhow::Result<ProviderListedKeyring> {
            let keyring_id = KeyringId::parse(raw)?;
            Ok(ProviderListedKeyring {
                keyring: FilingKeyring {
                    short_id: raw.to_owned(),
                    name: ProviderVaultName::Unknown,
                    words: KeyringWords::of(&keyring_id),
                    keyring_id,
                    log,
                },
                details: ProviderKeyringDetails::default(),
            })
        }
    }

    #[test]
    fn a_signed_log_excluding_the_available_key_needs_no_passkey_check() -> anyhow::Result<()> {
        for session in [KeyringSession::NoKeyring, KeyringSession::KeyringInUse] {
            let log = ProviderKeyringLog::Read {
                devices: 1.into(),
                newest_device: ProviderVaultTime::Unreported,
                vaults: 0.into(),
                recovery_passphrases: 1.into(),
                this_browser: false,
                join: ProviderKeyringJoin::DeviceKeyNotMember,
            };
            let keyrings = [Fixture::keyring(OTHER, log)?];
            let choices = ProviderKeyringChoices {
                vaults: &[],
                keyrings: &keyrings,
                checks: &[],
                session,
            }
            .choices();
            let choice = Fixture::at(&choices, 0)?;
            assert_eq!(choice.standing, crate::KeyringStanding::DeviceKeyNotMember);
            assert_eq!(
                choice.passkey_check,
                crate::KeyringPasskeyCheck::Unavailable
            );
            assert_eq!(
                choice.decisions,
                [
                    KeyringDecision::RecoverWithPassphrase,
                    KeyringDecision::AskToJoin
                ]
            );
        }
        Ok(())
    }

    #[test]
    fn a_signed_member_on_the_recovery_screen_opens_using_its_existing_key() -> anyhow::Result<()> {
        let log = ProviderKeyringLog::Read {
            devices: 1.into(),
            newest_device: ProviderVaultTime::Unreported,
            vaults: 0.into(),
            recovery_passphrases: 0.into(),
            this_browser: true,
            join: ProviderKeyringJoin::NotAsked,
        };
        let keyrings = [Fixture::keyring(OTHER, log)?];
        let choices = ProviderKeyringChoices {
            vaults: &[],
            keyrings: &keyrings,
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        let choice = Fixture::at(&choices, 0)?;
        assert_eq!(choice.decisions, [KeyringDecision::FinishJoining]);
        assert_eq!(
            choice.passkey_check,
            crate::KeyringPasskeyCheck::Unavailable
        );
        Ok(())
    }

    #[test]
    fn a_keyring_with_a_passphrase_offers_recovering_with_its_words() -> anyhow::Result<()> {
        let log = ProviderKeyringLog::Read {
            devices: 1.into(),
            newest_device: ProviderVaultTime::Unreported,
            vaults: 0.into(),
            recovery_passphrases: 1.into(),
            this_browser: false,
            join: ProviderKeyringJoin::NotAsked,
        };
        let keyrings = [Fixture::keyring(OTHER, log)?];
        let choices = ProviderKeyringChoices {
            vaults: &[],
            keyrings: &keyrings,
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        let choice = Fixture::at(&choices, 0)?;
        assert_eq!(choice.recovery, KeyringRecoveryOffer::Offered);
        assert_eq!(
            choice.decisions,
            [
                KeyringDecision::AddToBrowser,
                KeyringDecision::RecoverWithPassphrase,
                KeyringDecision::AskToJoin,
            ]
        );
        Ok(())
    }

    #[test]
    fn waiting_for_approval_keeps_recovery_but_approval_ends_it() -> anyhow::Result<()> {
        let keyring = |join| {
            Fixture::keyring(
                OTHER,
                ProviderKeyringLog::Read {
                    devices: 1.into(),
                    newest_device: ProviderVaultTime::Unreported,
                    vaults: 0.into(),
                    recovery_passphrases: 2.into(),
                    this_browser: false,
                    join,
                },
            )
        };
        let pending = [keyring(ProviderKeyringJoin::Requested)?];
        let request = ProviderKeyringChoices {
            vaults: &[],
            keyrings: &pending,
            checks: &[],
            session: KeyringSession::NoKeyring,
        };
        let waiting = request.choices();
        let offered = Fixture::at(&waiting, 0)?;
        assert_eq!(offered.recovery, KeyringRecoveryOffer::Offered);
        assert_eq!(offered.decisions, [KeyringDecision::RecoverWithPassphrase]);

        let approved = [keyring(ProviderKeyringJoin::Approved)?];
        let completed = ProviderKeyringChoices {
            keyrings: &approved,
            ..request
        }
        .choices();
        let finished = Fixture::at(&completed, 0)?;
        assert_eq!(finished.recovery, KeyringRecoveryOffer::NotOffered);
        assert_eq!(finished.decisions, [KeyringDecision::FinishJoining]);
        Ok(())
    }
}
