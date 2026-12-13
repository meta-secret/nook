//! What an identity's control log tells anyone who can read the provider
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
    AppId, EventStorageBytes, IdentityControlLog, IdentityControlState, IdentityId,
    IdentityJoinProgress, IdentityPublicName, IdentitySession, ProviderInstant,
    ProviderKeyringDetails, ProviderVaultTime,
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

/// An identity's public facts, as its control log on the provider tells them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderIdentityLog {
    /// The provider holds no control log for the identity.
    Absent,
    #[serde(rename_all = "camelCase")]
    Read {
        /// Devices its members run on now: apps sharing one device count
        /// once, and revoked ones are not counted.
        #[tsify(type = "number")]
        devices: ProviderLogCount,
        /// When the most recently approved device joined.
        newest_device: ProviderVaultTime,
        /// Vaults the identity keeps; removed ones are not counted.
        #[tsify(type = "number")]
        vaults: ProviderLogCount,
        /// Recovery passphrases on the keyring, any of which can add a new
        /// device; removed ones are not counted.
        #[tsify(type = "number")]
        recovery_passphrases: ProviderLogCount,
        /// This browser's own app key is one of its devices and this browser
        /// holds the identity, so it and every vault it keeps open here.
        this_browser: bool,
        /// Where this browser's request to join the identity stands.
        join: ProviderIdentityJoin,
    },
}

/// Where this browser's request to join an identity stands in its log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderIdentityJoin {
    /// This browser did not ask, or already holds the identity.
    NotAsked,
    /// The available app key is absent from the active members of the signed log.
    DeviceKeyNotMember,
    /// This browser asked; no device of the identity answered yet.
    Requested,
    /// A device of the identity denied the request.
    Denied,
    /// A device approved it: the key is a member, and this browser has not
    /// added the identity yet.
    Approved,
    /// The key is a member, but here it already holds the identity in use,
    /// which has its own log or vaults: one key holds one identity, so this
    /// one gets a new key here, protected by the same passkey, which that
    /// member key adds.
    KeyInUse,
}

/// Whether the identity in use can still take another identity's id, as
/// finishing an approved join does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingLocalIdentity {
    /// Nothing ties it to an identity yet: a join a device approved finishes
    /// here.
    Fresh,
    /// It holds its own log or vaults: its key cannot take another identity.
    InUse,
}

/// The app key of the identity in use on this browser, and that identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingAppKey {
    pub app_id: AppId,
    /// The local identity the key belongs to on this browser.
    pub identity_id: IdentityId,
    /// Whether that identity can still take another identity's id.
    pub local: ListingLocalIdentity,
}

impl ListingAppKey {
    /// Whether this browser holds the identity, and where its join stands.
    fn standing_in(&self, state: &IdentityControlState) -> (bool, ProviderIdentityJoin) {
        match IdentityJoinProgress::of(state, &self.app_id) {
            IdentityJoinProgress::Approved if self.identity_id == state.identity_id => {
                (true, ProviderIdentityJoin::NotAsked)
            }
            IdentityJoinProgress::Approved => match self.local {
                ListingLocalIdentity::Fresh => (false, ProviderIdentityJoin::Approved),
                ListingLocalIdentity::InUse => (false, ProviderIdentityJoin::KeyInUse),
            },
            IdentityJoinProgress::Pending => (false, ProviderIdentityJoin::Requested),
            IdentityJoinProgress::Denied => (false, ProviderIdentityJoin::Denied),
            IdentityJoinProgress::Revoked | IdentityJoinProgress::NotRequested => {
                (false, ProviderIdentityJoin::DeviceKeyNotMember)
            }
        }
    }
}

/// What a listing relates every identity's log and every vault to on this
/// browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingIdentity {
    /// No identity is in use here, so no app key was checked.
    NoIdentityInUse,
    /// The identity in use and this browser's app key under it.
    InUse(ListingAppKey),
}

impl ListingIdentity {
    /// Whether an identity is in use on this browser.
    #[must_use]
    pub fn session(&self) -> IdentitySession {
        match self {
            Self::NoIdentityInUse => IdentitySession::NoIdentity,
            Self::InUse(_) => IdentitySession::IdentityInUse,
        }
    }
}

