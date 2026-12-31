//! What a sync provider already holds, summarized without decrypting it.
//!
//! A provider keeps one Nook root per account. Inside it, the keyring log
//! and every vault live in their own namespace subdirectory, so the events
//! of different vaults never share a folder and vaults coexist safely. A
//! listing summarizes each vault namespace from transport metadata alone:
//! when its files were created, how many event files it holds, and a short
//! id. It then relates each vault to the keyring on this device. Vault names
//! travel only encrypted under each vault's key, so a listed vault shows its
//! name only when this browser already keeps it for a vault it holds.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::cmp::Ordering;

use crate::errors::{ValidationError, ValidationResult};
use crate::provider_vault_access::{
    MissingVaultInspection, ProviderVaultAccess, ProviderVaultKeyholding,
};
use crate::{
    KeyringId, KeyringPublicName, KeyringWords, ListedKeyringLog, ProviderKeyringLog,
    ProviderListedKeyring, StoreId,
};
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use tsify::Tsify;

/// The fixed name of the one app-owned root each provider account holds.
pub const NOOK_PROVIDER_ROOT_NAME: &str = nook_event_log::PROVIDER_ROOT_DIR;

/// Characters of a store token shown as a vault's short id.
const SHORT_ID_LENGTH: usize = 8;
const NANOS_PER_MILLI: i128 = 1_000_000;

/// A moment a provider reported for a listed file: milliseconds since the
/// Unix epoch, in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct ProviderInstant(i64);

impl ProviderInstant {
    /// Parse an RFC 3339 timestamp such as Drive's `createdTime`
    /// (`2024-05-01T12:30:00.123Z`). Offsets other than `Z` are applied.
    pub fn parse_rfc3339(raw: &str) -> ValidationResult<Self> {
        let parsed = time::OffsetDateTime::parse(raw.trim(), &Rfc3339)
            .map_err(|_| ValidationError::IsoTimestampInvalid)?;
        i64::try_from(parsed.unix_timestamp_nanos() / NANOS_PER_MILLI)
            .map(Self)
            .map_err(|_| ValidationError::IsoTimestampInvalid)
    }
}

/// When a provider says a listed item was created. Transports whose
/// listings carry no cheap timestamps report nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderVaultTime {
    Unreported,
    Reported {
        #[tsify(type = "number")]
        at: ProviderInstant,
    },
}

/// How many event files a vault namespace holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderEventCount(u32);

impl ProviderEventCount {
    fn of(len: usize) -> Self {
        Self(u32::try_from(len).unwrap_or(u32::MAX))
    }
}

/// What a transport listed for one vault namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderVaultObservation {
    pub store_id: StoreId,
    /// The keyring whose folder files the vault.
    pub keyring: KeyringId,
    /// When the namespace subdirectory was created, where reported.
    pub namespace_created: ProviderVaultTime,
    /// One entry per event file in the namespace.
    pub events: Vec<ProviderVaultTime>,
}

/// A vault's name as this browser already keeps it, for a vault it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownVaultName {
    pub store_id: StoreId,
    pub name: String,
}

/// What a listed vault is called. Its name is encrypted under the vault's
/// own key, so only a vault this browser holds, or one its keyring granted
/// it the key to, can be named here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderVaultName {
    /// This browser does not know the name; the short id tells it apart.
    Unknown,
    Named {
        name: String,
    },
}

impl From<&str> for ProviderVaultName {
    /// A decrypted or kept name; a blank one is none.
    fn from(name: &str) -> Self {
        match name.trim() {
            "" => Self::Unknown,
            name => Self::Named {
                name: name.to_owned(),
            },
        }
    }
}

impl ProviderVaultName {
    pub(crate) fn of(store_id: &StoreId, names: &[KnownVaultName]) -> Self {
        names
            .iter()
            .find(|known| &known.store_id == store_id)
            .map_or(Self::Unknown, |known| Self::from(known.name.as_str()))
    }
}

/// A keyring's label as this browser keeps it, for a keyring it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownKeyringName {
    pub keyring_id: KeyringId,
    pub name: String,
}

