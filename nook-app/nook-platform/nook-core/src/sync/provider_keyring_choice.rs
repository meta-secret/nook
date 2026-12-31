//! What the user can decide about each keyring a sync provider holds.
//!
//! Passkeys and devices belong to keyrings, not vaults, so a provider's
//! vaults are grouped under the keyring that files them and every decision
//! is made per keyring. Each keyring gets a standing (whether it opens on
//! this browser, and how) and the decisions that standing allows. Each
//! decision does something; a keyring nobody decides about is left as it
//! is. The checks run on the page name a keyring and its vaults once they
//! decrypted them.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::provider_keyring_details::ProviderVaultNameLookup;

use crate::{
    CredentialCheckReport, FilingKeyring, KeyringCheck, KeyringCheckOutcome, KeyringRecoveryOffer,
    ProviderKeyringDetails, ProviderKeyringJoin, ProviderKeyringLog, ProviderListedKeyring,
    ProviderVaultAccess, ProviderVaultName, ProviderVaultSummary,
};

/// Whether a keyring is in use on this browser, which merging needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringSession {
    /// No keyring is in use, as on the first-run or recovery screen.
    NoKeyring,
    /// A keyring is unlocked and in use.
    KeyringInUse,
}

/// Whether a keyring opens on this browser, and how.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyringStanding {
    /// This browser's own key is one of its devices: it syncs here.
    ThisBrowser,
    /// Another keyring on this browser was granted its vaults.
    #[serde(rename_all = "camelCase")]
    OtherKeyringHere { keyring_label: String },
    /// A passkey checked on this page belongs to it.
    OpenedByPasskey {
        /// The short form of the passkey's fingerprint.
        passkey: String,
    },
    /// This browser asked to join; a device of the keyring approves it.
    JoinRequested,
    /// A device of the keyring denied this browser's request.
    JoinDenied,
    /// A device approved this browser's request; finishing adds the
    /// keyring here.
    JoinApproved,
    /// Its passkey's key is a member, but here that key already holds the
    /// keyring in use, which has its own log or vaults. One key holds one
    /// keyring, so this one gets a new key here, protected by the same
    /// passkey, which the member key adds itself.
    PasskeyInUse,
    /// The signed keyring log excludes the available app key.
    DeviceKeyNotMember,
    /// Passkeys were checked here, and none belongs to it.
    NotOpened,
    /// Nothing on this browser has opened it yet.
    Unchecked,
}

impl From<&KeyringStanding> for KeyringPasskeyCheck {
    fn from(standing: &KeyringStanding) -> Self {
        match standing {
            KeyringStanding::NotOpened
            | KeyringStanding::Unchecked
            | KeyringStanding::JoinDenied => KeyringPasskeyCheck::Available,
            KeyringStanding::ThisBrowser
            | KeyringStanding::DeviceKeyNotMember
            | KeyringStanding::OtherKeyringHere { .. }
            | KeyringStanding::OpenedByPasskey { .. }
            | KeyringStanding::JoinRequested
            | KeyringStanding::JoinApproved
            | KeyringStanding::PasskeyInUse => KeyringPasskeyCheck::Unavailable,
        }
    }
}

impl KeyringStanding {
    /// The one setup action this standing allows. A member continues; anyone
    /// else asks to join, never adds by another passkey: setup already used
    /// the passkey that made this browser's key. With a keyring in use,
    /// the keyring this browser's key belongs to is that keyring: there is
    /// nothing to set up for it. On a browser with no keyring in use, a
    /// passkey made before restores the record of that keyring without its
    /// log or vault keys, so continuing finishes it here as an approved join
    /// does: the provider's log and this key's vault grants come here.
    #[must_use]
    pub fn setup(&self, session: KeyringSession) -> KeyringSetup {
        match self {
            Self::ThisBrowser => match session {
                KeyringSession::KeyringInUse => KeyringSetup::InUse,
                KeyringSession::NoKeyring => KeyringSetup::Continue {
                    decision: KeyringDecision::FinishJoining,
                },
            },
            Self::JoinApproved => KeyringSetup::Continue {
                decision: KeyringDecision::FinishJoining,
            },
            Self::OpenedByPasskey { .. } => KeyringSetup::Continue {
                decision: KeyringDecision::AddToBrowser,
            },
            Self::JoinRequested => KeyringSetup::Waiting,
            Self::JoinDenied | Self::DeviceKeyNotMember | Self::NotOpened | Self::Unchecked => {
                KeyringSetup::RequestToJoin
            }
            Self::PasskeyInUse => KeyringSetup::Continue {
                decision: KeyringDecision::AddWithPasskeyInUse,
            },
            Self::OtherKeyringHere { .. } => KeyringSetup::Unavailable,
        }
    }
}

