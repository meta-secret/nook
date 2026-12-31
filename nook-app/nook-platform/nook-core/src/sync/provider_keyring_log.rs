//! What a keyring's control log tells anyone who can read the provider
//! folder.
//!
//! A provider can already read the public keys and labels in the signed
//! control log. Discovery returns counts, registered vaults, and signed
//! site hints. A public app ID never authorizes disclosure of the roster.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::errors::VaultResult;
use crate::provider_keyring_details::VerifiedKeyring;
use crate::{
    AppId, EventStorageBytes, KeyringControlLog, KeyringId, KeyringJoinProgress, KeyringPublicName,
    KeyringSession, ProviderKeyringDetails, ProviderVaultTime,
};

/// How many devices or vaults a control log lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderLogCount(u32);

impl From<u32> for ProviderLogCount {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl ProviderLogCount {
    fn of(len: usize) -> Self {
        Self(u32::try_from(len).unwrap_or(u32::MAX))
    }
}

/// A keyring's public facts, as its control log on the provider tells them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderKeyringLog {
    /// The provider holds no control log for the keyring.
    Absent,
    #[serde(rename_all = "camelCase")]
    Read {
        /// Devices its members run on now: apps sharing one device count
        /// once, and revoked ones are not counted.
        #[tsify(type = "number")]
        devices: ProviderLogCount,
        /// When the most recently approved device joined.
        newest_device: ProviderVaultTime,
        /// Vaults the keyring keeps; removed ones are not counted.
        #[tsify(type = "number")]
        vaults: ProviderLogCount,
        /// Recovery passphrases on the keyring, any of which can add a new
        /// device; removed ones are not counted.
        #[tsify(type = "number")]
        recovery_passphrases: ProviderLogCount,
        /// This browser's own app key is one of its devices and this browser
        /// holds the keyring, so it and every vault it keeps open here.
        this_browser: bool,
        /// Where this browser's request to join the keyring stands.
        join: ProviderKeyringJoin,
    },
}

/// Where this browser's request to join a keyring stands in its log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKeyringJoin {
    /// This browser did not ask, or already holds the keyring.
    NotAsked,
    /// The available app key is absent from the active members of the signed log.
    DeviceKeyNotMember,
    /// This browser asked; no device of the keyring answered yet.
    Requested,
    /// A device of the keyring denied the request.
    Denied,
    /// A device approved it: the key is a member, and this browser has not
    /// added the keyring yet.
    Approved,
    /// The key is a member, but here it already holds the keyring in use,
    /// which has its own log or vaults: one key holds one keyring, so this
    /// one gets a new key here, protected by the same passkey, which that
    /// member key adds.
    KeyInUse,
}

/// Whether the keyring in use can still take another keyring's id, as
/// finishing an approved join does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingLocalKeyring {
    /// Nothing ties it to a keyring yet: a join a device approved finishes
    /// here.
    Fresh,
    /// It holds its own log or vaults: its key cannot take another keyring.
    InUse,
}

/// The app key of the keyring in use on this browser, and that keyring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingAppKey {
    pub app_id: AppId,
    /// The local keyring the key belongs to on this browser.
    pub keyring_id: KeyringId,
    /// Whether that keyring can still take another keyring's id.
    pub local: ListingLocalKeyring,
}

/// Pending applications refer only to live requests. Final decisions carry
/// the signed requests this replica can actually attest to, possibly none
/// for an already approved passkey. All other states lack applicant evidence.
enum ApplicantEvidence {
    Unchecked,
    HeldHere,
    Excluded,
    InUse,
    Pending(Vec<crate::EventId>),
    Denied(Vec<crate::EventId>),
    Approved(Vec<crate::EventId>),
}

impl From<&ApplicantEvidence> for ProviderKeyringJoin {
    fn from(evidence: &ApplicantEvidence) -> Self {
        match evidence {
            ApplicantEvidence::Unchecked | ApplicantEvidence::HeldHere => Self::NotAsked,
            ApplicantEvidence::Excluded => Self::DeviceKeyNotMember,
            ApplicantEvidence::InUse => Self::KeyInUse,
            ApplicantEvidence::Pending(_) => Self::Requested,
            ApplicantEvidence::Denied(_) => Self::Denied,
            ApplicantEvidence::Approved(_) => Self::Approved,
        }
    }
}