/// One identity's control log events, as a provider holds them.
#[derive(Clone, Debug)]
pub struct ProviderIdentityLogEvents {
    pub identity_id: IdentityId,
    pub events: Vec<EventStorageBytes>,
}

/// One listed identity with its public facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedIdentityLog {
    /// An approved membership can also be a founder's synced passkey.
    /// Reserve an applicant only when its signed request is in the log.
    pub request_events: Vec<crate::EventId>,
    pub identity_id: IdentityId,
    pub log: ProviderIdentityLog,
    pub(crate) public_name: IdentityPublicName,
    pub(crate) details: ProviderKeyringDetails,
}

impl ListedIdentityLog {
    /// Only signed requests contained in this verified snapshot can be
    /// answered by its denial. An older replica cannot release a retry.
    pub fn applicant_events(
        log: &IdentityControlLog,
        app_id: &AppId,
    ) -> VaultResult<Vec<crate::EventId>> {
        Ok(log
            .ordered_applicable_events()?
            .into_iter()
            .filter(|(_, event)| {
                matches!(event.body.operations.as_slice(),
                [crate::IdentityControlOperation::MemberJoinRequested { member }]
                    if &member.app_id == app_id && event.is_self_signed_join_request())
            })
            .map(|(id, _)| id.clone())
            .collect())
    }
}

impl ProviderIdentityLogEvents {
    /// Verify the log and read its facts. Every event must parse and carry a
    /// valid signature, as when the identity syncs its own log.
    pub fn read(self, this_browser: &ListingIdentity) -> VaultResult<ListedIdentityLog> {
        let Self {
            identity_id,
            events,
        } = self;
        if events.is_empty() {
            return Ok(ListedIdentityLog {
                request_events: Vec::new(),
                identity_id,
                log: ProviderIdentityLog::Absent,
                public_name: IdentityPublicName::Unpublished,
                details: ProviderKeyringDetails::default(),
            });
        }
        let log = IdentityControlLog::new(identity_id.clone())
            .union_storage_bytes(&events)
            .map_err(|rejection| rejection.cause)?;
        let verified = VerifiedKeyring::read(&log)?;
        let state = verified.state();
        let mut joining_time = Vec::with_capacity(state.members.len());
        for (member, _) in state.app_members() {
            if let Some(event) = log.event(&member.approved_in) {
                joining_time.push(ProviderInstant::parse_rfc3339(
                    event.body.created_at.as_str(),
                )?);
            }
        }
        let (held_here, join) = match this_browser {
            ListingIdentity::NoIdentityInUse => (false, ProviderIdentityJoin::NotAsked),
            ListingIdentity::InUse(key) => key.standing_in(state),
        };
        let request_events = match this_browser {
            ListingIdentity::InUse(key)
                if matches!(
                    join,
                    ProviderIdentityJoin::Approved | ProviderIdentityJoin::Denied
                ) =>
            {
                ListedIdentityLog::applicant_events(&log, &key.app_id)?
            }
            ListingIdentity::InUse(key) if join == ProviderIdentityJoin::Requested => state
                .pending_joins
                .iter()
                .filter(|request| request.member.app_id == key.app_id)
                .map(|request| request.request_event.clone())
                .collect(),
            _ => Vec::new(),
        };
        Ok(ListedIdentityLog {
            request_events,
            identity_id,
            log: ProviderIdentityLog::Read {
                devices: ProviderLogCount::of(state.device_members().count()),
                newest_device: joining_time
                    .into_iter()
                    .max()
                    .map_or(ProviderVaultTime::Unreported, |at| {
                        ProviderVaultTime::Reported { at }
                    }),
                vaults: ProviderLogCount::of(state.vaults.len()),
                recovery_passphrases: ProviderLogCount::of(state.recovery_members().count()),
                this_browser: held_here,
                join,
            },
            details: verified.locked_details()?,
            public_name: state.public_name.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppKey, IdentityApprovalRequest, IdentityControlOperation, IdentityEvent,
        IdentityEventSigning, IdentityGenesisRequest, IdentityMemberAddition, IdentityMemberKeys,
        IdentityRecoveryAddition, IdentityVaultRegistration, MemberDevice, OpenedVaultDek,
        ProviderKeyringDevice, ProviderKeyringDevices, SigningIdentity, StoreId,
    };
    use crate::{
        BrowserNames, KnownIdentityName, ProviderVaultKeyholding, ProviderVaultListingRequest,
        ProviderVaultName, ProviderVaultObservation, PublicKeyringLabel,
    };
    use crate::{
        CreationOrigin, CreationRpId, CreatorDevice, IdentityCreationEvidence, ObservedRpId,
        PasskeyObservedPlatform, ProviderSiteHint, ProviderVaultRegistrar,
        VaultRegistrationEvidence,
    };
    use nook_auth2::{
        IsoTimestamp, MemberLabel, RecoveryPhrase, RecoverySecret, RecoveryStrength, VaultKeys,
    };
    use nook_event_log::{EventId, IdentityNaming};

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

        fn keys(&self) -> IdentityMemberKeys {
            IdentityMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: self.signer.public_key(),
                label: MemberLabel::from_trusted(String::new()),
            }
        }
    }