/// One thing the user may decide to do with a keyring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum KeyringDecision {
    /// Add it to this browser as its own keyring, proven by its passkey.
    AddToBrowser,
    /// Join it with one of its recovery passphrases: this browser's fresh
    /// key is let in by the typed words, not by one of its devices.
    RecoverWithPassphrase,
    /// Ask one of its devices to let this browser join it.
    AskToJoin,
    /// Add the keyring a device approved this browser's request for.
    FinishJoining,
    /// Add it to this browser under a new key the passkey in use here
    /// protects; that passkey's member key adds the new key itself.
    AddWithPasskeyInUse,
}

/// What first-run setup does with a keyring: one action, decided by the
/// key this browser's passkey made. Its key is a member of the keyring or it
/// is not; nothing else is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyringSetup {
    /// This browser's key is a member: setup finishes on the keyring after
    /// the decision that brings it here.
    Continue { decision: KeyringDecision },
    /// The keyring in use here: nothing to set up.
    InUse,
    /// No key here is a member: ask one of its devices to let this browser in.
    RequestToJoin,
    /// This browser asked; a device of the keyring answers.
    Waiting,
    /// Another keyring on this browser holds its vaults; setup leaves it.
    Unavailable,
}

/// Whether to offer the read-only passkey check on this keyring card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub enum KeyringPasskeyCheck {
    Available,
    Unavailable,
}

/// One keyring a provider holds: its standing, what the user may decide,
/// the one action setup offers, and its vaults, named once a check
/// decrypted them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
pub struct ProviderKeyringChoice {
    pub keyring: FilingKeyring,
    pub standing: KeyringStanding,
    /// What can be done with it; empty when there is nothing to do.
    pub decisions: Vec<KeyringDecision>,
    pub setup: KeyringSetup,
    /// Whether setup also offers recovering it with a recovery passphrase.
    pub recovery: KeyringRecoveryOffer,
    pub passkey_check: KeyringPasskeyCheck,
    pub details: ProviderKeyringDetails,
    pub vaults: Vec<ProviderVaultSummary>,
}

/// A provider listing, the checks run on the page, and the session.
#[derive(Clone, Copy, Debug)]
pub struct ProviderKeyringChoices<'a> {
    pub vaults: &'a [ProviderVaultSummary],
    /// Every keyring the listing names, a vaultless one included.
    pub keyrings: &'a [ProviderListedKeyring],
    pub checks: &'a [CredentialCheckReport],
    pub session: KeyringSession,
}