impl From<ApplicantEvidence> for Vec<crate::EventId> {
    fn from(evidence: ApplicantEvidence) -> Self {
        match evidence {
            ApplicantEvidence::Pending(ids)
            | ApplicantEvidence::Denied(ids)
            | ApplicantEvidence::Approved(ids) => ids,
            ApplicantEvidence::Unchecked
            | ApplicantEvidence::HeldHere
            | ApplicantEvidence::Excluded
            | ApplicantEvidence::InUse => Vec::new(),
        }
    }
}

/// What a listing relates every keyring's log and every vault to on this
/// browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingKeyring {
    /// No keyring is in use here, so no app key was checked.
    NoKeyringInUse,
    /// The keyring in use and this browser's app key under it.
    InUse(ListingAppKey),
}

impl ListingKeyring {
    fn applicant(&self, verified: &VerifiedKeyring<'_>) -> VaultResult<ApplicantEvidence> {
        let Self::InUse(key) = self else {
            return Ok(ApplicantEvidence::Unchecked);
        };
        let state = verified.state();
        Ok(match KeyringJoinProgress::of(state, &key.app_id) {
            KeyringJoinProgress::Approved if key.keyring_id == state.keyring_id => {
                ApplicantEvidence::HeldHere
            }
            KeyringJoinProgress::Approved => match key.local {
                ListingLocalKeyring::Fresh => {
                    ApplicantEvidence::Approved(verified.applicant_events(&key.app_id)?)
                }
                ListingLocalKeyring::InUse => ApplicantEvidence::InUse,
            },
            KeyringJoinProgress::Pending => ApplicantEvidence::Pending(
                state
                    .pending_joins
                    .iter()
                    .filter(|request| request.member.app_id == key.app_id)
                    .map(|request| request.request_event.clone())
                    .collect(),
            ),
            KeyringJoinProgress::Denied => {
                ApplicantEvidence::Denied(verified.applicant_events(&key.app_id)?)
            }
            KeyringJoinProgress::Revoked | KeyringJoinProgress::NotRequested => {
                ApplicantEvidence::Excluded
            }
        })
    }

    /// Whether a keyring is in use on this browser.
    #[must_use]
    pub fn session(&self) -> KeyringSession {
        match self {
            Self::NoKeyringInUse => KeyringSession::NoKeyring,
            Self::InUse(_) => KeyringSession::KeyringInUse,
        }
    }
}

/// One keyring's control log events, as a provider holds them.
#[derive(Clone, Debug)]
pub struct ProviderKeyringLogEvents {
    pub keyring_id: KeyringId,
    pub events: Vec<EventStorageBytes>,
}

/// One listed keyring with its public facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedKeyringLog {
    /// An approved membership can also be a founder's synced passkey.
    /// Reserve an applicant only when its signed request is in the log.
    pub request_events: Vec<crate::EventId>,
    pub keyring_id: KeyringId,
    pub log: ProviderKeyringLog,
    pub(crate) public_name: KeyringPublicName,
    pub(crate) details: ProviderKeyringDetails,
}

impl ListedKeyringLog {
    /// Only signed requests contained in this verified snapshot can be
    /// answered by its denial. An older replica cannot release a retry.
    pub fn applicant_events(
        log: &KeyringControlLog,
        app_id: &AppId,
    ) -> VaultResult<Vec<crate::EventId>> {
        Ok(log
            .ordered_applicable_events()?
            .into_iter()
            .filter(|(_, event)| {
                matches!(event.body.operations.as_slice(),
                [crate::KeyringControlOperation::MemberJoinRequested { member }]
                    if &member.app_id == app_id && event.is_self_signed_join_request())
            })
            .map(|(id, _)| id.clone())
            .collect())
    }
}

