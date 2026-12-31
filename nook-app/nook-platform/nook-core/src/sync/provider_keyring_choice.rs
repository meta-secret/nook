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
use crate::provider_keyring_recovery::KeyringEligibility;

use crate::{
    CheckedCredential, CredentialCheckReport, FilingKeyring, KeyringCheck, KeyringCheckOutcome,
    KeyringRecoveryOffer, ProviderKeyringDetails, ProviderKeyringJoin, ProviderKeyringLog,
    ProviderListedKeyring, ProviderVaultAccess, ProviderVaultName, ProviderVaultSummary,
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
            | KeyringStanding::JoinDenied => Self::Available,
            KeyringStanding::ThisBrowser
            | KeyringStanding::DeviceKeyNotMember
            | KeyringStanding::OtherKeyringHere { .. }
            | KeyringStanding::OpenedByPasskey { .. }
            | KeyringStanding::JoinRequested
            | KeyringStanding::JoinApproved
            | KeyringStanding::PasskeyInUse => Self::Unavailable,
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

/// A namespace can contribute a vault before the keyring log is listed.
/// It carries no provisional setup action or authorization decision.
struct FiledVaults {
    keyring: FilingKeyring,
    vaults: Vec<ProviderVaultSummary>,
}

impl FiledVaults {
    fn resolve(self, listing: &ProviderKeyringChoices<'_>) -> ProviderKeyringChoice {
        let standing = self.standing(listing.checks);
        let route = KeyringEligibility {
            standing: &standing,
            session: listing.session,
            log: self.keyring.log,
        }
        .resolve();
        ProviderKeyringChoice {
            details: listing.keyring_details(&self),
            keyring: self.keyring,
            vaults: self.vaults,
            setup: (&route).into(),
            recovery: (&route).into(),
            decisions: route.into(),
            passkey_check: (&standing).into(),
            standing,
        }
    }

    fn standing(&self, checks: &[CredentialCheckReport]) -> KeyringStanding {
        let join = match self.keyring.log {
            ProviderKeyringLog::Read {
                this_browser: true, ..
            } => return KeyringStanding::ThisBrowser,
            ProviderKeyringLog::Read {
                this_browser: false,
                join,
                ..
            } => join,
            ProviderKeyringLog::Absent => ProviderKeyringJoin::NotAsked,
        };
        if let ProviderKeyringJoin::NotAsked = join
            && self
                .vaults
                .iter()
                .any(|vault| vault.access == ProviderVaultAccess::Syncs)
        {
            return KeyringStanding::ThisBrowser;
        }
        for vault in &self.vaults {
            if let ProviderVaultAccess::OtherKeyringHere { keyring_label } = &vault.access {
                return KeyringStanding::OtherKeyringHere {
                    keyring_label: keyring_label.clone(),
                };
            }
        }
        match join {
            ProviderKeyringJoin::Approved => KeyringStanding::JoinApproved,
            ProviderKeyringJoin::KeyInUse => KeyringStanding::PasskeyInUse,
            ProviderKeyringJoin::Requested => KeyringStanding::JoinRequested,
            ProviderKeyringJoin::Denied => KeyringStanding::JoinDenied,
            ProviderKeyringJoin::DeviceKeyNotMember | ProviderKeyringJoin::NotAsked => {
                match self.passkey_evidence(checks) {
                    PasskeyEvidence::Opened(credential) => KeyringStanding::from(credential),
                    PasskeyEvidence::NoMatch | PasskeyEvidence::Unchecked
                        if join == ProviderKeyringJoin::DeviceKeyNotMember =>
                    {
                        KeyringStanding::DeviceKeyNotMember
                    }
                    PasskeyEvidence::NoMatch => KeyringStanding::NotOpened,
                    PasskeyEvidence::Unchecked => KeyringStanding::Unchecked,
                }
            }
        }
    }

    fn passkey_evidence<'a>(&self, checks: &'a [CredentialCheckReport]) -> PasskeyEvidence<'a> {
        match checks.iter().find(|report| {
            report.keyrings.iter().any(|checked| {
                checked.keyring_id == self.keyring.keyring_id
                    && checked.outcome == KeyringCheckOutcome::Opens
            })
        }) {
            Some(report) => PasskeyEvidence::Opened(OpeningPasskey {
                credential: &report.credential,
            }),
            None if checks.is_empty() => PasskeyEvidence::Unchecked,
            None => PasskeyEvidence::NoMatch,
        }
    }
}

enum PasskeyEvidence<'a> {
    Opened(OpeningPasskey<'a>),
    NoMatch,
    Unchecked,
}

