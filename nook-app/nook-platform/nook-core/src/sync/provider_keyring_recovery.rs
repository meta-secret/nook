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

use crate::{KeyringSetup, ProviderKeyringLog, ProviderLogCount};

/// Whether setup offers to recover a keyring with one of its recovery
/// passphrases, beside asking to join it. It does when this browser may join
/// the keyring and its log lists a passphrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringRecoveryOffer {
    Offered,
    NotOffered,
}

impl KeyringRecoveryOffer {
    pub(crate) fn of(setup: KeyringSetup, log: ProviderKeyringLog) -> Self {
        match (setup, log) {
            (
                KeyringSetup::RequestToJoin | KeyringSetup::Waiting,
                ProviderKeyringLog::Read {
                    recovery_passphrases,
                    ..
                },
            ) if recovery_passphrases != ProviderLogCount::default() => Self::Offered,
            (
                KeyringSetup::RequestToJoin | KeyringSetup::Waiting,
                ProviderKeyringLog::Read { .. } | ProviderKeyringLog::Absent,
            )
            | (
                KeyringSetup::Continue { .. } | KeyringSetup::InUse | KeyringSetup::Unavailable,
                ProviderKeyringLog::Read { .. } | ProviderKeyringLog::Absent,
            ) => Self::NotOffered,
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

    const MINE: &str = "idn_mineabcdefg";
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

    /// Setup offers recovering with a passphrase only for a keyring this
    /// browser may join whose log lists one.
    #[test]
    fn recovery_is_offered_beside_joining_when_the_log_lists_a_passphrase() -> anyhow::Result<()> {
        let with_passphrases = |count: u32, join: ProviderKeyringJoin| ProviderKeyringLog::Read {
            devices: crate::ProviderLogCount::from(1),
            newest_device: ProviderVaultTime::Unreported,
            vaults: crate::ProviderLogCount::from(0),
            recovery_passphrases: crate::ProviderLogCount::from(count),
            this_browser: false,
            join,
        };
        let offer = |log: ProviderKeyringLog| -> anyhow::Result<KeyringRecoveryOffer> {
            let keyring = Fixture::keyring(MINE, log)?;
            let choices = ProviderKeyringChoices {
                vaults: &[],
                keyrings: &[keyring],
                checks: &[],
                session: KeyringSession::NoKeyring,
            }
            .choices();
            Ok(Fixture::at(&choices, 0)?.recovery)
        };
        assert_eq!(
            offer(with_passphrases(2, ProviderKeyringJoin::NotAsked))?,
            KeyringRecoveryOffer::Offered
        );
        // Waiting on a join request still lets the passphrase in instead.
        assert_eq!(
            offer(with_passphrases(1, ProviderKeyringJoin::Requested))?,
            KeyringRecoveryOffer::Offered
        );
        assert_eq!(
            offer(with_passphrases(0, ProviderKeyringJoin::NotAsked))?,
            KeyringRecoveryOffer::NotOffered
        );
        assert_eq!(
            offer(ProviderKeyringLog::Absent)?,
            KeyringRecoveryOffer::NotOffered
        );
        // A browser that can finish joining needs no passphrase.
        assert_eq!(
            offer(with_passphrases(2, ProviderKeyringJoin::Approved))?,
            KeyringRecoveryOffer::NotOffered
        );
        Ok(())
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

    /// A keyring whose log lists a recovery passphrase can be joined with its
    /// words wherever this browser may join it, before asking its devices;
    /// one without a passphrase, or one this browser finishes joining,
    /// offers no words.
    #[test]
    fn a_keyring_with_a_passphrase_offers_recovering_with_its_words() -> anyhow::Result<()> {
        let decisions = |count: u32,
                         join: ProviderKeyringJoin,
                         session: KeyringSession|
         -> anyhow::Result<Vec<KeyringDecision>> {
            let log = ProviderKeyringLog::Read {
                devices: crate::ProviderLogCount::from(1),
                newest_device: ProviderVaultTime::Unreported,
                vaults: crate::ProviderLogCount::from(0),
                recovery_passphrases: crate::ProviderLogCount::from(count),
                this_browser: false,
                join,
            };
            let keyrings = [Fixture::keyring(OTHER, log)?];
            let choices = ProviderKeyringChoices {
                vaults: &[],
                keyrings: &keyrings,
                checks: &[],
                session,
            }
            .choices();
            Ok(Fixture::at(&choices, 0)?.decisions.clone())
        };
        assert_eq!(
            decisions(1, ProviderKeyringJoin::NotAsked, KeyringSession::NoKeyring)?,
            vec![
                KeyringDecision::AddToBrowser,
                KeyringDecision::RecoverWithPassphrase,
                KeyringDecision::AskToJoin,
            ]
        );
        assert_eq!(
            decisions(2, ProviderKeyringJoin::Denied, KeyringSession::KeyringInUse)?,
            vec![
                KeyringDecision::RecoverWithPassphrase,
                KeyringDecision::AskToJoin
            ]
        );
        // A request waiting on its devices can still be let in by the words.
        assert_eq!(
            decisions(1, ProviderKeyringJoin::Requested, KeyringSession::NoKeyring)?,
            vec![KeyringDecision::RecoverWithPassphrase]
        );
        assert_eq!(
            decisions(0, ProviderKeyringJoin::NotAsked, KeyringSession::NoKeyring)?,
            vec![KeyringDecision::AddToBrowser, KeyringDecision::AskToJoin]
        );
        assert_eq!(
            decisions(1, ProviderKeyringJoin::Approved, KeyringSession::NoKeyring)?,
            vec![KeyringDecision::FinishJoining]
        );
        Ok(())
    }
}