impl ProviderKeyringChoices<'_> {
    /// Every listed keyring: the keyrings filing vaults in listing order,
    /// then each keyring that files none, so it can be set up or joined as
    /// well.
    #[must_use]
    pub fn choices(&self) -> Vec<ProviderKeyringChoice> {
        let mut choices: Vec<ProviderKeyringChoice> = Vec::new();
        for summary in self.vaults {
            let vault = self.named_vault(summary);
            if let Some(choice) = choices
                .iter_mut()
                .find(|choice| choice.keyring.keyring_id == summary.keyring.keyring_id)
            {
                choice.vaults.push(vault);
            } else {
                choices.push(ProviderKeyringChoice {
                    keyring: self.named_keyring(&summary.keyring),
                    standing: KeyringStanding::Unchecked,
                    decisions: Vec::new(),
                    setup: KeyringSetup::Unavailable,
                    recovery: KeyringRecoveryOffer::NotOffered,
                    passkey_check: KeyringPasskeyCheck::Unavailable,
                    details: ProviderKeyringDetails::default(),
                    vaults: vec![vault],
                });
            }
        }
        for listed in self.keyrings {
            let keyring = &listed.keyring;
            if !choices
                .iter()
                .any(|choice| choice.keyring.keyring_id == keyring.keyring_id)
            {
                choices.push(ProviderKeyringChoice {
                    keyring: self.named_keyring(keyring),
                    standing: KeyringStanding::Unchecked,
                    decisions: Vec::new(),
                    setup: KeyringSetup::Unavailable,
                    recovery: KeyringRecoveryOffer::NotOffered,
                    passkey_check: KeyringPasskeyCheck::Unavailable,
                    details: ProviderKeyringDetails::default(),
                    vaults: Vec::new(),
                });
            }
        }
        for choice in &mut choices {
            choice.details = self.keyring_details(choice);
            choice.standing = self.standing(choice);
            choice.passkey_check = KeyringPasskeyCheck::from(&choice.standing);
            choice.setup = choice.standing.setup(self.session);
            choice.recovery = KeyringRecoveryOffer::of(choice.setup, choice.keyring.log);
            choice.decisions = self.decisions(choice);
        }
        choices
    }

    fn standing(&self, choice: &ProviderKeyringChoice) -> KeyringStanding {
        let (held_here, join) = match choice.keyring.log {
            ProviderKeyringLog::Read {
                this_browser, join, ..
            } => (this_browser, join),
            ProviderKeyringLog::Absent => (false, ProviderKeyringJoin::NotAsked),
        };
        if held_here
            || (join == ProviderKeyringJoin::NotAsked
                && choice
                    .vaults
                    .iter()
                    .any(|vault| vault.access == ProviderVaultAccess::Syncs))
        {
            return KeyringStanding::ThisBrowser;
        }
        for vault in &choice.vaults {
            if let ProviderVaultAccess::OtherKeyringHere { keyring_label } = &vault.access {
                return KeyringStanding::OtherKeyringHere {
                    keyring_label: keyring_label.clone(),
                };
            }
        }
        // The keyring's own log says where this browser's request stands.
        match join {
            ProviderKeyringJoin::Approved => return KeyringStanding::JoinApproved,
            ProviderKeyringJoin::KeyInUse => return KeyringStanding::PasskeyInUse,
            ProviderKeyringJoin::Requested => return KeyringStanding::JoinRequested,
            ProviderKeyringJoin::Denied => return KeyringStanding::JoinDenied,
            ProviderKeyringJoin::DeviceKeyNotMember | ProviderKeyringJoin::NotAsked => {}
        }
        if let Some(passkey) = self.opening_passkey(&choice.keyring) {
            return KeyringStanding::OpenedByPasskey { passkey };
        }
        if join == ProviderKeyringJoin::DeviceKeyNotMember {
            KeyringStanding::DeviceKeyNotMember
        } else if self.passkey_checked() {
            KeyringStanding::NotOpened
        } else {
            KeyringStanding::Unchecked
        }
    }

    /// What a standing allows. Adding and merging need the keyring's
    /// passkey: one a check found, or, on a browser with no keyring yet,
    /// the passkey the user taps when the plan runs. A keyring this
    /// browser may join whose log lists a recovery passphrase can also be
    /// joined with its words, before asking its devices.
    fn decisions(&self, choice: &ProviderKeyringChoice) -> Vec<KeyringDecision> {
        let mut decisions = match (&choice.standing, self.session) {
            (KeyringStanding::ThisBrowser, KeyringSession::NoKeyring)
                if matches!(choice.keyring.log, ProviderKeyringLog::Read { this_browser: true, .. }) =>
            {
                vec![KeyringDecision::FinishJoining]
            }
            (KeyringStanding::ThisBrowser | KeyringStanding::OtherKeyringHere { .. } | KeyringStanding::JoinRequested, _) => Vec::new(),
            (KeyringStanding::JoinApproved, _) => {
                vec![KeyringDecision::FinishJoining]
            }
            (KeyringStanding::PasskeyInUse, _) => {
                vec![KeyringDecision::AddWithPasskeyInUse]
            }
            // A passkey that opens the keyring completes it here: there
            // is nothing to merge.
            (KeyringStanding::OpenedByPasskey { .. }, _) => {
                vec![KeyringDecision::AddToBrowser]
            }
            (KeyringStanding::Unchecked, KeyringSession::NoKeyring) => {
                vec![KeyringDecision::AddToBrowser, KeyringDecision::AskToJoin]
            }
            (
                KeyringStanding::Unchecked | KeyringStanding::NotOpened,
                KeyringSession::KeyringInUse,
            )
            | (KeyringStanding::NotOpened, KeyringSession::NoKeyring)
            // A denied request may be asked again.
            | (KeyringStanding::DeviceKeyNotMember | KeyringStanding::JoinDenied, _) => {
                vec![KeyringDecision::AskToJoin]
            }
        };
        match choice.recovery {
            KeyringRecoveryOffer::Offered => {
                let before_asking = decisions
                    .iter()
                    .position(|decision| *decision == KeyringDecision::AskToJoin)
                    .unwrap_or(decisions.len());
                decisions.insert(before_asking, KeyringDecision::RecoverWithPassphrase);
            }
            KeyringRecoveryOffer::NotOffered => {}
        }
        decisions
    }

    /// The short id of the first checked passkey that opened the keyring.
    fn opening_passkey(&self, keyring: &FilingKeyring) -> Option<String> {
        self.checks.iter().find_map(|report| {
            report
                .keyrings
                .iter()
                .any(|checked| {
                    checked.keyring_id == keyring.keyring_id
                        && checked.outcome == KeyringCheckOutcome::Opens
                })
                .then(|| PasskeyFingerprint(&report.credential.fingerprint).short())
        })
    }

    fn passkey_checked(&self) -> bool {
        !self.checks.is_empty()
    }

    fn checked_keyrings(&self) -> impl Iterator<Item = &KeyringCheck> {
        self.checks.iter().flat_map(|report| &report.keyrings)
    }

    /// The keyring, named once a passkey opened it.
    fn named_keyring(&self, keyring: &FilingKeyring) -> FilingKeyring {
        let mut named = keyring.clone();
        if named.name == ProviderVaultName::Unknown
            && let Some(name) = self
                .checked_keyrings()
                .filter(|checked| {
                    checked.keyring_id == keyring.keyring_id
                        && checked.outcome == KeyringCheckOutcome::Opens
                })
                .map(|checked| &checked.name)
                .find(|name| **name != ProviderVaultName::Unknown)
        {
            named.name = name.clone();
        }
        named
    }

    /// Use the verified registry, even where Drive does not replicate every
    /// member vault. A keyring with no log only knows its filed namespaces.
    fn keyring_details(&self, choice: &ProviderKeyringChoice) -> ProviderKeyringDetails {
        let Some(listed) = self
            .keyrings
            .iter()
            .find(|listed| listed.keyring.keyring_id == choice.keyring.keyring_id)
        else {
            return ProviderKeyringDetails::from(choice.vaults.as_slice());
        };
        match listed.keyring.log {
            ProviderKeyringLog::Absent => ProviderKeyringDetails::from(choice.vaults.as_slice()),
            ProviderKeyringLog::Read { .. } => listed.after_checks(self.checks),
        }
    }

    /// The vault, named once a check decrypted it.
    fn named_vault(&self, summary: &ProviderVaultSummary) -> ProviderVaultSummary {
        ProviderVaultSummary {
            name: ProviderVaultNameLookup {
                store_id: &summary.store_id,
                name: &summary.name,
            }
            .after_checks(self.checks),
            ..summary.clone()
        }
    }
}