impl ProviderKeyringLogEvents {
    /// Verify the log and read its facts. Every event must parse and carry a
    /// valid signature, as when the keyring syncs its own log.
    pub fn read(self, this_browser: &ListingKeyring) -> VaultResult<ListedKeyringLog> {
        let Self { keyring_id, events } = self;
        if events.is_empty() {
            return Ok(ListedKeyringLog {
                request_events: Vec::new(),
                keyring_id,
                log: ProviderKeyringLog::Absent,
                public_name: KeyringPublicName::Unpublished,
                details: ProviderKeyringDetails::default(),
            });
        }
        let log = KeyringControlLog::new(keyring_id.clone())
            .union_storage_bytes(&events)
            .map_err(|rejection| rejection.cause)?;
        let verified = VerifiedKeyring::read(&log)?;
        let state = verified.state();
        let mut newest_device = ProviderVaultTime::Unreported;
        for (member, _) in state.app_members() {
            if let Some(event) = log.event(&member.approved_in) {
                newest_device = newest_device.max(ProviderVaultTime::try_from(event)?);
            }
        }
        let applicant = this_browser.applicant(&verified)?;
        Ok(ListedKeyringLog {
            keyring_id,
            log: ProviderKeyringLog::Read {
                devices: ProviderLogCount::of(state.device_members().count()),
                newest_device,
                vaults: ProviderLogCount::of(state.vaults.len()),
                recovery_passphrases: ProviderLogCount::of(state.recovery_members().count()),
                this_browser: matches!(applicant, ApplicantEvidence::HeldHere),
                join: (&applicant).into(),
            },
            request_events: applicant.into(),
            details: verified.locked_details()?,
            public_name: state.public_name.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider_keyring_details::MemberAccess;
    use crate::{
        AppKey, KeyringApprovalRequest, KeyringControlOperation, KeyringEvent, KeyringEventSigning,
        KeyringGenesisRequest, KeyringMemberAddition, KeyringMemberKeys, KeyringRecoveryAddition,
        KeyringVaultRegistration, MemberDevice, OpenedVaultDek, ProviderKeyringDevice,
        ProviderKeyringDevices, SigningIdentity, StoreId,
    };
    use crate::{
        BrowserNames, KnownKeyringName, ProviderVaultKeyholding, ProviderVaultListingRequest,
        ProviderVaultName, ProviderVaultObservation, PublicKeyringLabel,
    };
    use crate::{
        CreationOrigin, CreationRpId, CreatorDevice, KeyringCreationEvidence, ObservedRpId,
        PasskeyObservedPlatform, ProviderSiteHint, ProviderVaultRegistrar,
        VaultRegistrationEvidence,
    };
    use crate::{KeyringControlState, ProviderInstant};
    use nook_auth2::{
        IsoTimestamp, MemberLabel, RecoveryPhrase, RecoverySecret, RecoveryStrength, VaultKeys,
    };
    use nook_event_log::{EventId, KeyringNaming};

    struct Device {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Device {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate()?,
                signer: SigningIdentity::generate()?.0,
            })
        }

        fn keys(&self) -> KeyringMemberKeys {
            KeyringMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: self.signer.public_key(),
                label: MemberLabel::from(String::new()),
            }
        }
    }

