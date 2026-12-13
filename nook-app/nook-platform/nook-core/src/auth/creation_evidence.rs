//! Public site evidence and the separately sealed creator platform. These
//! observations do not participate in membership, key selection or recovery.

use nook_event_log::{MemberSealedPlatform, ProvenanceSigning};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

use crate::{
    AppKey, CreationOrigin, CreationRpId, EventError, IdentityControlOperation,
    IdentityControlState, IdentityEvent, IdentityMemberKeys, IdentityProvenance,
    PasskeyObservedPlatform, SigningIdentity, VaultResult,
};

pub struct IdentityCreationEvidence<'a> {
    pub origin: CreationOrigin,
    pub rp_id: CreationRpId,
    pub platform: PasskeyObservedPlatform,
    pub signer: &'a SigningIdentity,
}

pub struct VaultRegistrationEvidence<'a> {
    pub event: IdentityEvent,
    pub state: &'a IdentityControlState,
}

impl IdentityCreationEvidence<'_> {
    /// The founder is the only app at genesis.
    pub fn record(self, genesis: IdentityEvent) -> VaultResult<IdentityEvent> {
        let [IdentityControlOperation::IdentityCreated { founder }] =
            genesis.body.operations.as_slice()
        else {
            return Err(
                EventError::IdentityControlInvalid("expected identity genesis".to_owned()).into(),
            );
        };
        let recipient = self.seal_for(founder)?;
        Ok(genesis.with_provenance(ProvenanceSigning {
            origin: self.origin,
            rp_id: self.rp_id,
            recipients: vec![recipient],
            signer: self.signer,
        })?)
    }

    /// Seal only to active app members at registration, never recovery keys.
    pub fn register(self, request: VaultRegistrationEvidence<'_>) -> VaultResult<IdentityEvent> {
        let VaultRegistrationEvidence { event, state } = request;
        match &event.body.identity_id {
            id if id == &state.identity_id => {}
            _ => {
                return Err(EventError::IdentityControlInvalid(
                    "registration belongs to another keyring".to_owned(),
                )
                .into());
            }
        }
        let recipients = state
            .app_members()
            .map(|(member, _)| self.seal_for(&member.keys))
            .collect::<VaultResult<Vec<_>>>()?;
        Ok(event.with_provenance(ProvenanceSigning {
            origin: self.origin,
            rp_id: self.rp_id,
            recipients,
            signer: self.signer,
        })?)
    }

    fn seal_for(&self, member: &IdentityMemberKeys) -> VaultResult<MemberSealedPlatform> {
        // Pad the small JSON value so its encrypted length cannot distinguish
        // an Android device from a Mac, for example.
        let mut bytes =
            Zeroizing::new(serde_json::to_vec(&self.platform).map_err(EventError::from)?);
        bytes.resize(32, b' ');
        Ok(MemberSealedPlatform {
            app_id: member.app_id.clone(),
            ciphertext: member.encryption_public_key.seal_bytes(&bytes)?,
        })
    }
}

#[derive(Clone, Copy)]
pub struct CreatorDeviceRequest<'a> {
    pub provenance: &'a IdentityProvenance,
    pub app_key: &'a AppKey,
}

