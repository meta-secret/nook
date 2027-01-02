//! Public site evidence and the separately sealed creator platform. These
//! observations do not participate in membership, key selection or recovery.

use nook_event_log::{KeyringControlError, MemberSealedPlatform, ProvenanceSigning};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

use crate::{
    AppKey, CreationOrigin, CreationRpId, EventError, KeyringControlLog, KeyringControlOperation,
    KeyringControlState, KeyringEvent, KeyringEventInsertStatus, KeyringMemberKeys,
    KeyringProvenance, PasskeyObservedPlatform, SigningIdentity, VaultResult,
};

pub struct KeyringCreationEvidence<'a> {
    pub origin: CreationOrigin,
    pub rp_id: CreationRpId,
    pub platform: PasskeyObservedPlatform,
    pub signer: &'a SigningIdentity,
}

pub struct VaultRegistrationEvidence<'a> {
    pub event: KeyringEvent,
    pub log: &'a KeyringControlLog,
}

/// Recipient choice uses only the applicable parents of this exact registration.
struct VerifiedRegistration {
    event: KeyringEvent,
    audience: KeyringControlState,
}

impl TryFrom<VaultRegistrationEvidence<'_>> for VerifiedRegistration {
    type Error = crate::VaultError;

    fn try_from(request: VaultRegistrationEvidence<'_>) -> VaultResult<Self> {
        let VaultRegistrationEvidence { event, log } = request;
        // A registration can carry the member's private naming operation as well.
        event
            .body
            .operations
            .iter()
            .find(|operation| matches!(operation, KeyringControlOperation::VaultRegistered { .. }))
            .ok_or_else(|| EventError::from(KeyringControlError::ExpectedRegistration))?;
        match &event.body.parents {
            parents if parents == &log.applicable_heads() => {}
            _ => {
                return Err(
                    EventError::from(KeyringControlError::RegistrationDoesNotExtend).into(),
                );
            }
        }
        let inserted = log
            .clone()
            .insert(event.clone())
            .map_err(|rejected| rejected.cause)?;
        match inserted.status {
            KeyringEventInsertStatus::Applied => {}
            KeyringEventInsertStatus::Quarantined { reason } => {
                return Err(
                    EventError::from(KeyringControlError::RegistrationQuarantined(reason)).into(),
                );
            }
            KeyringEventInsertStatus::Pending { .. } | KeyringEventInsertStatus::Duplicate => {
                return Err(EventError::from(KeyringControlError::RegistrationDoesNotApply).into());
            }
        }
        let audience = KeyringControlState::project(log)?;
        audience
            .app_members()
            .find(|(app, _)| app.keys.signing_public_key == event.body.actor_signing_public_key)
            .ok_or_else(|| EventError::from(KeyringControlError::RegistrationRequiresActiveApp))?;
        Ok(Self { event, audience })
    }
}

/// Only a matching event and recipient population may be signed. The
/// padded observation exists once per operation and is wiped after sealing.
struct SealedCreation<'a> {
    event: KeyringEvent,
    signing: ProvenanceSigning<'a>,
}

struct PaddedPlatform(Zeroizing<Vec<u8>>);

impl TryFrom<PasskeyObservedPlatform> for PaddedPlatform {
    type Error = EventError;

    fn try_from(platform: PasskeyObservedPlatform) -> Result<Self, Self::Error> {
        let mut bytes = Zeroizing::new(serde_json::to_vec(&platform)?);
        bytes.resize(32, b' ');
        Ok(Self(bytes))
    }
}

impl PaddedPlatform {
    fn seal_for(&self, member: &KeyringMemberKeys) -> VaultResult<MemberSealedPlatform> {
        let Self(bytes) = self;
        Ok(MemberSealedPlatform {
            app_id: member.app_id.clone(),
            ciphertext: member.encryption_public_key.seal_bytes(bytes)?,
        })
    }
}

impl SealedCreation<'_> {
    fn sign(self) -> VaultResult<KeyringEvent> {
        Ok(self.event.with_provenance(self.signing)?)
    }
}