impl ProviderKeyringChoices<'_> {
    /// Group in listing order, with vaultless keyrings after those filing vaults.
    #[must_use]
    pub fn choices(self) -> Vec<ProviderKeyringChoice> {
        let mut groups: Vec<FiledVaults> = Vec::new();
        for summary in self.vaults {
            let vault = self.named_vault(summary);
            match groups
                .iter_mut()
                .find(|group| group.keyring.keyring_id == summary.keyring.keyring_id)
            {
                Some(group) => group.vaults.push(vault),
                None => groups.push(FiledVaults {
                    keyring: self.named_keyring(&summary.keyring),
                    vaults: vec![vault],
                }),
            }
        }
        for listed in self.keyrings {
            match groups
                .iter()
                .find(|group| group.keyring.keyring_id == listed.keyring.keyring_id)
            {
                Some(_) => {}
                None => groups.push(FiledVaults {
                    keyring: self.named_keyring(&listed.keyring),
                    vaults: Vec::new(),
                }),
            }
        }
        groups
            .into_iter()
            .map(|group| group.resolve(&self))
            .collect()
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
    fn keyring_details(&self, choice: &FiledVaults) -> ProviderKeyringDetails {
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

struct OpeningPasskey<'a> {
    credential: &'a CheckedCredential,
}

impl From<OpeningPasskey<'_>> for KeyringStanding {
    fn from(opening: OpeningPasskey<'_>) -> Self {
        let fingerprint = &opening.credential.fingerprint;
        let passkey = fingerprint
            .strip_prefix("passkey_")
            .unwrap_or(fingerprint)
            .chars()
            .take(8)
            .collect();
        Self::OpenedByPasskey { passkey }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        KeyringId, KeyringWords, ProviderKeyringDevices, ProviderKeyringVault, ProviderVaultTime,
        StoreId, VaultCheck, VaultCheckOutcome,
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
                    name: ProviderVaultName::from("Personal"),
                    outcome: KeyringCheckOutcome::Opens,
                    devices: ProviderKeyringDevices::Listed {
                        creator: crate::ProviderKeyringDevice {
                            app_id: crate::AppKey::generate()?.app_id().clone(),
                            label: crate::MemberLabel::from("Creator".to_owned()),
                        },
                        creator_device: crate::CreatorDevice::Unavailable,
                        registrations: Vec::new(),
                        devices: Vec::new(),
                    },
                    vaults: vec![VaultCheck {
                        store_id: StoreId::parse(store)?,
                        short_id: store.to_owned(),
                        outcome: VaultCheckOutcome::Opens {
                            name: ProviderVaultName::from("Family"),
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
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let other = Fixture::keyring(OTHER, ProviderKeyringLog::Absent)?;
        let empty = Fixture::keyring(
            "idn_emptyabcdef",
            Fixture::log_with(ProviderKeyringJoin::NotAsked),
        )?;
        let vaults = [
            Fixture::vault(OTHER_VAULT, &other, ProviderVaultAccess::Locked)?,
            Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?,
            Fixture::vault(SECOND_VAULT, &other, ProviderVaultAccess::Locked)?,
        ];
        let keyrings = [&empty, &other].map(|keyring| ProviderListedKeyring {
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
        let [first, second, vaultless] = choices.as_slice() else {
            anyhow::bail!("two filing keyrings and one vaultless keyring are listed");
        };
        assert_eq!(first.keyring.keyring_id, other.keyring_id);
        assert_eq!(first.vaults.len(), 2);
        assert_eq!(second.keyring.keyring_id, mine.keyring_id);
        assert_eq!(second.vaults.len(), 1);
        assert_eq!(vaultless.keyring.keyring_id, empty.keyring_id);
        assert!(vaultless.vaults.is_empty());
        // Nothing here opens it yet, so it can be asked to join.
        assert_eq!(vaultless.setup, KeyringSetup::RequestToJoin);
        assert_eq!(vaultless.recovery, KeyringRecoveryOffer::NotOffered);
        Ok(())
    }

    const MINE: &str = "idn_mineabcdefg";
    const OTHER: &str = "idn_otherabcdef";
    const MY_VAULT: &str = "store_mineabcdefg";
    const OTHER_VAULT: &str = "store_otherabcdeg";
    const SECOND_VAULT: &str = "store_secondabcdg";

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
        assert_eq!(
            choice.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::AddToBrowser
            }
        );
        assert_eq!(choice.passkey_check, KeyringPasskeyCheck::Unavailable);
        assert_eq!(choice.keyring.name, ProviderVaultName::from("Personal"));
        assert_eq!(choice.details.devices, ProviderKeyringDevices::Unavailable);
        let [vault] = choice.details.vaults.as_slice() else {
            anyhow::bail!("one observed namespace supplies one vault link");
        };
        assert_eq!(vault.name, ProviderVaultName::from("Family"));
        assert_eq!(
            Fixture::first_vault_name(choice),
            Some(&ProviderVaultName::from("Family"))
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
        assert_eq!(
            checked.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::AddToBrowser
            }
        );
        assert!(matches!(
            checked.details.devices,
            ProviderKeyringDevices::Listed { .. }
        ));
        let [named, unavailable] = checked.details.vaults.as_slice() else {
            anyhow::bail!("only the two registered vaults are linked");
        };
        assert_eq!(named.store_id, StoreId::parse(OTHER_VAULT)?);
        assert_eq!(named.name, ProviderVaultName::from("Family"));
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
            Fixture::at(&choices, 0)?.recovery,
            KeyringRecoveryOffer::NotOffered
        );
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
            assert_eq!(choice.setup, KeyringSetup::Waiting);
            assert_eq!(choice.recovery, KeyringRecoveryOffer::NotOffered);
            assert!(choice.decisions.is_empty());
        }
        Ok(())
    }

    #[test]
    fn a_denied_join_request_can_be_asked_again() -> anyhow::Result<()> {
        let choice =
            Fixture::only_choice(ProviderKeyringJoin::Denied, KeyringSession::KeyringInUse)?;
        let fresh = Fixture::only_choice(ProviderKeyringJoin::Denied, KeyringSession::NoKeyring)?;
        assert_eq!(fresh.setup, KeyringSetup::RequestToJoin);
        assert_eq!(choice.standing, KeyringStanding::JoinDenied);
        assert_eq!(choice.setup, KeyringSetup::RequestToJoin);
        assert_eq!(choice.decisions, vec![KeyringDecision::AskToJoin]);

        // An existing session does not hide passphrase recovery after denial.
        let mut keyring = choice.keyring;
        let ProviderKeyringLog::Read {
            recovery_passphrases,
            ..
        } = &mut keyring.log
        else {
            anyhow::bail!("a denial requires a listed keyring");
        };
        *recovery_passphrases = 1.into();
        let choices = ProviderKeyringChoices {
            vaults: &[],
            keyrings: &[ProviderListedKeyring {
                keyring,
                details: choice.details,
            }],
            checks: &[],
            session: KeyringSession::KeyringInUse,
        }
        .choices();
        let denied = Fixture::at(&choices, 0)?;
        assert_eq!(denied.standing, KeyringStanding::JoinDenied);
        assert_eq!(denied.setup, KeyringSetup::RequestToJoin);
        assert_eq!(denied.recovery, KeyringRecoveryOffer::Offered);
        assert_eq!(
            denied.decisions,
            [
                KeyringDecision::RecoverWithPassphrase,
                KeyringDecision::AskToJoin
            ]
        );
        Ok(())
    }

    #[test]
    fn an_approved_join_request_offers_finishing_the_join() -> anyhow::Result<()> {
        for session in [KeyringSession::NoKeyring, KeyringSession::KeyringInUse] {
            let choice = Fixture::only_choice(ProviderKeyringJoin::Approved, session)?;
            assert_eq!(choice.standing, KeyringStanding::JoinApproved);
            assert_eq!(
                choice.setup,
                KeyringSetup::Continue {
                    decision: KeyringDecision::FinishJoining
                }
            );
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
    fn the_keyring_this_browsers_key_belongs_to_is_in_use_when_one_is() -> anyhow::Result<()> {
        let mine = Fixture::keyring(MINE, ProviderKeyringLog::Absent)?;
        let vaults = [Fixture::vault(MY_VAULT, &mine, ProviderVaultAccess::Syncs)?];
        let listing = ProviderKeyringChoices {
            vaults: &vaults,
            keyrings: &[],
            checks: &[],
            session: KeyringSession::NoKeyring,
        };
        let fresh = listing.choices();
        let [opening] = fresh.as_slice() else {
            anyhow::bail!("only one vault is filed");
        };
        assert_eq!(opening.standing, KeyringStanding::ThisBrowser);
        assert!(opening.decisions.is_empty());
        assert_eq!(
            opening.setup,
            KeyringSetup::Continue {
                decision: KeyringDecision::FinishJoining
            }
        );
        let active = ProviderKeyringChoices {
            session: KeyringSession::KeyringInUse,
            ..listing
        }
        .choices();
        let [held] = active.as_slice() else {
            anyhow::bail!("only one vault is filed");
        };
        assert_eq!(held.standing, KeyringStanding::ThisBrowser);
        assert!(held.decisions.is_empty());
        assert_eq!(held.setup, KeyringSetup::InUse);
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