/// Unavailable for historical events and for apps added after the event.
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
        let IdentityProvenance::Recorded { recipients, .. } = provenance else {
            return Self::Unavailable;
        };
        let Some(sealed) = recipients
            .iter()
            .find(|sealed| &sealed.app_id == app_key.app_id())
        else {
            return Self::Unavailable;
        };
        let Ok(plaintext) = app_key.open_utf8(&sealed.ciphertext).map(Zeroizing::new) else {
            return Self::Unreadable;
        };
        match serde_json::from_str(&plaintext) {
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
        IdentityControlLog, IdentityEventSigning, IdentityGenesisRequest, IdentityId,
        IdentityMemberAddition, IdentityRecoveryAddition, IdentityVaultRegistration, MemberDevice,
        ObservedRpId, OpenedVaultDek, StoreId,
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
                key: AppKey::generate()?,
                signer,
                time: IsoTimestamp::parse("2026-10-12T00:00:00Z")?,
            })
        }

        fn keys(&self) -> IdentityMemberKeys {
            IdentityMemberKeys {
                app_id: self.key.app_id().clone(),
                encryption_public_key: self.key.public_key(),
                signing_public_key: self.signer.public_key(),
                label: MemberLabel::from_trusted(String::new()),
            }
        }

        fn signing(&self) -> IdentityEventSigning<'_> {
            IdentityEventSigning {
                signing_key: self.signer.signing_key(),
                created_at: &self.time,
            }
        }

        fn evidence(&self) -> VaultResult<IdentityCreationEvidence<'_>> {
            Ok(IdentityCreationEvidence {
                origin: CreationOrigin::try_from("https://app.nokey.sh:8443".to_owned())?,
                rp_id: CreationRpId::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
                platform: PasskeyObservedPlatform::Android,
                signer: &self.signer,
            })
        }

        fn genesis(&self) -> anyhow::Result<IdentityEvent> {
            let genesis = IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id: &IdentityId::generate()?,
                founder: self.keys(),
                signing: self.signing(),
            })?;
            Ok(self.evidence()?.record(genesis)?)
        }

        fn open(&self, event: &IdentityEvent) -> anyhow::Result<CreatorDevice> {
            Ok(CreatorDevice::open(CreatorDeviceRequest {
                provenance: event.provenance()?,
                app_key: &self.key,
            }))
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
        let mut parsed = IdentityEvent::parse_storage_bytes(&stored)?;
        parsed.validate_envelope(&event.body.identity_id)?;
        assert_eq!(
            founder.open(&parsed)?,
            CreatorDevice::Observed {
                platform: PasskeyObservedPlatform::Android
            }
        );
        assert_eq!(App::new()?.open(&parsed)?, CreatorDevice::Unavailable);
        let mut evidence = parsed.provenance.curr();
        let IdentityProvenance::Recorded { recipients, .. } = &mut evidence else {
            anyhow::bail!("missing creation evidence");
        };
        recipients.clear();
        parsed.provenance = nook_event_log::IdentityProvenanceVersions::V2(evidence);
        assert!(parsed.validate_envelope(&event.body.identity_id).is_err());
        Ok(())
    }

    #[test]
    fn signed_but_unreadable_platform_is_distinct_from_missing_evidence() -> anyhow::Result<()> {
        let founder = App::new()?;
        for key in [founder.key.public_key(), App::new()?.key.public_key()] {
            let event = founder.genesis()?.with_provenance(ProvenanceSigning {
                origin: CreationOrigin::try_from("https://nokey.sh".to_owned())?,
                rp_id: CreationRpId::Unrecorded,
                recipients: vec![MemberSealedPlatform {
                    app_id: founder.key.app_id().clone(),
                    ciphertext: key.seal_bytes(b"unsupported")?,
                }],
                signer: &founder.signer,
            })?;
            event.validate_envelope(&event.body.identity_id)?;
            assert_eq!(founder.open(&event)?, CreatorDevice::Unreadable);
        }
        Ok(())
    }

    #[test]
    fn vault_registration_seals_to_current_apps_excluding_recovery() -> anyhow::Result<()> {
        let founder = App::new()?;
        let second = App::new()?;
        let genesis = founder.genesis()?;
        let epoch = genesis.id()?;
        let mut log = IdentityControlLog::new(genesis.body.identity_id.clone())
            .insert(genesis)?
            .log;
        let add =
            IdentityControlState::project(&log)?.addition_operation(&IdentityMemberAddition {
                member: &second.keys(),
                device: &MemberDevice::Own,
                vaults: &[],
            })?;
        let event = log.build_append(vec![add], &founder.signing())?;
        log = log.insert(event)?.log;
        let recovery = RecoverySecret::generate()?;
        let recovery_signer =
            SigningIdentity::from_seed_hex_stored(recovery.signing_seed().as_str())?;
        let strength = RecoveryStrength::Standard;
        let recovery_ops = IdentityControlState::project(&log)?.recovery_addition_operations(
            &IdentityRecoveryAddition {
                member: &IdentityMemberKeys {
                    app_id: recovery.app_key().app_id().clone(),
                    encryption_public_key: recovery.app_key().public_key(),
                    signing_public_key: recovery_signer.public_key(),
                    label: MemberLabel::from_trusted(String::new()),
                },
                sealed_secret: &recovery.seal(&RecoveryPhrase::generate(strength)?)?,
                strength,
                vaults: &[],
            },
        )?;
        let event = log.build_append(recovery_ops, &founder.signing())?;
        log = log.insert(event)?.log;
        let state = IdentityControlState::project(&log)?;
        assert_eq!(state.recovery_members().count(), 1);
        let registration = state.vault_registration_operation(IdentityVaultRegistration {
            dek: OpenedVaultDek {
                store_id: &StoreId::generate()?,
                key_epoch: &epoch,
                keys: &VaultKeys::generate()?,
            },
        })?;
        let event = second.evidence()?.register(VaultRegistrationEvidence {
            event: log.build_append(vec![registration], &second.signing())?,
            state: &state,
        })?;
        let parsed = IdentityEvent::parse_storage_bytes(&event.serialize_storage_yaml()?)?;
        log.insert(parsed.clone())?;
        for member in [&founder, &second] {
            assert_eq!(
                member.open(&parsed)?,
                CreatorDevice::Observed {
                    platform: PasskeyObservedPlatform::Android
                }
            );
        }
        assert_eq!(
            CreatorDevice::open(CreatorDeviceRequest {
                provenance: parsed.provenance()?,
                app_key: recovery.app_key()
            }),
            CreatorDevice::Unavailable
        );
        Ok(())
    }
}