impl KeyringCreationEvidence<'_> {
    /// The founder is the only app at genesis.
    pub fn record(self, genesis: KeyringEvent) -> VaultResult<KeyringEvent> {
        let [KeyringControlOperation::KeyringCreated { founder }] =
            genesis.body.operations.as_slice()
        else {
            return Err(EventError::from(KeyringControlError::ExpectedGenesis).into());
        };
        match genesis.body.parents.as_slice() {
            [] if genesis.body.actor_signing_public_key == founder.signing_public_key
                && crate::DeviceSigningPublicKey::from(self.signer)
                    == founder.signing_public_key => {}
            _ => {
                return Err(EventError::from(KeyringControlError::ExpectedFounder).into());
            }
        }
        genesis.validate_envelope(&genesis.body.keyring_id)?;
        let recipient = PaddedPlatform::try_from(self.platform)?.seal_for(founder)?;
        SealedCreation {
            event: genesis,
            signing: ProvenanceSigning {
                origin: self.origin,
                rp_id: self.rp_id,
                recipients: vec![recipient],
                signer: self.signer,
            },
        }
        .sign()
    }

    /// Seal only to active app members at registration, never recovery keys.
    pub fn register(self, request: VaultRegistrationEvidence<'_>) -> VaultResult<KeyringEvent> {
        let VerifiedRegistration { event, audience } =
            match VerifiedRegistration::try_from(request)? {
                registration
                    if crate::DeviceSigningPublicKey::from(self.signer)
                        == registration.event.body.actor_signing_public_key =>
                {
                    registration
                }
                _ => {
                    return Err(
                        EventError::from(KeyringControlError::RegistrationWrongAuthor).into(),
                    );
                }
            };
        let observation = PaddedPlatform::try_from(self.platform)?;
        let recipients = audience
            .app_members()
            .map(|(member, _)| observation.seal_for(&member.keys))
            .collect::<VaultResult<_>>()?;
        SealedCreation {
            event,
            signing: ProvenanceSigning {
                origin: self.origin,
                rp_id: self.rp_id,
                recipients,
                signer: self.signer,
            },
        }
        .sign()
    }
}

#[derive(Clone, Copy)]
pub struct CreatorDeviceRequest<'a> {
    pub provenance: &'a KeyringProvenance,
    pub app_key: &'a AppKey,
}

/// Unavailable when the platform was unrecorded or the app joined after the event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum CreatorDevice {
    Unavailable,
    /// A signed envelope for this app could not be opened or decoded.
    Unreadable,
    Observed {
        #[tsify(
            type = "'unknown' | 'android' | 'apple-mobile' | 'mac-os' | 'windows' | 'linux' | 'other'"
        )]
        platform: PasskeyObservedPlatform,
    },
}

impl CreatorDevice {
    #[must_use]
    pub fn open(request: CreatorDeviceRequest<'_>) -> Self {
        let CreatorDeviceRequest {
            provenance,
            app_key,
        } = request;
        let KeyringProvenance::Recorded { recipients, .. } = provenance else {
            return Self::Unavailable;
        };
        let Some(sealed) = recipients
            .iter()
            .find(|sealed| &sealed.app_id == app_key.app_id())
        else {
            return Self::Unavailable;
        };
        let Ok(plaintext) = app_key.open_utf8(&sealed.ciphertext) else {
            return Self::Unreadable;
        };
        match PasskeyObservedPlatform::try_from(plaintext) {
            Ok(PasskeyObservedPlatform::Unknown) => Self::Unavailable,
            Ok(platform) => Self::Observed { platform },
            Err(_) => Self::Unreadable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        KeyringEventSigning, KeyringGenesisRequest, KeyringId, KeyringMemberAddition,
        KeyringRecoveryAddition, KeyringVaultRegistration, MemberDevice, ObservedRpId,
        OpenedVaultDek, StoreId,
    };
    use nook_app_common::VersionFamily;
    use nook_auth2::{
        IsoTimestamp, MemberLabel, RecoveryPhrase, RecoverySecret, RecoveryStrength, VaultKeys,
    };
    use std::str;

    struct App {
        key: AppKey,
        signer: SigningIdentity,
        time: IsoTimestamp,
    }

    impl App {
        fn new() -> anyhow::Result<Self> {
            let (signer, _) = SigningIdentity::generate()?;
            Ok(Self {
                key: AppKey::generate(),
                signer,
                time: IsoTimestamp::parse("2026-10-12T00:00:00Z")?,
            })
        }
    }

    impl From<&App> for KeyringMemberKeys {
        fn from(app: &App) -> Self {
            Self {
                app_id: app.key.app_id().clone(),
                encryption_public_key: app.key.public_key(),
                signing_public_key: (&app.signer).into(),
                label: MemberLabel::from(String::new()),
            }
        }
    }

    impl<'a> From<&'a App> for KeyringEventSigning<'a> {
        fn from(app: &'a App) -> Self {
            Self {
                signing_key: app.signer.signing_key(),
                created_at: &app.time,
            }
        }
    }