/// The names this browser keeps for the vaults and keyrings it holds.
#[derive(Clone, Copy, Debug)]
pub struct BrowserNames<'a> {
    pub vaults: &'a [KnownVaultName],
    pub keyrings: &'a [KnownKeyringName],
}

impl BrowserNames<'_> {
    /// A browser that holds no vault and no keyring.
    pub const NONE: BrowserNames<'static> = BrowserNames {
        vaults: &[],
        keyrings: &[],
    };
}

/// What a listing knows about the keyrings that file its vaults.
#[derive(Clone, Copy, Debug)]
struct KnownKeyring<'a> {
    names: &'a [KnownKeyringName],
    logs: &'a [ListedKeyringLog],
}

/// A keyring the provider holds: one whose folder files a listed vault (the
/// vault came from it, whichever keyrings share the vault since), or whose
/// control log the provider keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct FilingKeyring {
    #[tsify(type = "string")]
    pub keyring_id: KeyringId,
    /// The first characters of the keyring token, to tell keyrings apart.
    pub short_id: String,
    /// Its label when a keyring on this browser is that keyring.
    pub name: ProviderVaultName,
    /// Three words derived from its id, the same ones its keyring card shows.
    pub words: KeyringWords,
    /// What its public control log on the provider tells.
    pub log: ProviderKeyringLog,
}

impl FilingKeyring {
    fn of(keyring_id: KeyringId, known: KnownKeyring<'_>) -> Self {
        let raw = keyring_id.as_str();
        let short_id = raw
            .strip_prefix("idn_")
            .unwrap_or(raw)
            .chars()
            .take(SHORT_ID_LENGTH)
            .collect();
        let listed = known
            .logs
            .iter()
            .find(|listed| listed.keyring_id == keyring_id);
        let name = match listed.map(|listed| &listed.public_name) {
            Some(KeyringPublicName::Published(name)) => ProviderVaultName::from(name.as_str()),
            Some(KeyringPublicName::Unpublished) | None => known
                .names
                .iter()
                .find(|known| known.keyring_id == keyring_id)
                .map_or(ProviderVaultName::Unknown, |known| {
                    ProviderVaultName::from(known.name.as_str())
                }),
        };
        Self {
            words: KeyringWords::of(&keyring_id),
            log: listed.map_or(ProviderKeyringLog::Absent, |listed| listed.log),
            keyring_id,
            short_id,
            name,
        }
    }
}

/// One vault a provider holds, as far as its listing tells without
/// decryption.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ProviderVaultSummary {
    pub store_id: StoreId,
    /// The first characters of the store token, to tell vaults apart.
    pub short_id: String,
    /// What this browser calls it.
    pub name: ProviderVaultName,
    /// The keyring whose folder files it.
    pub keyring: FilingKeyring,
    pub created: ProviderVaultTime,
    pub last_activity: ProviderVaultTime,
    #[tsify(type = "number")]
    pub event_count: ProviderEventCount,
    /// How this device can open it.
    pub access: ProviderVaultAccess,
}

/// Listing order is independent of the labels on other keyrings.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ListingRank {
    Syncs,
    Granted,
    OtherKeyringHere,
    Unchecked,
    Requested,
    Locked,
}

impl From<&ProviderVaultAccess> for ListingRank {
    fn from(access: &ProviderVaultAccess) -> Self {
        match access {
            ProviderVaultAccess::Syncs => Self::Syncs,
            ProviderVaultAccess::Granted => Self::Granted,
            ProviderVaultAccess::OtherKeyringHere { .. } => Self::OtherKeyringHere,
            ProviderVaultAccess::Unchecked => Self::Unchecked,
            ProviderVaultAccess::Requested => Self::Requested,
            ProviderVaultAccess::Locked => Self::Locked,
        }
    }
}

impl ProviderVaultSummary {
    pub(crate) fn short_id(store_id: &StoreId) -> String {
        let raw = store_id.as_str();
        raw.strip_prefix("store_")
            .unwrap_or(raw)
            .chars()
            .take(SHORT_ID_LENGTH)
            .collect()
    }