/// A passkey's fingerprint, `passkey_` and sixteen hex digits.
struct PasskeyFingerprint<'a>(&'a str);

impl PasskeyFingerprint<'_> {
    /// The eight characters people compare by eye.
    fn short(&self) -> String {
        let raw = self.0;
        raw.strip_prefix("passkey_")
            .unwrap_or(raw)
            .chars()
            .take(8)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CheckedCredential, KeyringId, KeyringWords, ProviderKeyringDevices, ProviderKeyringVault,
        ProviderVaultTime, StoreId, VaultCheck, VaultCheckOutcome,
    };
    use std::slice;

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

        fn first_vault_name(choice: &ProviderKeyringChoice) -> Option<&ProviderVaultName> {
            choice.vaults.first().map(|vault| &vault.name)
        }

        fn keyring(raw: &str, log: ProviderKeyringLog) -> anyhow::Result<FilingKeyring> {
            let keyring_id = KeyringId::parse(raw)?;
            Ok(FilingKeyring {
                short_id: raw.to_owned(),
                name: ProviderVaultName::Unknown,
                words: KeyringWords::of(&keyring_id),
                keyring_id,
                log,
            })
        }

        fn vault(
            store: &str,
            keyring: &FilingKeyring,
            access: ProviderVaultAccess,
        ) -> anyhow::Result<ProviderVaultSummary> {
            Ok(ProviderVaultSummary {
                store_id: StoreId::parse(store)?,
                short_id: store.to_owned(),
                name: ProviderVaultName::Unknown,
                keyring: keyring.clone(),
                created: ProviderVaultTime::Unreported,
                last_activity: ProviderVaultTime::Unreported,
                event_count: crate::ProviderEventCount::default(),
                access,
            })
        }

        /// A log read for a keyring, telling where this browser's join stands.
        fn log_with(join: ProviderKeyringJoin) -> ProviderKeyringLog {
            ProviderKeyringLog::Read {
                devices: crate::ProviderLogCount::from(2),
                newest_device: ProviderVaultTime::Unreported,
                vaults: crate::ProviderLogCount::from(1),
                recovery_passphrases: crate::ProviderLogCount::from(0),
                this_browser: false,
                join,
            }
        }

        /// The one keyring a listing of one locked vault holds.
        fn only_choice(
            join: ProviderKeyringJoin,
            session: KeyringSession,
        ) -> anyhow::Result<ProviderKeyringChoice> {
            let other = Self::keyring(OTHER, Self::log_with(join))?;
            let vaults = [Self::vault(
                OTHER_VAULT,
                &other,
                ProviderVaultAccess::Locked,
            )?];
            ProviderKeyringChoices {
                vaults: &vaults,
                keyrings: &[],
                checks: &[],
                session,
            }
            .choices()
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("the listing holds one keyring"))
        }

        fn passkey_opening(
            keyring: &FilingKeyring,
            store: &str,
        ) -> anyhow::Result<CredentialCheckReport> {
            Ok(CredentialCheckReport {
                credential: CheckedCredential {
                    fingerprint: "passkey_a1b2c3d4e5f60708".to_owned(),
                },
                keyrings: vec![KeyringCheck {
                    keyring_id: keyring.keyring_id.clone(),
                    words: keyring.words.clone(),
                    name: ProviderVaultName::named("Personal"),
                    outcome: KeyringCheckOutcome::Opens,
                    devices: ProviderKeyringDevices::Listed {
                        creator: crate::ProviderKeyringDevice {
                            app_id: crate::AppKey::generate()?.app_id().clone(),
                            label: crate::MemberLabel::from_trusted("Creator".to_owned()),
                        },
                        creator_device: crate::CreatorDevice::Unavailable,
                        registrations: Vec::new(),
                        devices: Vec::new(),
                    },
                    vaults: vec![VaultCheck {
                        store_id: StoreId::parse(store)?,
                        short_id: store.to_owned(),
                        outcome: VaultCheckOutcome::Opens {
                            name: ProviderVaultName::named("Family"),
                        },
                    }],
                }],
            })
        }
    }

    /// A keyring the provider holds a log for but that files no vault
    /// there gets a card too, after the vault cards, which keep their order.
    #[test]
    fn a_vaultless_keyring_gets_a_card_after_the_vault_cards() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, Fixture::log_with(ProviderKeyringJoin::NotAsked))?;
        let other = Fixture::keyring(OTHER, Fixture::log_with(ProviderKeyringJoin::NotAsked))?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::Locked,
        )?];
        let keyrings = [&other, &mine].map(|keyring| ProviderListedKeyring {
            keyring: keyring.clone(),
            details: ProviderKeyringDetails::default(),
        });
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &keyrings,
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        let order: Vec<&KeyringId> = choices
            .iter()
            .map(|choice| &choice.keyring.keyring_id)
            .collect();
        assert_eq!(order, [&other.keyring_id, &mine.keyring_id]);
        let vaultless = Fixture::at(&choices, 1)?;
        assert!(vaultless.vaults.is_empty());
        // Nothing here opens it yet, so it can be asked to join.
        assert_eq!(vaultless.setup, KeyringSetup::RequestToJoin);
        Ok(())
    }

    const MINE: &str = "idn_mineabcdefg";
    const OTHER: &str = "idn_otherabcdef";
    const MY_VAULT: &str = "store_mineabcdefg";
    const OTHER_VAULT: &str = "store_otherabcdeg";
    const SECOND_VAULT: &str = "store_secondabcdg";

    #[test]
    fn the_keyring_this_browser_holds_needs_no_decision() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::KeyringInUse,
        }
        .choices();

        assert_eq!(choices.len(), 1);
        assert_eq!(
            Fixture::at(&choices, 0)?.standing,
            KeyringStanding::ThisBrowser
        );
        assert!(Fixture::at(&choices, 0)?.decisions.is_empty());
        Ok(())
    }

    #[test]
    fn vaults_are_grouped_under_their_keyring_in_listing_order() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let other = Fixture::keyring(OTHER, ProviderKeyringLog::Absent)?;
        let vaults = [
            Fixture::vault(OTHER_VAULT, &other, ProviderVaultAccess::Locked)?,
            Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?,
            Fixture::vault(SECOND_VAULT, &other, ProviderVaultAccess::Locked)?,
        ];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::KeyringInUse,
        }
        .choices();

        let order: Vec<_> = choices
            .iter()
            .map(|choice| (choice.keyring.keyring_id.as_str(), choice.vaults.len()))
            .collect();
        assert_eq!(order, vec![(OTHER, 2), (MINE, 1)]);
        Ok(())
    }

    #[test]
    fn a_checked_passkey_offers_adding_and_names_the_keyring() -> anyhow::Result<()> {
        let other = Fixture::keyring(
            OTHER,
            Fixture::log_with(ProviderKeyringJoin::DeviceKeyNotMember),
        )?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::Locked,
        )?];
        let checks = [Fixture::passkey_opening(&other, OTHER_VAULT)?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &checks,
            session: KeyringSession::KeyringInUse,
        }
        .choices();

        let choice = Fixture::at(&choices, 0)?;
        assert_eq!(
            choice.standing,
            KeyringStanding::OpenedByPasskey {
                passkey: "a1b2c3d4".to_owned()
            }
        );
        assert_eq!(choice.decisions, vec![KeyringDecision::AddToBrowser]);
        assert_eq!(choice.passkey_check, KeyringPasskeyCheck::Unavailable);
        assert_eq!(choice.keyring.name, ProviderVaultName::named("Personal"));
        assert_eq!(choice.details.devices, ProviderKeyringDevices::Unavailable);
        let [vault] = choice.details.vaults.as_slice() else {
            anyhow::bail!("one observed namespace supplies one vault link");
        };
        assert_eq!(vault.name, ProviderVaultName::named("Family"));
        assert_eq!(
            Fixture::first_vault_name(choice),
            Some(&ProviderVaultName::named("Family"))
        );
        Ok(())
    }

    #[test]
    fn linked_vaults_use_the_verified_registry_and_authorized_names() -> anyhow::Result<()> {
        let keyring = Fixture::keyring(OTHER, Fixture::log_with(ProviderKeyringJoin::NotAsked))?;
        let observed = Fixture::vault(OTHER_VAULT, &keyring, ProviderVaultAccess::Locked)?;
        let stale = Fixture::vault(MY_VAULT, &keyring, ProviderVaultAccess::Locked)?;
        let registered = [OTHER_VAULT, SECOND_VAULT].map(|store| -> anyhow::Result<_> {
            Ok(ProviderKeyringVault {
                store_id: StoreId::parse(store)?,
                name: ProviderVaultName::Unknown,
                site: crate::ProviderSiteHint::Unrecorded,
            })
        });
        let [first, missing] = registered;
        let listed = ProviderListedKeyring {
            keyring: keyring.clone(),
            details: ProviderKeyringDetails {
                devices: ProviderKeyringDevices::Locked,
                vaults: vec![first?, missing?],
                ..ProviderKeyringDetails::default()
            },
        };
        let mut unrelated = Fixture::passkey_opening(&keyring, MY_VAULT)?;
        let [report] = unrelated.keyrings.as_mut_slice() else {
            anyhow::bail!("a check in this fixture reports one keyring");
        };
        report.outcome = KeyringCheckOutcome::VaultsOnly;
        let choices = ProviderKeyringChoices {
            vaults: &[observed.clone(), stale.clone()],
            keyrings: slice::from_ref(&listed),
            checks: &[unrelated],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        let checked = Fixture::at(&choices, 0)?;
        assert_eq!(checked.keyring.name, ProviderVaultName::Unknown);
        assert_eq!(checked.passkey_check, KeyringPasskeyCheck::Available);
        assert_eq!(checked.details, listed.details);
        let choices = ProviderKeyringChoices {
            vaults: &[observed, stale],
            keyrings: &[listed],
            checks: &[Fixture::passkey_opening(&keyring, OTHER_VAULT)?],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        let checked = Fixture::at(&choices, 0)?;
        assert_eq!(checked.vaults.len(), 2);
        assert!(matches!(
            checked.details.devices,
            ProviderKeyringDevices::Listed { .. }
        ));
        let [named, unavailable] = checked.details.vaults.as_slice() else {
            anyhow::bail!("only the two registered vaults are linked");
        };
        assert_eq!(named.store_id, StoreId::parse(OTHER_VAULT)?);
        assert_eq!(named.name, ProviderVaultName::named("Family"));
        assert_eq!(unavailable.store_id, StoreId::parse(SECOND_VAULT)?);
        assert_eq!(unavailable.name, ProviderVaultName::Unknown);
        Ok(())
    }

    #[test]
    fn an_empty_browser_can_recover_or_ask_to_join_an_unchecked_keyring() -> anyhow::Result<()> {
        let other = Fixture::keyring(OTHER, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::Unchecked,
        )?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();

        assert_eq!(
            Fixture::at(&choices, 0)?.standing,
            KeyringStanding::Unchecked
        );
        assert_eq!(
            Fixture::at(&choices, 0)?.decisions,
            vec![KeyringDecision::AddToBrowser, KeyringDecision::AskToJoin]
        );
        Ok(())
    }

    #[test]
    fn a_keyring_no_checked_passkey_opens_can_only_be_joined() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let other = Fixture::keyring(OTHER, ProviderKeyringLog::Absent)?;
        let vaults = [
            Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?,
            Fixture::vault(OTHER_VAULT, &other, ProviderVaultAccess::Locked)?,
        ];
        // The checked passkey opens the keyring in use, not the other one.
        let checks = [Fixture::passkey_opening(&mine, MY_VAULT)?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &checks,
            session: KeyringSession::KeyringInUse,
        }
        .choices();

        assert_eq!(
            Fixture::at(&choices, 1)?.standing,
            KeyringStanding::NotOpened
        );
        assert_eq!(
            Fixture::at(&choices, 1)?.decisions,
            vec![KeyringDecision::AskToJoin]
        );
        Ok(())
    }

    #[test]
    fn a_pending_join_request_waits_with_nothing_to_decide() -> anyhow::Result<()> {
        for session in [KeyringSession::NoKeyring, KeyringSession::KeyringInUse] {
            let choice = Fixture::only_choice(ProviderKeyringJoin::Requested, session)?;
            assert_eq!(choice.standing, KeyringStanding::JoinRequested);
            assert!(choice.decisions.is_empty());
        }
        Ok(())
    }

    #[test]
    fn a_denied_join_request_can_be_asked_again() -> anyhow::Result<()> {
        let choice =
            Fixture::only_choice(ProviderKeyringJoin::Denied, KeyringSession::KeyringInUse)?;
        assert_eq!(choice.standing, KeyringStanding::JoinDenied);
        assert_eq!(choice.decisions, vec![KeyringDecision::AskToJoin]);
        Ok(())
    }

    #[test]
    fn an_approved_join_request_offers_finishing_the_join() -> anyhow::Result<()> {
        for session in [KeyringSession::NoKeyring, KeyringSession::KeyringInUse] {
            let choice = Fixture::only_choice(ProviderKeyringJoin::Approved, session)?;
            assert_eq!(choice.standing, KeyringStanding::JoinApproved);
            assert_eq!(choice.decisions, vec![KeyringDecision::FinishJoining]);
        }
        Ok(())
    }

    #[test]
    fn a_member_key_that_holds_the_keyring_in_use_adds_it_with_the_same_passkey()
    -> anyhow::Result<()> {
        // The same passkey made the keyring in use here, which has vaults,
        // and is a member of the listed one: that key cannot take a second
        // keyring, so continuing adds it under a new key the same passkey
        // protects, which the member key adds itself.
        for session in [KeyringSession::NoKeyring, KeyringSession::KeyringInUse] {
            let choice = Fixture::only_choice(ProviderKeyringJoin::KeyInUse, session)?;
            assert_eq!(choice.standing, KeyringStanding::PasskeyInUse);
            assert_eq!(choice.decisions, vec![KeyringDecision::AddWithPasskeyInUse]);
            assert_eq!(
                choice.setup,
                KeyringSetup::Continue {
                    decision: KeyringDecision::AddWithPasskeyInUse,
                }
            );
        }
        Ok(())
    }

    #[test]
    fn a_vault_access_request_alone_does_not_mark_the_keyring_requested() -> anyhow::Result<()> {
        let other = Fixture::keyring(OTHER, Fixture::log_with(ProviderKeyringJoin::NotAsked))?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::Requested,
        )?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::KeyringInUse,
        }
        .choices();

        let choice = Fixture::at(&choices, 0)?;
        assert_eq!(choice.standing, KeyringStanding::Unchecked);
        assert_eq!(choice.decisions, vec![KeyringDecision::AskToJoin]);
        Ok(())
    }

    #[test]
    fn setup_continues_on_a_keyring_this_browsers_key_is_a_member_of() -> anyhow::Result<()> {
        let approved =
            Fixture::only_choice(ProviderKeyringJoin::Approved, KeyringSession::NoKeyring)?;
        assert_eq!(
            approved.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::FinishJoining
            }
        );

        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?];
        let held = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        assert!(Fixture::at(&held, 0)?.decisions.is_empty());
        assert_eq!(
            Fixture::at(&held, 0)?.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::FinishJoining
            }
        );
        Ok(())
    }

    #[test]
    fn the_keyring_this_browsers_key_belongs_to_is_in_use_when_one_is() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?];
        let setup = |session| -> anyhow::Result<KeyringSetup> {
            let choices = ProviderKeyringChoices {
                vaults: &vaults,
                keyrings: &[],
                checks: &[],
                session,
            }
            .choices();
            Ok(Fixture::at(&choices, 0)?.setup)
        };

        // On a browser with no keyring in use, its member key continues on
        // it, bringing the provider's log and its vault grants here.
        assert_eq!(
            setup(KeyringSession::NoKeyring)?,
            KeyringSetup::Continue {
                decision: KeyringDecision::FinishJoining
            }
        );
        // With a keyring in use, it is that keyring.
        assert_eq!(setup(KeyringSession::KeyringInUse)?, KeyringSetup::InUse);
        Ok(())
    }

    #[test]
    fn setup_asks_to_join_a_keyring_no_key_here_is_a_member_of() -> anyhow::Result<()> {
        for join in [ProviderKeyringJoin::NotAsked, ProviderKeyringJoin::Denied] {
            let choice = Fixture::only_choice(join, KeyringSession::NoKeyring)?;
            // Recovering by another passkey is a decision elsewhere, never setup's.
            assert_eq!(choice.setup, KeyringSetup::RequestToJoin);
        }
        Ok(())
    }

    #[test]
    fn setup_waits_on_a_join_this_browser_asked_for() -> anyhow::Result<()> {
        let choice =
            Fixture::only_choice(ProviderKeyringJoin::Requested, KeyringSession::NoKeyring)?;
        assert_eq!(choice.setup, KeyringSetup::Waiting);
        Ok(())
    }

    #[test]
    fn setup_adds_a_keyring_a_checked_passkey_opens() -> anyhow::Result<()> {
        let other = Fixture::keyring(OTHER, Fixture::log_with(ProviderKeyringJoin::NotAsked))?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::Locked,
        )?];
        let checks = [Fixture::passkey_opening(&other, OTHER_VAULT)?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &checks,
            session: KeyringSession::NoKeyring,
        }
        .choices();
        assert_eq!(
            Fixture::at(&choices, 0)?.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::AddToBrowser
            }
        );
        Ok(())
    }

    #[test]
    fn setup_leaves_a_keyring_another_keyring_here_holds() -> anyhow::Result<()> {
        let other = Fixture::keyring(OTHER, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(
            OTHER_VAULT,
            &other,
            ProviderVaultAccess::OtherKeyringHere {
                keyring_label: "Work".to_owned(),
            },
        )?];
        let choices = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::NoKeyring,
        }
        .choices();
        assert_eq!(Fixture::at(&choices, 0)?.setup, KeyringSetup::Unavailable);
        Ok(())
    }
}