    impl<'a> TryFrom<&'a App> for KeyringCreationEvidence<'a> {
        type Error = crate::VaultError;

        fn try_from(app: &'a App) -> VaultResult<Self> {
            Ok(Self {
                origin: CreationOrigin::try_from("https://app.nokey.sh:8443".to_owned())?,
                rp_id: CreationRpId::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
                platform: PasskeyObservedPlatform::Android,
                signer: &app.signer,
            })
        }
    }

    impl App {
        fn genesis(&self) -> anyhow::Result<KeyringEvent> {
            let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
                keyring_id: &KeyringId::generate()?,
                founder: self.into(),
                signing: self.into(),
            })?;
            Ok(KeyringCreationEvidence::try_from(self)?.record(genesis)?)
        }

        fn open(&self, event: &KeyringEvent) -> CreatorDevice {
            CreatorDevice::open(CreatorDeviceRequest {
                provenance: event.provenance(),
                app_key: &self.key,
            })
        }
    }

    #[test]
    fn storage_reveals_only_site_evidence_and_seals_the_platform_to_the_founder()
    -> anyhow::Result<()> {
        let founder = App::new()?;
        let event = founder.genesis()?;
        let stored = event.serialize_storage_yaml()?;
        let yaml = str::from_utf8(stored.as_ref())?;
        assert!(yaml.contains("https://app.nokey.sh:8443"));
        assert!(!yaml.to_ascii_lowercase().contains("android"));
        let mut parsed = KeyringEvent::parse_storage_bytes(&stored)?;
        parsed.validate_envelope(&event.body.keyring_id)?;
        assert_eq!(
            founder.open(&parsed),
            CreatorDevice::Observed {
                platform: PasskeyObservedPlatform::Android
            }
        );
        assert_eq!(App::new()?.open(&parsed), CreatorDevice::Unavailable);
        let mut evidence = parsed.provenance.curr();
        let KeyringProvenance::Recorded { recipients, .. } = &mut evidence else {
            anyhow::bail!("missing creation evidence");
        };
        recipients.clear();
        parsed.provenance = nook_event_log::KeyringProvenanceVersions::V2(evidence);
        assert!(parsed.validate_envelope(&event.body.keyring_id).is_err());
        Ok(())
    }

    #[test]
    fn signed_but_unreadable_platform_is_distinct_from_missing_evidence() -> anyhow::Result<()> {
        const CANARY: &str = "private-platform-canary";
        let founder = App::new()?;
        let invalid = founder
            .key
            .public_key()
            .seal_bytes(br#""private-platform-canary""#)?;
        let Err(refusal) = PasskeyObservedPlatform::try_from(founder.key.open_utf8(&invalid)?)
        else {
            anyhow::bail!("an unknown platform cannot become a device observation");
        };
        assert!(!format!("{refusal}").contains(CANARY));
        assert!(!format!("{refusal:?}").contains(CANARY));
        for ciphertext in [
            invalid,
            App::new()?.key.public_key().seal_bytes(br#""android""#)?,
        ] {
            let event = founder.genesis()?.with_provenance(ProvenanceSigning {
                origin: CreationOrigin::try_from("https://nokey.sh".to_owned())?,
                rp_id: CreationRpId::Unrecorded,
                recipients: vec![MemberSealedPlatform {
                    app_id: founder.key.app_id().clone(),
                    ciphertext,
                }],
                signer: &founder.signer,
            })?;
            event.validate_envelope(&event.body.keyring_id)?;
            assert_eq!(founder.open(&event), CreatorDevice::Unreadable);
        }
        Ok(())
    }

    #[test]
    fn quarantined_registration_keeps_the_nonmember_rejection() -> anyhow::Result<()> {
        use crate::{EventErrorKind, NookFailure, VaultError, VaultFailure};
        use nook_event_log::KeyringEventRejection;
        use std::error::Error;

        let founder = App::new()?;
        let outsider = App::new()?;
        let genesis = founder.genesis()?;
        let epoch = genesis.id()?;
        let log = KeyringControlLog::from(genesis.body.keyring_id.clone())
            .insert(genesis)?
            .log;
        let register = KeyringControlState::project(&log)?.vault_registration_operation(
            KeyringVaultRegistration {
                dek: OpenedVaultDek {
                    store_id: &StoreId::generate()?,
                    key_epoch: &epoch,
                    keys: &VaultKeys::generate()?,
                },
            },
        )?;
        let event = log.build_append(vec![register], &KeyringEventSigning::from(&outsider))?;
        let Err(error) = KeyringCreationEvidence::try_from(&outsider)?
            .register(VaultRegistrationEvidence { event, log: &log })
        else {
            anyhow::bail!("a nonmember registration was accepted");
        };
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Vault(VaultFailure::Event(EventErrorKind::KeyringControlInvalid))
        );
        let VaultError::Event(EventError::KeyringControlInvalid(cause)) = error else {
            anyhow::bail!("expected a keyring event refusal");
        };
        assert!(matches!(
            cause,
            KeyringControlError::RegistrationQuarantined(_)
        ));
        assert!(matches!(
            cause
                .source()
                .and_then(Error::source)
                .and_then(|reason| reason.downcast_ref::<KeyringEventRejection>()),
            Some(KeyringEventRejection::NonMember(_))
        ));
        Ok(())
    }

    #[test]
    fn vault_registration_seals_to_current_apps_excluding_recovery() -> anyhow::Result<()> {
        let founder = App::new()?;
        let second = App::new()?;
        let genesis = founder.genesis()?;
        let epoch = genesis.id()?;
        let mut log = KeyringControlLog::from(genesis.body.keyring_id.clone())
            .insert(genesis.clone())?
            .log;
        let add =
            KeyringControlState::project(&log)?.addition_operation(&KeyringMemberAddition {
                member: &KeyringMemberKeys::from(&second),
                device: &MemberDevice::Own,
                vaults: &[],
            })?;
        let event = log.build_append(vec![add], &KeyringEventSigning::from(&founder))?;
        log = log.insert(event)?.log;
        let recovery = RecoverySecret::generate()?;
        let strength = RecoveryStrength::Standard;
        let recovery_ops = KeyringControlState::project(&log)?.recovery_addition_operations(
            &KeyringRecoveryAddition {
                member: &KeyringMemberKeys {
                    app_id: recovery.app_key().app_id().clone(),
                    encryption_public_key: recovery.app_key().public_key(),
                    signing_public_key: recovery.signing_seed().try_into()?,
                    label: MemberLabel::from(String::new()),
                },
                sealed_secret: &recovery.seal(&RecoveryPhrase::generate(strength)?)?,
                strength,
                vaults: &[],
            },
        )?;
        let event = log.build_append(recovery_ops, &KeyringEventSigning::from(&founder))?;
        log = log.insert(event)?.log;
        let state = KeyringControlState::project(&log)?;
        assert_eq!(state.recovery_members().count(), 1);
        let registration = state.vault_registration_operation(KeyringVaultRegistration {
            dek: OpenedVaultDek {
                store_id: &StoreId::generate()?,
                key_epoch: &epoch,
                keys: &VaultKeys::generate()?,
            },
        })?;
        let unsigned_evidence =
            log.build_append(vec![registration], &KeyringEventSigning::from(&second))?;
        assert!(
            KeyringCreationEvidence::try_from(&founder)?
                .register(VaultRegistrationEvidence {
                    event: genesis,
                    log: &log,
                })
                .is_err()
        );
        assert!(
            KeyringCreationEvidence::try_from(&founder)?
                .register(VaultRegistrationEvidence {
                    event: unsigned_evidence.clone(),
                    log: &log,
                })
                .is_err()
        );
        let event =
            KeyringCreationEvidence::try_from(&second)?.register(VaultRegistrationEvidence {
                event: unsigned_evidence.clone(),
                log: &log,
            })?;
        let parsed = KeyringEvent::parse_storage_bytes(&event.serialize_storage_yaml()?)?;
        let later = log.insert(parsed.clone())?.log;
        assert!(
            KeyringCreationEvidence::try_from(&second)?
                .register(VaultRegistrationEvidence {
                    event: unsigned_evidence,
                    log: &later,
                })
                .is_err()
        );
        for member in [&founder, &second] {
            assert_eq!(
                member.open(&parsed),
                CreatorDevice::Observed {
                    platform: PasskeyObservedPlatform::Android
                }
            );
        }
        assert_eq!(
            CreatorDevice::open(CreatorDeviceRequest {
                provenance: parsed.provenance(),
                app_key: recovery.app_key()
            }),
            CreatorDevice::Unavailable
        );
        Ok(())
    }
}