    fn summarize(
        observation: ProviderVaultObservation,
        keys: &ProviderVaultKeyholding<'_>,
        names: BrowserNames<'_>,
        keyring_logs: &[ListedKeyringLog],
    ) -> Result<Self, MissingVaultInspection> {
        let ProviderVaultObservation {
            store_id,
            keyring,
            namespace_created,
            events,
        } = observation;
        let access = keys.access(&store_id)?;
        let created = events
            .iter()
            .copied()
            .chain([namespace_created])
            .filter(|time| matches!(time, ProviderVaultTime::Reported { .. }))
            .min()
            .unwrap_or(ProviderVaultTime::Unreported);
        let last_activity = match events.iter().copied().max() {
            Some(time @ ProviderVaultTime::Reported { .. }) => time,
            Some(ProviderVaultTime::Unreported) | None => namespace_created,
        };
        Ok(Self {
            short_id: Self::short_id(&store_id),
            name: ProviderVaultName::of(&store_id, names.vaults),
            keyring: FilingKeyring::of(
                keyring,
                KnownKeyring {
                    names: names.keyrings,
                    logs: keyring_logs,
                },
            ),
            store_id,
            created,
            last_activity,
            event_count: ProviderEventCount::of(events.len()),
            access,
        })
    }

    /// The vaults that sync first, then by access, then the most recently active.
    fn listing_order(&self, other: &Self) -> Ordering {
        ListingRank::from(&self.access)
            .cmp(&ListingRank::from(&other.access))
            .then_with(|| other.last_activity.cmp(&self.last_activity))
            .then_with(|| self.store_id.cmp(&other.store_id))
    }
}

/// The vaults a provider holds and how this device can open them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ProviderVaultListing {
    pub vaults: Vec<ProviderVaultSummary>,
    /// Every keyring whose control log the provider holds, in the order
    /// the logs were listed, each with what its log tells.
    pub keyrings: Vec<ProviderListedKeyring>,
}

/// The transport's observations and the keys this device holds.
pub struct ProviderVaultListingRequest<'a> {
    pub observations: Vec<ProviderVaultObservation>,
    pub keys: ProviderVaultKeyholding<'a>,
    /// The names this browser keeps for the vaults and keyrings it holds.
    pub names: BrowserNames<'a>,
    /// The public control logs of the listed keyrings, where read.
    pub keyring_logs: &'a [ListedKeyringLog],
}

impl ProviderVaultListingRequest<'_> {
    /// Summarize every listed vault and decide how this device can open it.
    pub fn listing(self) -> Result<ProviderVaultListing, MissingVaultInspection> {
        let Self {
            observations,
            keys,
            names,
            keyring_logs,
        } = self;
        let mut vaults = observations
            .into_iter()
            .map(|observation| {
                ProviderVaultSummary::summarize(observation, &keys, names, keyring_logs)
            })
            .collect::<Result<Vec<_>, _>>()?;
        vaults.sort_by(ProviderVaultSummary::listing_order);
        let keyrings = keyring_logs
            .iter()
            .map(|listed| ProviderListedKeyring {
                keyring: FilingKeyring::of(
                    listed.keyring_id.clone(),
                    KnownKeyring {
                        names: names.keyrings,
                        logs: keyring_logs,
                    },
                ),
                details: listed.details.named(names.vaults),
            })
            .collect();
        Ok(ProviderVaultListing { vaults, keyrings })
    }
}

/// What recovering from a sync provider finds there. A provider keeps
/// keyrings, not vaults: every keyring whose control log it holds is listed,
/// one that owns a single vault or none at all too, and its vaults come with
/// it. A provider whose folder holds no keyring's log offers nothing to
/// recover.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderKeyringDiscovery {
    /// The provider keeps no keyring.
    Empty,
    /// The provider's keyrings, one card each, with the vaults filed under
    /// them for each card's vault count.
    Listed {
        vaults: Vec<ProviderVaultSummary>,
        keyrings: Vec<ProviderListedKeyring>,
    },
}