    /// A founder registers one vault on Oct 12; a second device joins on Oct 27.
    fn two_device_log() -> anyhow::Result<(IdentityControlLog, AppId, StoreId)> {
        let founder = Device::new()?;
        let joiner = Device::new()?;
        let founding_time = IsoTimestamp::from_trusted("2026-10-12T00:00:00Z".to_owned());
        let joining_time = IsoTimestamp::from_trusted("2026-10-27T17:28:00Z".to_owned());
        let identity_id = IdentityId::generate()?;
        let store_id = StoreId::generate()?;
        let keys = VaultKeys::generate()?;
        let epoch = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let dek = OpenedVaultDek {
            store_id: &store_id,
            key_epoch: &epoch,
            keys: &keys,
        };
        let at_founding = IdentityEventSigning {
            signing_key: founder.signer.signing_key(),
            created_at: &founding_time,
        };
        let mut log = IdentityControlLog::new(identity_id.clone())
            .insert(IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id: &identity_id,
                founder: founder.keys(),
                signing: IdentityEventSigning {
                    signing_key: founder.signer.signing_key(),
                    created_at: &founding_time,
                },
            })?)?
            .log;
        let register = IdentityControlState::project(&log)?
            .vault_registration_operation(IdentityVaultRegistration { dek })?;
        log = log
            .clone()
            .insert(log.build_append(vec![register], &at_founding)?)?
            .log;
        let request = log.build_append(
            vec![IdentityControlOperation::MemberJoinRequested {
                member: joiner.keys(),
            }],
            &IdentityEventSigning {
                signing_key: joiner.signer.signing_key(),
                created_at: &joining_time,
            },
        )?;
        log = log.insert(request)?.log;
        let approve =
            IdentityControlState::project(&log)?.approval_operation(&IdentityApprovalRequest {
                app_id: joiner.app.app_id(),
                vaults: &[dek],
            })?;
        let at_joining = IdentityEventSigning {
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

    fn provider_events(log: &IdentityControlLog) -> anyhow::Result<ProviderIdentityLogEvents> {
        Ok(ProviderIdentityLogEvents {
            identity_id: log.identity_id().clone(),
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
        let listed = provider_events(&log)?.read(&ListingIdentity::NoIdentityInUse)?;

        assert_eq!(
            listed.log,
            ProviderIdentityLog::Read {
                devices: ProviderLogCount::from(2),
                newest_device: ProviderVaultTime::Reported {
                    at: ProviderInstant::parse_rfc3339("2026-10-27T17:28:00Z")?,
                },
                vaults: ProviderLogCount::from(1),
                recovery_passphrases: ProviderLogCount::from(0),
                this_browser: false,
                join: ProviderIdentityJoin::NotAsked,
            }
        );
        assert_eq!(&listed.identity_id, log.identity_id());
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
            identity_id: log.identity_id().clone(),
            local: ListingLocalIdentity::InUse,
        };
        let here = provider_events(&log)?.read(&ListingIdentity::InUse(key))?;
        assert_eq!(here.details.devices, ProviderKeyringDevices::Locked);
        assert!(matches!(
            here.log,
            ProviderIdentityLog::Read {
                this_browser: true,
                join: ProviderIdentityJoin::NotAsked,
                ..
            }
        ));
        Ok(())
    }

    /// Where the log tells one asking key's join stands.
    fn join_of(
        log: &IdentityControlLog,
        key: &ListingAppKey,
    ) -> anyhow::Result<(bool, ProviderIdentityJoin)> {
        match provider_events(log)?
            .read(&ListingIdentity::InUse(key.clone()))?
            .log
        {
            ProviderIdentityLog::Read {
                this_browser, join, ..
            } => Ok((this_browser, join)),
            ProviderIdentityLog::Absent => anyhow::bail!("the log must be read"),
        }
    }

    /// A log one founder signs, and the device asking to join it.
    struct AskedLog {
        founder: Device,
        asking: Device,
        log: IdentityControlLog,
        at: IsoTimestamp,
    }

    impl AskedLog {
        fn founded() -> anyhow::Result<Self> {
            let founder = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-10-28T08:00:00Z".to_owned());
            let identity_id = IdentityId::generate()?;
            let log = IdentityControlLog::new(identity_id.clone())
                .insert(IdentityEvent::genesis(IdentityGenesisRequest {
                    identity_id: &identity_id,
                    founder: founder.keys(),
                    signing: IdentityEventSigning {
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
            operation: IdentityControlOperation,
        ) -> anyhow::Result<()> {
            let device = match signer {
                Signer::Founder => &self.founder,
                Signer::Asking => &self.asking,
            };
            let event = self.log.build_append(
                vec![operation],
                &IdentityEventSigning {
                    signing_key: device.signer.signing_key(),
                    created_at: &self.at,
                },
            )?;
            self.log = self.log.clone().insert(event)?.log;
            Ok(())
        }

        fn state(&self) -> anyhow::Result<IdentityControlState> {
            Ok(IdentityControlState::project(&self.log)?)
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
        // The asking key sits under a fresh local identity of its own.
        let key = ListingAppKey {
            app_id: asked.asking.app.app_id().clone(),
            identity_id: IdentityId::generate()?,
            local: ListingLocalIdentity::Fresh,
        };
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderIdentityJoin::DeviceKeyNotMember)
        );

        let request = IdentityControlOperation::MemberJoinRequested {
            member: asked.asking.keys(),
        };
        asked.append(Signer::Asking, request)?;
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderIdentityJoin::Requested)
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
            (false, ProviderIdentityJoin::Denied)
        );

        // A delayed denial snapshot can only release the original request.
        let browser = ListingIdentity::InUse(key.clone());
        let stale = provider_events(&denied.log)?.read(&browser)?;
        denied.append(
            Signer::Asking,
            IdentityControlOperation::MemberJoinRequested {
                member: denied.asking.keys(),
            },
        )?;
        let retry = provider_events(&denied.log)?.read(&browser)?;
        assert_eq!(stale.request_events.len(), 1);
        assert_eq!(retry.request_events.len(), 1);
        assert_ne!(stale.request_events, retry.request_events);

        // Approved, the key is a device, but this browser has not added the
        // identity under its id yet.
        let approval = asked
            .state()?
            .approval_operation(&IdentityApprovalRequest {
                app_id: asked.asking.app.app_id(),
                vaults: &[],
            })?;
        asked.append(Signer::Founder, approval)?;
        assert_eq!(
            join_of(&asked.log, &key)?,
            (false, ProviderIdentityJoin::Approved)
        );

        assert_eq!(
            provider_events(&asked.log)?
                .read(&ListingIdentity::InUse(key.clone()))?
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
                .read(&ListingIdentity::InUse(founder_key))?
                .request_events
                .is_empty()
        );

        // The same member key whose identity here already has a log or
        // vaults cannot take this identity too: nothing offers to finish.
        let in_use = ListingAppKey {
            local: ListingLocalIdentity::InUse,
            ..key.clone()
        };
        assert_eq!(
            join_of(&asked.log, &in_use)?,
            (false, ProviderIdentityJoin::KeyInUse)
        );

        // Once the key's local identity takes the identity's id, it is held.
        let added = ListingAppKey {
            app_id: key.app_id.clone(),
            identity_id: asked.log.identity_id().clone(),
            local: ListingLocalIdentity::InUse,
        };
        assert_eq!(
            join_of(&asked.log, &added)?,
            (true, ProviderIdentityJoin::NotAsked)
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
            let member = IdentityMemberKeys {
                label: MemberLabel::from_trusted(label.to_owned()),
                ..keys
            };
            let addition = fixture
                .state()?
                .addition_operation(&IdentityMemberAddition {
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
            IdentityControlOperation::MemberJoinRequested {
                member: fixture.asking.keys(),
            },
        )?;

        let backup = RecoverySecret::generate()?;
        let backup_signer = SigningIdentity::from_seed_hex_stored(backup.signing_seed().as_str())?;
        let strength = RecoveryStrength::Standard;
        let recovery_ops =
            fixture
                .state()?
                .recovery_addition_operations(&IdentityRecoveryAddition {
                    member: &IdentityMemberKeys {
                        app_id: backup.app_key().app_id().clone(),
                        encryption_public_key: backup.app_key().public_key(),
                        signing_public_key: backup_signer.public_key(),
                        label: MemberLabel::from_trusted("Paper backup".to_owned()),
                    },
                    sealed_secret: &backup.seal(&RecoveryPhrase::generate(strength)?)?,
                    strength,
                    vaults: &[],
                })?;
        for operation in recovery_ops {
            fixture.append(Signer::Founder, operation)?;
        }

        let listed = provider_events(&fixture.log)?.read(&ListingIdentity::NoIdentityInUse)?;
        assert_eq!(listed.details.devices, ProviderKeyringDevices::Locked);
        let serialized = serde_json::to_string(&listed.details)?;
        assert!(!serialized.contains(laptop.app.app_id().as_str()));
        assert!(!serialized.contains("Laptop"));
        let view = VerifiedKeyring::read(&fixture.log)?;
        assert_eq!(view.devices(&revoked.app)?, ProviderKeyringDevices::Locked);
        assert_eq!(
            view.devices(&fixture.asking.app)?,
            ProviderKeyringDevices::Locked
        );
        let ProviderKeyringDevices::Listed {
            devices,
            creator,
            creator_device,
            ..
        } = view.devices(&laptop.app)?
        else {
            anyhow::bail!("an active app key opens its roster");
        };
        assert_eq!(creator.app_id, *fixture.founder.app.app_id());
        assert_eq!(creator_device, crate::CreatorDevice::Unavailable);
        assert_eq!(devices.len(), 2);
        assert!(devices.contains(&ProviderKeyringDevice {
            app_id: fixture.founder.app.app_id().clone(),
            label: MemberLabel::from_trusted(String::new()),
        }));
        assert!(devices.contains(&ProviderKeyringDevice {
            app_id: laptop.app.app_id().clone(),
            label: MemberLabel::from_trusted("Laptop".to_owned()),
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
                .vault_registration_operation(IdentityVaultRegistration {
                    dek: OpenedVaultDek {
                        store_id: &store_id,
                        key_epoch: &epoch,
                        keys: &keys,
                    },
                })?;
        fixture.append(Signer::Founder, registration)?;
        let sealed = fixture.state()?.naming_operation(&IdentityNaming {
            name: "Private name",
            joining: None,
        })?;
        fixture.append(Signer::Founder, sealed)?;
        let unpublished = provider_events(&fixture.log)?.read(&ListingIdentity::NoIdentityInUse)?;
        assert_eq!(unpublished.public_name, IdentityPublicName::Unpublished);
        let [vault] = unpublished.details.vaults.as_slice() else {
            anyhow::bail!("the verified registry retains the vault while locked");
        };
        assert_eq!(vault.store_id, store_id);
        let initial = PublicKeyringLabel::parse("Shared")?;
        fixture.append(
            Signer::Founder,
            IdentityControlOperation::IdentityPublicNameSet { name: initial },
        )?;
        let current = PublicKeyringLabel::parse("Team")?;
        fixture.append(
            Signer::Founder,
            IdentityControlOperation::IdentityPublicNameSet {
                name: current.clone(),
            },
        )?;
        let verified = provider_events(&fixture.log)?.read(&ListingIdentity::NoIdentityInUse)?;
        let locals = [KnownIdentityName {
            identity_id: verified.identity_id.clone(),
            name: "Stale local name".to_owned(),
        }];
        let listing = ProviderVaultListingRequest {
            observations: vec![ProviderVaultObservation {
                store_id,
                identity: verified.identity_id.clone(),
                namespace_created: ProviderVaultTime::Unreported,
                events: Vec::new(),
            }],
            keys: ProviderVaultKeyholding::NONE,
            names: BrowserNames {
                vaults: &[],
                identities: &locals,
            },
            identity_logs: &[verified],
        }
        .listing();
        let [entry] = listing.identities.as_slice() else {
            anyhow::bail!("the signed keyring is listed");
        };
        let [vault] = listing.vaults.as_slice() else {
            anyhow::bail!("the provider has one vault");
        };
        assert_eq!(
            entry.identity.name,
            ProviderVaultName::named(current.as_str())
        );
        assert_eq!(vault.identity, entry.identity);
        assert_eq!(vault.name, ProviderVaultName::Unknown);
        Ok(())
    }

    impl Device {
        fn keyring_on_localhost(&self) -> anyhow::Result<IdentityControlLog> {
            let identity_id = IdentityId::generate()?;
            let created = IsoTimestamp::parse("2026-10-12T00:00:00Z")?;
            let genesis = IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id: &identity_id,
                founder: self.keys(),
                signing: IdentityEventSigning {
                    signing_key: self.signer.signing_key(),
                    created_at: &created,
                },
            })?;
            let origin = CreationOrigin::try_from("http://localhost:4173".to_owned())?;
            let rp_id = ObservedRpId::try_from("localhost".to_owned())?;
            let recorded = IdentityCreationEvidence {
                origin,
                rp_id: CreationRpId::Observed(rp_id),
                platform: PasskeyObservedPlatform::Linux,
                signer: &self.signer,
            }
            .record(genesis)?;
            Ok(IdentityControlLog::new(identity_id).insert(recorded)?.log)
        }
    }

    #[test]
    fn verified_sites_are_public_but_platforms_require_the_opening_member() -> anyhow::Result<()> {
        let founder = Device::new()?;
        let log = founder.keyring_on_localhost()?;
        let state = IdentityControlState::project(&log)?;
        let store_id = StoreId::generate()?;
        let operation = state.vault_registration_operation(IdentityVaultRegistration {
            dek: OpenedVaultDek {
                store_id: &store_id,
                key_epoch: &EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?,
                keys: &VaultKeys::generate()?,
            },
        })?;
        let registered = IsoTimestamp::parse("2026-10-27T17:28:00Z")?;
        let event = log.build_append(
            vec![operation],
            &IdentityEventSigning {
                signing_key: founder.signer.signing_key(),
                created_at: &registered,
            },
        )?;
        let vault_origin = CreationOrigin::try_from("https://app.nokey.sh".to_owned())?;
        let registration = IdentityCreationEvidence {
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
        let listed = provider_events(&log)?.read(&ListingIdentity::NoIdentityInUse)?;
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
        assert_eq!(
            verified.devices(&AppKey::generate()?)?,
            ProviderKeyringDevices::Locked
        );
        let ProviderKeyringDevices::Listed {
            creator_device,
            registrations,
            creator,
            ..
        } = verified.devices(&founder.app)?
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
        let identity_id = IdentityId::generate()?;
        let empty = ProviderIdentityLogEvents {
            identity_id: identity_id.clone(),
            events: Vec::new(),
        }
        .read(&ListingIdentity::NoIdentityInUse)?;
        assert_eq!(empty.log, ProviderIdentityLog::Absent);
        assert_eq!(empty.details.devices, ProviderKeyringDevices::Unavailable);

        // A log event that does not parse is reported, not skipped.
        let mut damaged = provider_events(&two_device_log()?.0)?;
        damaged.events.push(EventStorageBytes::from(
            b"not: an identity event\n".to_vec(),
        ));
        assert!(damaged.read(&ListingIdentity::NoIdentityInUse).is_err());
        Ok(())
    }
}