    /// A founder registers one vault on Oct 12; a second device joins on Oct 27.
    fn two_device_log() -> anyhow::Result<(KeyringControlLog, AppId, StoreId)> {
        let founder = Device::new()?;
        let joiner = Device::new()?;
        let founding_time = IsoTimestamp::from_trusted("2026-10-12T00:00:00Z".to_owned());
        let joining_time = IsoTimestamp::from_trusted("2026-10-27T17:28:00Z".to_owned());
        let keyring_id = KeyringId::generate()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let dek = OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &epoch,
            keys: &keys,
        };
        let at_founding = KeyringEventSigning {
            signing_key: founder.signer.signing_key(),
            created_at: &founding_time,
        };
        let mut log = KeyringControlLog::new(keyring_id.clone())
            .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                keyring_id: &keyring_id,
                founder: founder.keys(),
                signing: KeyringEventSigning {
                    signing_key: founder.signer.signing_key(),
                    created_at: &founding_time,
                },
            })?)?
            .log;
        let register = KeyringControlState::project(&log)?
            .vault_registration_operation(KeyringVaultRegistration { dek })?;
        log = log
            .clone()
            .insert(log.build_append(vec![register], &at_founding)?)?
            .log;
        let request = log.build_append(
            vec![KeyringControlOperation::MemberJoinRequested {
                member: joiner.keys(),
            }],
            &KeyringEventSigning {
                signing_key: joiner.signer.signing_key(),
                created_at: &joining_time,
            },
        )?;
        log = log.insert(request)?.log;
        let approve =
            KeyringControlState::project(&log)?.approval_operation(&KeyringApprovalRequest {
                app_id: joiner.app.app_id(),
                vaults: &[dek],
            })?;
        let at_joining = KeyringEventSigning {
            signing_key: founder.signer.signing_key(),
            created_at: &joining_time,
        };
        let founder_app = founder.app.app_id().clone();
        Ok((
            log.clone()
                .insert(log.build_append(vec![approve], &at_joining)?)?
                .log,
            founder_app,
            store_id,
        ))
    }

    fn provider_events(log: &KeyringControlLog) -> anyhow::Result<ProviderKeyringLogEvents> {
        Ok(ProviderKeyringLogEvents {
            keyring_id: log.keyring_id().clone(),
            events: log
                .storage_bytes()?
                .into_iter()
                .map(|(_, bytes)| bytes)
                .collect(),
        })
    }

    #[test]
    fn a_signed_log_tells_its_devices_their_newest_join_and_its_vaults() -> anyhow::Result<()> {
        let (log, founder, store_id) = two_device_log()?;
        let listed = provider_events(&log)?.read(&ListingKeyring::NoKeyringInUse)?;

        assert_eq!(
            listed.log,
            ProviderKeyringLog::Read {
                devices: ProviderLogCount::from(2),
                newest_device: ProviderVaultTime::Reported {
                    at: ProviderInstant::parse_rfc3339("2026-10-27T17:28:00Z")?,
                },
                vaults: ProviderLogCount::from(1),
                recovery_passphrases: ProviderLogCount::from(0),
                this_browser: false,
                join: ProviderKeyringJoin::NotAsked,
            }
        );
        assert_eq!(&listed.keyring_id, log.keyring_id());
        assert_eq!(
            listed.details.created_at,
            ProviderVaultTime::Reported {
                at: ProviderInstant::parse_rfc3339("2026-10-12T00:00:00Z")?,
            }
        );
        assert_eq!(listed.details.site, crate::ProviderSiteHint::Unrecorded);
        let [vault] = listed.details.vaults.as_slice() else {
            anyhow::bail!("one vault was registered");
        };
        assert_eq!(vault.store_id, store_id);
        assert_eq!(vault.site, crate::ProviderSiteHint::Unrecorded);
        // A browser whose app key is one of the devices opens it.
        let key = ListingAppKey {
            app_id: founder,
            keyring_id: log.keyring_id().clone(),
            local: ListingLocalKeyring::InUse,
        };
        let here = provider_events(&log)?.read(&ListingKeyring::InUse(key))?;
        assert_eq!(here.details.devices, ProviderKeyringDevices::Locked);
        assert!(matches!(
            here.log,
            ProviderKeyringLog::Read {
                this_browser: true,
                join: ProviderKeyringJoin::NotAsked,
                ..
            }
        ));
        Ok(())
    }

    /// Where the log tells one asking key's join stands.
    fn join_of(
        log: &KeyringControlLog,
        key: &ListingAppKey,
    ) -> anyhow::Result<(bool, ProviderKeyringJoin)> {
        match provider_events(log)?
            .read(&ListingKeyring::InUse(key.clone()))?
            .log
        {
            ProviderKeyringLog::Read {
                this_browser, join, ..
            } => Ok((this_browser, join)),
            ProviderKeyringLog::Absent => anyhow::bail!("the log must be read"),
        }
    }

    /// A log one founder signs, and the device asking to join it.
    struct AskedLog {
        founder: Device,
        asking: Device,
        log: KeyringControlLog,
        at: IsoTimestamp,
    }

    impl AskedLog {
        fn founded() -> anyhow::Result<Self> {
            let founder = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-10-28T08:00:00Z".to_owned());
            let keyring_id = KeyringId::generate()?;
            let log = KeyringControlLog::new(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: founder.keys(),
                    signing: KeyringEventSigning {
                        signing_key: founder.signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            Ok(Self {
                founder,
                asking: Device::new()?,
                log,
                at,
            })
        }

        fn append(
            &mut self,
            signer: Signer,
            operation: KeyringControlOperation,
        ) -> anyhow::Result<()> {
            let device = match signer {
                Signer::Founder => &self.founder,
                Signer::Asking => &self.asking,
            };
            let event = self.log.build_append(
                vec![operation],
                &KeyringEventSigning {
                    signing_key: device.signer.signing_key(),
                    created_at: &self.at,
                },
            )?;
            self.log = self.log.clone().insert(event)?.log;
            Ok(())
        }

        fn state(&self) -> anyhow::Result<KeyringControlState> {
            Ok(KeyringControlState::project(&self.log)?)
        }
    }

    #[derive(Clone, Copy)]
    enum Signer {
        Founder,
        Asking,
    }

    #[test]
    fn the_log_tells_this_browser_where_its_join_request_stands() -> anyhow::Result<()> {
        let mut asked = AskedLog::founded()?;
        // The asking key sits under a fresh local keyring of its own.
        let key = ListingAppKey {
            app_id: asked.asking.app.app_id().clone(),
            keyring_id: KeyringId::generate()?,
            local: ListingLocalKeyring::Fresh,
        };
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderKeyringJoin::DeviceKeyNotMember)
        );

        let request = KeyringControlOperation::MemberJoinRequested {
            member: asked.asking.keys(),
        };
        asked.append(Signer::Asking, request)?;
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderKeyringJoin::Requested)
        );

        // A denial is told apart from a key that never asked.
        let mut denied = AskedLog {
            founder: Device {
                app: asked.founder.app.clone(),
                signer: asked.founder.signer.clone(),
            },
            asking: Device {
                app: asked.asking.app.clone(),
                signer: asked.asking.signer.clone(),
            },
            log: asked.log.clone(),
            at: asked.at.clone(),
        };
        let denial = denied
            .state()?
            .denial_operation(asked.asking.app.app_id())?;
        denied.append(Signer::Founder, denial)?;
        assert_eq!(
            join_of(&denied.log, &key)?,
            (false, ProviderKeyringJoin::Denied)
        );

        // A delayed denial snapshot can only release the original request.
        let browser = ListingKeyring::InUse(key.clone());
        let stale = provider_events(&denied.log)?.read(&browser)?;
        denied.append(
            Signer::Asking,
            KeyringControlOperation::MemberJoinRequested {
                member: denied.asking.keys(),
            },
        )?;
        let retry = provider_events(&denied.log)?.read(&browser)?;
        assert_eq!(stale.request_events.len(), 1);
        assert_eq!(retry.request_events.len(), 1);
        assert_ne!(stale.request_events, retry.request_events);

        // Approved, the key is a device, but this browser has not added the
        // keyring under its id yet.
        let approval = asked.state()?.approval_operation(&KeyringApprovalRequest {
            app_id: asked.asking.app.app_id(),
            vaults: &[],
        })?;
        asked.append(Signer::Founder, approval)?;
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderKeyringJoin::Approved)
        );

        assert_eq!(
            provider_events(&asked.log)?
                .read(&ListingKeyring::InUse(key.clone()))?
                .request_events
                .len(),
            1
        );
        let founder_key = ListingAppKey {
            app_id: asked.founder.app.app_id().clone(),
            ..key.clone()
        };
        assert!(
            provider_events(&asked.log)?
                .read(&ListingKeyring::InUse(founder_key))?
                .request_events
                .is_empty()
        );

        // The same member key whose keyring here already has a log or
        // vaults cannot take this keyring too: nothing offers to finish.
        let in_use = ListingAppKey {
            local: ListingLocalKeyring::InUse,
            ..key.clone()
        };
        assert_eq!(
            join_of(&asked.log, &in_use)?,
            (false, ProviderKeyringJoin::KeyInUse)
        );

        // Once the key's local keyring takes the keyring's id, it is held.
        let added = ListingAppKey {
            app_id: key.app_id.clone(),
            keyring_id: asked.log.keyring_id().clone(),
            local: ListingLocalKeyring::InUse,
        };
        assert_eq!(
            join_of(&asked.log, &added)?,
            (true, ProviderKeyringJoin::NotAsked)
        );
        Ok(())
    }

    #[test]
    fn the_device_roster_lists_only_active_device_roots_with_their_labels() -> anyhow::Result<()> {
        let mut fixture = AskedLog::founded()?;
        let laptop = Device::new()?;
        let extension = Device::new()?;
        let revoked = Device::new()?;
        let own_device = MemberDevice::Own;
        let laptop_device = MemberDevice::SameAs {
            app_id: laptop.app.app_id().clone(),
        };
        let member_rows = [
            (laptop.keys(), &own_device, " Laptop "),
            (extension.keys(), &laptop_device, "Browser extension"),
            (revoked.keys(), &own_device, "Old phone"),
        ];
        for (keys, device, label) in member_rows {
            let member = KeyringMemberKeys {
                label: MemberLabel::from(label.to_owned()),
                ..keys
            };
            let addition = fixture
                .state()?
                .addition_operation(&KeyringMemberAddition {
                    member: &member,
                    device,
                    vaults: &[],
                })?;
            fixture.append(Signer::Founder, addition)?;
        }
        let revoke = fixture
            .state()?
            .revocation_operation(revoked.app.app_id())?;
        fixture.append(Signer::Founder, revoke)?;
        fixture.append(
            Signer::Asking,
            KeyringControlOperation::MemberJoinRequested {
                member: fixture.asking.keys(),
            },
        )?;

        let backup = RecoverySecret::generate()?;
        let backup_signer = SigningIdentity::from_seed_hex_stored(backup.signing_seed().as_str())?;
        let strength = RecoveryStrength::Standard;
        let recovery_ops =
            fixture
                .state()?
                .recovery_addition_operations(&KeyringRecoveryAddition {
                    member: &KeyringMemberKeys {
                        app_id: backup.app_key().app_id().clone(),
                        encryption_public_key: backup.app_key().public_key(),
                        signing_public_key: backup_signer.public_key(),
                        label: MemberLabel::from("Paper backup".to_owned()),
                    },
                    sealed_secret: &backup.seal(&RecoveryPhrase::generate(strength)?)?,
                    strength,
                    vaults: &[],
                })?;
        for operation in recovery_ops {
            fixture.append(Signer::Founder, operation)?;
        }

        let listed = provider_events(&fixture.log)?.read(&ListingKeyring::NoKeyringInUse)?;
        assert_eq!(listed.details.devices, ProviderKeyringDevices::Locked);
        let serialized = serde_json::to_string(&listed.details)?;
        assert!(!serialized.contains(laptop.app.app_id().as_str()));
        assert!(!serialized.contains("Laptop"));
        let view = VerifiedKeyring::read(&fixture.log)?;
        assert!(matches!(view.access(&revoked.app), MemberAccess::Denied));
        assert!(matches!(
            view.access(&fixture.asking.app),
            MemberAccess::Denied
        ));
        let MemberAccess::Granted(member) = view.access(&laptop.app) else {
            anyhow::bail!("the laptop must be a current member");
        };
        let ProviderKeyringDevices::Listed {
            devices,
            creator,
            creator_device,
            ..
        } = ProviderKeyringDevices::try_from(member)?
        else {
            anyhow::bail!("an active app key opens its roster");
        };
        assert_eq!(creator.app_id, *fixture.founder.app.app_id());
        assert_eq!(creator_device, crate::CreatorDevice::Unavailable);
        assert_eq!(devices.len(), 2);
        assert!(devices.contains(&ProviderKeyringDevice {
            app_id: fixture.founder.app.app_id().clone(),
            label: MemberLabel::from(String::new()),
        }));
        assert!(devices.contains(&ProviderKeyringDevice {
            app_id: laptop.app.app_id().clone(),
            label: MemberLabel::from("Laptop".to_owned()),
        }));
        Ok(())
    }

    #[test]
    fn a_locked_listing_reads_only_the_explicitly_published_keyring_name() -> anyhow::Result<()> {
        let mut fixture = AskedLog::founded()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let registration =
            fixture
                .state()?
                .vault_registration_operation(KeyringVaultRegistration {
                    dek: OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    },
                })?;
        fixture.append(Signer::Founder, registration)?;
        let sealed = fixture.state()?.naming_operation(&KeyringNaming {
            name: "Private name",
            joining: None,
        })?;
        fixture.append(Signer::Founder, sealed)?;
        let unpublished = provider_events(&fixture.log)?.read(&ListingKeyring::NoKeyringInUse)?;
        assert_eq!(unpublished.public_name, KeyringPublicName::Unpublished);
        let [vault] = unpublished.details.vaults.as_slice() else {
            anyhow::bail!("the verified registry retains the vault while locked");
        };
        assert_eq!(vault.store_id, store_id);
        let initial = PublicKeyringLabel::parse("Shared")?;
        fixture.append(
            Signer::Founder,
            KeyringControlOperation::KeyringPublicNameSet { name: initial },
        )?;
        let current = PublicKeyringLabel::parse("Team")?;
        fixture.append(
            Signer::Founder,
            KeyringControlOperation::KeyringPublicNameSet {
                name: current.clone(),
            },
        )?;
        let verified = provider_events(&fixture.log)?.read(&ListingKeyring::NoKeyringInUse)?;
        let locals = [KnownKeyringName {
            keyring_id: verified.keyring_id.clone(),
            name: "Stale local name".to_owned(),
        }];
        let listing = ProviderVaultListingRequest {
            observations: vec![ProviderVaultObservation {
                store_id,
                keyring: verified.keyring_id.clone(),
                namespace_created: ProviderVaultTime::Unreported,
                events: Vec::new(),
            }],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames {
                vaults: &[],
                keyrings: &locals,
            },
            keyring_logs: &[verified],
        }
        .listing()?;
        let [entry] = listing.keyrings.as_slice() else {
            anyhow::bail!("the signed keyring is listed");
        };
        let [vault] = listing.vaults.as_slice() else {
            anyhow::bail!("the provider has one vault");
        };
        assert_eq!(entry.keyring.name, ProviderVaultName::from("Team"));
        assert_eq!(vault.keyring, entry.keyring);
        assert_eq!(vault.name, ProviderVaultName::Unknown);
        Ok(())
    }

    impl Device {
        fn keyring_on_localhost(&self) -> anyhow::Result<KeyringControlLog> {
            let keyring_id = KeyringId::generate()?;
            let created = IsoTimestamp::parse("2026-10-12T00:00:00Z")?;
            let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
                keyring_id: &keyring_id,
                founder: self.keys(),
                signing: KeyringEventSigning {
                    signing_key: self.signer.signing_key(),
                    created_at: &created,
                },
            })?;
            let origin = CreationOrigin::try_from("http://localhost:4173".to_owned())?;
            let rp_id = ObservedRpId::try_from("localhost".to_owned())?;
            let recorded = KeyringCreationEvidence {
                origin,
                rp_id: CreationRpId::Observed(rp_id),
                platform: PasskeyObservedPlatform::Linux,
                signer: &self.signer,
            }
            .record(genesis)?;
            Ok(KeyringControlLog::new(keyring_id).insert(recorded)?.log)
        }
    }

    #[test]
    fn verified_sites_are_public_but_platforms_require_the_opening_member() -> anyhow::Result<()> {
        let founder = Device::new()?;
        let log = founder.keyring_on_localhost()?;
        let state = KeyringControlState::project(&log)?;
        let store_id = StoreId::generate()?;
        let operation = state.vault_registration_operation(KeyringVaultRegistration {
            dek: OpenedVaultDek {
                store_id: &store_id,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                keys: &VaultKeys::generate()?,
            },
        })?;
        let registered = IsoTimestamp::parse("2026-10-27T17:28:00Z")?;
        let event = log.build_append(
            vec![operation],
            &KeyringEventSigning {
                signing_key: founder.signer.signing_key(),
                created_at: &registered,
            },
        )?;
        let vault_origin = CreationOrigin::try_from("https://app.nokey.sh".to_owned())?;
        let registration = KeyringCreationEvidence {
            origin: vault_origin.clone(),
            rp_id: CreationRpId::Unrecorded,
            platform: PasskeyObservedPlatform::Android,
            signer: &founder.signer,
        }
        .register(VaultRegistrationEvidence {
            event,
            state: &state,
        })?;
        let log = log.insert(registration)?.log;
        let listed = provider_events(&log)?.read(&ListingKeyring::NoKeyringInUse)?;
        assert_eq!(
            listed.details.site,
            ProviderSiteHint::RecordedWithPasskey {
                origin: CreationOrigin::try_from("http://localhost:4173".to_owned())?,
                rp_id: ObservedRpId::try_from("localhost".to_owned())?,
            }
        );
        let [vault] = listed.details.vaults.as_slice() else {
            anyhow::bail!("the signed vault link must survive discovery");
        };
        assert_eq!(
            vault.site,
            ProviderSiteHint::Recorded {
                origin: vault_origin
            }
        );
        assert_eq!(listed.details.devices, ProviderKeyringDevices::Locked);
        let serialized = serde_json::to_string(&listed.details)?;
        assert!(!serialized.contains("platform"));
        assert!(!serialized.contains("recipients"));
        assert!(!serialized.contains(founder.app.app_id().as_str()));

        let verified = VerifiedKeyring::read(&log)?;
        assert!(matches!(
            verified.access(&AppKey::generate()?),
            MemberAccess::Denied
        ));
        let MemberAccess::Granted(member) = verified.access(&founder.app) else {
            anyhow::bail!("the founder must be a current member");
        };
        let ProviderKeyringDevices::Listed {
            creator_device,
            registrations,
            creator,
            ..
        } = ProviderKeyringDevices::try_from(member)?
        else {
            anyhow::bail!("the founder can inspect its keyring");
        };
        assert_eq!(
            creator_device,
            CreatorDevice::Observed {
                platform: PasskeyObservedPlatform::Linux
            }
        );
        let [registration] = registrations.as_slice() else {
            anyhow::bail!("this keyring has one registration");
        };
        assert_eq!(registration.store_id, store_id);
        assert_eq!(registration.site, vault.site);
        assert_eq!(
            registration.registered_at,
            ProviderVaultTime::Reported {
                at: ProviderInstant::parse_rfc3339(registered.as_str())?,
            }
        );
        assert_eq!(
            registration.registrar,
            ProviderVaultRegistrar::Member { member: creator }
        );
        assert_eq!(
            registration.registrar_device,
            CreatorDevice::Observed {
                platform: PasskeyObservedPlatform::Android,
            }
        );
        Ok(())
    }

    #[test]
    fn a_folder_without_log_events_has_no_facts_and_a_damaged_log_fails() -> anyhow::Result<()> {
        let keyring_id = KeyringId::generate()?;
        let empty = ProviderKeyringLogEvents {
            keyring_id: keyring_id.clone(),
            events: Vec::new(),
        }
        .read(&ListingKeyring::NoKeyringInUse)?;
        assert_eq!(empty.log, ProviderKeyringLog::Absent);
        assert_eq!(empty.details.devices, ProviderKeyringDevices::Unavailable);

        // A log event that does not parse is reported, not skipped.
        let mut damaged = provider_events(&two_device_log()?.0)?;
        damaged
            .events
            .push(EventStorageBytes::from(b"not: a keyring event\n".to_vec()));
        assert!(damaged.read(&ListingKeyring::NoKeyringInUse).is_err());
        Ok(())
    }
}