impl From<ProviderVaultListing> for ProviderKeyringDiscovery {
    /// The keyrings this listing offers to recover, or none.
    fn from(listing: ProviderVaultListing) -> Self {
        let ProviderVaultListing { vaults, keyrings } = listing;
        if keyrings.is_empty() {
            ProviderKeyringDiscovery::Empty
        } else {
            ProviderKeyringDiscovery::Listed { vaults, keyrings }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InspectedVaults, ProviderVaultStanding};
    use crate::{
        ProviderKeyringDetails, ProviderKeyringDevices, ProviderKeyringJoin, ProviderKeyringVault,
        ProviderLogCount, ProviderSiteHint,
    };
    use std::{collections::BTreeMap, slice};

    fn at(raw: &str) -> anyhow::Result<ProviderVaultTime> {
        Ok(ProviderVaultTime::Reported {
            at: ProviderInstant::parse_rfc3339(raw)?,
        })
    }

    fn store(token: &str) -> anyhow::Result<StoreId> {
        Ok(StoreId::parse(token)?)
    }

    /// The keyring whose folder files every listed test vault.
    fn filer() -> anyhow::Result<KeyringId> {
        Ok(KeyringId::parse("idn_filerfilerf")?)
    }

    #[test]
    fn rfc3339_timestamps_become_epoch_milliseconds() -> anyhow::Result<()> {
        assert_eq!(
            ProviderInstant::parse_rfc3339("1970-01-01T00:00:00Z")?,
            ProviderInstant(0)
        );
        assert_eq!(
            ProviderInstant::parse_rfc3339("2024-05-01T12:30:00.123Z")?,
            ProviderInstant(1_714_566_600_123)
        );
        assert_eq!(
            ProviderInstant::parse_rfc3339("2024-05-01T14:30:00.5+02:00")?,
            ProviderInstant(1_714_566_600_500)
        );
        assert_eq!(
            ProviderInstant::parse_rfc3339("2024-02-29T00:00:00-01:30")?,
            ProviderInstant::parse_rfc3339("2024-02-29T01:30:00Z")?
        );
        assert_eq!(
            ProviderInstant::parse_rfc3339("1969-12-31T23:59:59Z")?,
            ProviderInstant(-1_000)
        );
        Ok(())
    }

    #[test]
    fn malformed_timestamps_are_rejected() {
        for raw in [
            "",
            "2024-05-01",
            "2024-13-01T00:00:00Z",
            "2023-02-29T00:00:00Z",
            "2024-05-01T24:00:00Z",
            "2024-05-01T12:30:00.1aZ",
            "2024-05-01T12:30:00+2:00",
            "24-05-01T12:30:00Z",
        ] {
            assert_eq!(
                ProviderInstant::parse_rfc3339(raw),
                Err(ValidationError::IsoTimestampInvalid),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_vault_summary_spans_its_listed_files() -> anyhow::Result<()> {
        let store_id = store("store_SMypl8K0w9Y")?;
        let listing = ProviderVaultListingRequest {
            observations: vec![ProviderVaultObservation {
                store_id: store_id.clone(),
                keyring: filer()?,
                namespace_created: at("2024-01-02T00:00:00Z")?,
                events: vec![
                    at("2024-03-01T00:00:00Z")?,
                    at("2024-01-01T00:00:00Z")?,
                    ProviderVaultTime::Unreported,
                ],
            }],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames::NONE,
            keyring_logs: &[],
        }
        .listing()?;
        assert_eq!(
            listing.vaults,
            [ProviderVaultSummary {
                store_id,
                short_id: "SMypl8K0".to_owned(),
                name: ProviderVaultName::Unknown,
                keyring: FilingKeyring {
                    keyring_id: filer()?,
                    short_id: "filerfil".to_owned(),
                    name: ProviderVaultName::Unknown,
                    words: KeyringWords::of(&filer()?),
                    log: ProviderKeyringLog::Absent,
                },
                created: at("2024-01-01T00:00:00Z")?,
                last_activity: at("2024-03-01T00:00:00Z")?,
                event_count: ProviderEventCount(3),
                access: ProviderVaultAccess::Unchecked,
            }]
        );
        Ok(())
    }

    #[test]
    fn transports_without_timestamps_report_only_counts() -> anyhow::Result<()> {
        let listing = ProviderVaultListingRequest {
            observations: vec![ProviderVaultObservation {
                store_id: store("store_abcdefghijk")?,
                keyring: filer()?,
                namespace_created: ProviderVaultTime::Unreported,
                events: vec![ProviderVaultTime::Unreported; 2],
            }],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames::NONE,
            keyring_logs: &[],
        }
        .listing()?;
        let [vault] = listing.vaults.as_slice() else {
            anyhow::bail!("one vault is listed");
        };
        assert_eq!(vault.created, ProviderVaultTime::Unreported);
        assert_eq!(vault.last_activity, ProviderVaultTime::Unreported);
        assert_eq!(vault.event_count, ProviderEventCount(2));
        Ok(())
    }

    #[test]
    fn an_empty_namespace_reports_when_it_was_created() -> anyhow::Result<()> {
        let listing = ProviderVaultListingRequest {
            observations: vec![ProviderVaultObservation {
                store_id: store("store_abcdefghijk")?,
                keyring: filer()?,
                namespace_created: at("2024-01-02T00:00:00Z")?,
                events: vec![],
            }],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames::NONE,
            keyring_logs: &[],
        }
        .listing()?;
        let [vault] = listing.vaults.as_slice() else {
            anyhow::bail!("one vault is listed");
        };
        assert_eq!(vault.created, at("2024-01-02T00:00:00Z")?);
        assert_eq!(vault.last_activity, at("2024-01-02T00:00:00Z")?);
        assert_eq!(vault.event_count, ProviderEventCount(0));
        Ok(())
    }

    #[test]
    fn syncing_vaults_come_first_then_openable_then_locked_most_recent_first() -> anyhow::Result<()>
    {
        let own = store("store_ownvault001")?;
        let granted = store("store_grantedvlt1")?;
        let older = store("store_oldvault001")?;
        let newer = store("store_newvault001")?;
        let mut standings = BTreeMap::new();
        standings.insert(granted.clone(), ProviderVaultStanding::Granted);
        standings.insert(older.clone(), ProviderVaultStanding::Stranger);
        standings.insert(newer.clone(), ProviderVaultStanding::Stranger);
        let observation = |store_id: &StoreId, time: &str| -> anyhow::Result<_> {
            Ok(ProviderVaultObservation {
                store_id: store_id.clone(),
                keyring: filer()?,
                namespace_created: ProviderVaultTime::Unreported,
                events: vec![at(time)?],
            })
        };
        let listing = ProviderVaultListingRequest {
            observations: vec![
                observation(&older, "2023-01-01T00:00:00Z")?,
                observation(&newer, "2025-01-01T00:00:00Z")?,
                observation(&granted, "2019-01-01T00:00:00Z")?,
                observation(&own, "2020-01-01T00:00:00Z")?,
            ],
            keys: ProviderVaultKeyholding {
                keyring_vaults: slice::from_ref(&own),
                inspected: InspectedVaults::Checked(standings),
                ..ProviderVaultKeyholding::NONE
            },
            names: BrowserNames::NONE,
            keyring_logs: &[],
        }
        .listing()?;
        let ranked = listing
            .vaults
            .iter()
            .map(|vault| (vault.store_id.clone(), vault.access.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            ranked,
            [
                (own, ProviderVaultAccess::Syncs),
                (granted, ProviderVaultAccess::Granted),
                (newer, ProviderVaultAccess::Locked),
                (older, ProviderVaultAccess::Locked),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_vault_this_browser_keeps_a_name_for_is_listed_by_it() -> anyhow::Result<()> {
        let own = store("store_ownvault001")?;
        let other = store("store_othervault1")?;
        let blank = store("store_blankname01")?;
        let names = [
            KnownVaultName {
                store_id: own.clone(),
                name: "  Family  ".to_owned(),
            },
            KnownVaultName {
                store_id: blank.clone(),
                name: "   ".to_owned(),
            },
        ];
        let keyring = filer()?;
        let observation = |store_id: &StoreId| ProviderVaultObservation {
            store_id: store_id.clone(),
            keyring: keyring.clone(),
            namespace_created: ProviderVaultTime::Unreported,
            events: vec![],
        };
        let listing = ProviderVaultListingRequest {
            observations: vec![observation(&own), observation(&other), observation(&blank)],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames {
                vaults: &names,
                keyrings: &[],
            },
            keyring_logs: &[],
        }
        .listing()?;
        let name_of = |store_id: &StoreId| {
            listing
                .vaults
                .iter()
                .find(|vault| &vault.store_id == store_id)
                .map(|vault| vault.name.clone())
        };
        assert_eq!(
            name_of(&own),
            Some(ProviderVaultName::Named {
                name: "Family".to_owned()
            })
        );
        // Another keyring's vault keeps its name sealed; a blank name is none.
        assert_eq!(name_of(&other), Some(ProviderVaultName::Unknown));
        assert_eq!(name_of(&blank), Some(ProviderVaultName::Unknown));
        Ok(())
    }

    #[test]
    fn each_vault_names_the_keyring_whose_folder_files_it() -> anyhow::Result<()> {
        let mine = KeyringId::parse("idn_personalide")?;
        let theirs = KeyringId::parse("idn_strangerabc")?;
        let keyrings = [KnownKeyringName {
            keyring_id: mine.clone(),
            name: " Personal ".to_owned(),
        }];
        // Only the stranger's control log was read from the provider.
        let theirs_facts = ProviderKeyringLog::Read {
            devices: ProviderLogCount::from(2),
            newest_device: at("2026-10-27T17:28:00Z")?,
            vaults: ProviderLogCount::from(1),
            recovery_passphrases: ProviderLogCount::from(0),
            this_browser: false,
            join: ProviderKeyringJoin::NotAsked,
        };
        let theirs_log = [ListedKeyringLog {
            request_events: Vec::new(),
            public_name: KeyringPublicName::Unpublished,
            keyring_id: theirs.clone(),
            log: theirs_facts,
            details: ProviderKeyringDetails {
                devices: ProviderKeyringDevices::Locked,
                vaults: vec![ProviderKeyringVault {
                    store_id: store("store_othervault1")?,
                    name: ProviderVaultName::Unknown,
                    site: ProviderSiteHint::Unrecorded,
                }],
                ..ProviderKeyringDetails::default()
            },
        }];
        let observation = |keyring: &KeyringId, token: &str| -> anyhow::Result<_> {
            Ok(ProviderVaultObservation {
                store_id: store(token)?,
                keyring: keyring.clone(),
                namespace_created: ProviderVaultTime::Unreported,
                events: vec![],
            })
        };
        let listing = ProviderVaultListingRequest {
            observations: vec![
                observation(&mine, "store_ownvault001")?,
                observation(&theirs, "store_othervault1")?,
            ],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames {
                vaults: &[],
                keyrings: &keyrings,
            },
            keyring_logs: &theirs_log,
        }
        .listing()?;
        let keyring_of = |token: &str| {
            listing
                .vaults
                .iter()
                .find(|vault| vault.store_id.as_str() == token)
                .map(|vault| vault.keyring.clone())
        };
        assert_eq!(
            keyring_of("store_ownvault001"),
            Some(FilingKeyring {
                words: KeyringWords::of(&mine),
                log: ProviderKeyringLog::Absent,
                keyring_id: mine,
                short_id: "personal".to_owned(),
                name: ProviderVaultName::Named {
                    name: "Personal".to_owned()
                },
            })
        );
        // A keyring this browser does not hold is told apart by its id.
        let stranger = FilingKeyring {
            words: KeyringWords::of(&theirs),
            log: theirs_facts,
            keyring_id: theirs,
            short_id: "stranger".to_owned(),
            name: ProviderVaultName::Unknown,
        };
        assert_eq!(keyring_of("store_othervault1"), Some(stranger.clone()));
        // The listing names every keyring whose log was read, with its
        // log's vault count, whether or not one of its vaults is listed.
        let [entry] = listing.keyrings.as_slice() else {
            anyhow::bail!("only the stranger has a control log");
        };
        let [vault] = entry.details.vaults.as_slice() else {
            anyhow::bail!("the stranger registered a single vault");
        };
        assert_eq!(entry.keyring, stranger);
        assert_eq!(vault.store_id, store("store_othervault1")?);
        Ok(())
    }

    #[test]
    fn listings_cross_the_web_boundary_as_tagged_values() -> anyhow::Result<()> {
        let json = serde_json::to_value(ProviderVaultListing {
            vaults: vec![ProviderVaultSummary {
                store_id: store("store_abcdefghijk")?,
                short_id: "abcdefgh".to_owned(),
                name: ProviderVaultName::Named {
                    name: "Family".to_owned(),
                },
                keyring: FilingKeyring {
                    keyring_id: filer()?,
                    short_id: "filerfil".to_owned(),
                    name: ProviderVaultName::Named {
                        name: "Personal".to_owned(),
                    },
                    words: KeyringWords::of(&filer()?),
                    log: ProviderKeyringLog::Read {
                        devices: ProviderLogCount::from(2),
                        newest_device: ProviderVaultTime::Reported {
                            at: ProviderInstant(7),
                        },
                        vaults: ProviderLogCount::from(3),
                        recovery_passphrases: ProviderLogCount::from(0),
                        this_browser: false,
                        join: ProviderKeyringJoin::NotAsked,
                    },
                },
                created: ProviderVaultTime::Unreported,
                last_activity: ProviderVaultTime::Reported {
                    at: ProviderInstant(5),
                },
                event_count: ProviderEventCount(1),
                access: ProviderVaultAccess::Syncs,
            }],
            keyrings: Vec::new(),
        })?;
        assert_eq!(
            json,
            serde_json::json!({
                "vaults": [{
                    "storeId": "store_abcdefghijk",
                    "shortId": "abcdefgh",
                    "name": { "state": "named", "name": "Family" },
                    "keyring": {
                        "keyringId": "idn_filerfilerf",
                        "shortId": "filerfil",
                        "name": { "state": "named", "name": "Personal" },
                        "words": KeyringWords::of(&filer()?).words(),
                        "log": {
                            "state": "read",
                            "devices": 2,
                            "newestDevice": { "state": "reported", "at": 7 },
                            "vaults": 3,
                            "recoveryPassphrases": 0,
                            "thisBrowser": false,
                            "join": "notAsked",
                        },
                    },
                    "created": { "state": "unreported" },
                    "lastActivity": { "state": "reported", "at": 5 },
                    "eventCount": 1,
                    "access": { "state": "syncs" },
                }],
                "keyrings": [],
            })
        );
        Ok(())
    }

    /// A keyring's control log as a provider lists it, owning `vaults`.
    fn keyring_log(keyring_id: &KeyringId, vaults: &[StoreId]) -> anyhow::Result<ListedKeyringLog> {
        Ok(ListedKeyringLog {
            request_events: Vec::new(),
            public_name: KeyringPublicName::Unpublished,
            keyring_id: keyring_id.clone(),
            details: ProviderKeyringDetails {
                devices: ProviderKeyringDevices::Locked,
                vaults: vaults
                    .iter()
                    .map(|store_id| ProviderKeyringVault {
                        store_id: store_id.clone(),
                        name: ProviderVaultName::Unknown,
                        site: ProviderSiteHint::Unrecorded,
                    })
                    .collect(),
                ..ProviderKeyringDetails::default()
            },
            log: ProviderKeyringLog::Read {
                devices: ProviderLogCount::from(1),
                newest_device: ProviderVaultTime::Unreported,
                vaults: ProviderLogCount::from(u32::try_from(vaults.len())?),
                recovery_passphrases: ProviderLogCount::from(0),
                this_browser: false,
                join: ProviderKeyringJoin::NotAsked,
            },
        })
    }

    fn filed_vault(token: &str) -> anyhow::Result<ProviderVaultObservation> {
        Ok(ProviderVaultObservation {
            store_id: store(token)?,
            keyring: filer()?,
            namespace_created: ProviderVaultTime::Unreported,
            events: vec![ProviderVaultTime::Unreported],
        })
    }

    #[test]
    fn a_provider_holding_one_vault_lists_its_keyring() -> anyhow::Result<()> {
        let logs = [keyring_log(&filer()?, &[store("store_onlyvault01")?])?];
        let discovery = ProviderKeyringDiscovery::from(
            ProviderVaultListingRequest {
                observations: vec![filed_vault("store_onlyvault01")?],
                keys: ProviderVaultKeyholding::NONE,
                names: BrowserNames::NONE,
                keyring_logs: &logs,
            }
            .listing()?,
        );
        let ProviderKeyringDiscovery::Listed { vaults, keyrings } = discovery else {
            anyhow::bail!("one vault's keyring must be listed, not opened");
        };
        assert_eq!(
            keyrings
                .iter()
                .map(|keyring| keyring.keyring.keyring_id.clone())
                .collect::<Vec<_>>(),
            vec![filer()?]
        );
        assert_eq!(
            vaults
                .iter()
                .map(|vault| vault.keyring.keyring_id.clone())
                .collect::<Vec<_>>(),
            vec![filer()?]
        );
        Ok(())
    }

    #[test]
    fn linked_vaults_include_registered_namespaces_unavailable_here() -> anyhow::Result<()> {
        let visible = filed_vault("store_onlyvault01")?;
        let absent = store("store_localvault1")?;
        let logs = [keyring_log(
            &filer()?,
            &[visible.store_id.clone(), absent.clone()],
        )?];
        let names = [KnownVaultName {
            store_id: absent.clone(),
            name: " Local ".to_owned(),
        }];
        let listed = ProviderVaultListingRequest {
            observations: vec![visible],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames {
                vaults: &names,
                keyrings: &[],
            },
            keyring_logs: &logs,
        }
        .listing()?;
        assert_eq!(listed.vaults.len(), 1);
        let [entry] = listed.keyrings.as_slice() else {
            anyhow::bail!("the provider lists one keyring");
        };
        let [observed, unavailable] = entry.details.vaults.as_slice() else {
            anyhow::bail!("that keyring links two registered vaults");
        };
        assert_eq!(observed.name, ProviderVaultName::Unknown);
        assert_eq!(unavailable.store_id, absent);
        assert_eq!(unavailable.name, ProviderVaultName::from("Local"));
        Ok(())
    }

    #[test]
    fn a_keyring_that_owns_no_vault_is_listed() -> anyhow::Result<()> {
        let logs = [keyring_log(&filer()?, &[])?];
        let discovery = ProviderKeyringDiscovery::from(
            ProviderVaultListingRequest {
                observations: Vec::new(),
                keys: ProviderVaultKeyholding::NONE,
                names: BrowserNames::NONE,
                keyring_logs: &logs,
            }
            .listing()?,
        );
        let ProviderKeyringDiscovery::Listed { vaults, keyrings } = discovery else {
            anyhow::bail!("a keyring without vaults must be listed");
        };
        assert!(vaults.is_empty());
        assert_eq!(
            keyrings
                .iter()
                .map(|keyring| keyring.keyring.keyring_id.clone())
                .collect::<Vec<_>>(),
            vec![filer()?]
        );
        Ok(())
    }

    #[test]
    fn a_provider_without_a_keyring_lists_nothing() -> anyhow::Result<()> {
        let empty = ProviderKeyringDiscovery::from(
            ProviderVaultListingRequest {
                observations: Vec::new(),
                keys: ProviderVaultKeyholding::NONE,
                names: BrowserNames::NONE,
                keyring_logs: &[],
            }
            .listing()?,
        );
        assert_eq!(empty, ProviderKeyringDiscovery::Empty);
        // A vault folder without its keyring's log offers no way in.
        let unowned = ProviderKeyringDiscovery::from(
            ProviderVaultListingRequest {
                observations: vec![filed_vault("store_strayvault1")?],
                keys: ProviderVaultKeyholding::NONE,
                names: BrowserNames::NONE,
                keyring_logs: &[],
            }
            .listing()?,
        );
        assert_eq!(unowned, ProviderKeyringDiscovery::Empty);
        Ok(())
    }

    #[test]
    fn a_keyring_discovery_crosses_the_web_boundary_tagged() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::to_value(ProviderKeyringDiscovery::Empty)?,
            serde_json::json!({ "state": "empty" })
        );
        let listed = serde_json::to_value(ProviderKeyringDiscovery::Listed {
            vaults: Vec::new(),
            keyrings: Vec::new(),
        })?;
        assert_eq!(
            listed,
            serde_json::json!({ "state": "listed", "vaults": [], "keyrings": [] })
        );
        Ok(())
    }
}
