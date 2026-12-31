//! Adding a keyring a sync provider holds whose member key is the one in
//! use here.
//!
//! The same passkey made the key that holds the keyring in use and is a
//! member of the listed keyring. One key holds one keyring on a browser,
//! so the listed keyring gets a new key here, protected by that same
//! passkey. The key in use, a member, adds the new key itself on its own
//! device (`member-approved`, `same-as` the key in use), as the web app adds
//! the browser extension: no other device answers.
//!
//! The key in use is checked against the provider's log first, so a key that
//! is no member is refused before the passkey is asked for anything.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::VaultResult;
use crate::provider_keyring_join::{JoinPublisher, SignedJoin};
use crate::{
    AppKey, AppliedKeyringWrite, DeviceSigningPublicKey, EventError, EventStorageBytes,
    IsoTimestamp, KeyringControlLog, KeyringControlState, KeyringEventSigning, KeyringId,
    KeyringMemberAdd, KeyringMemberKeys, KeyringMemberKind, SigningIdentity,
};

/// One keyring's log at a provider and the key in use here.
pub struct ProviderKeyringKeyInUse<'a> {
    pub keyring_id: &'a KeyringId,
    /// The keyring's control log events, as the provider holds them.
    pub events: &'a [EventStorageBytes],
    pub key_in_use: &'a AppKey,
}

/// The provider's verified log, which lists the key in use as a member.
pub struct KeyInUseMembership<'a> {
    log: KeyringControlLog,
    state: KeyringControlState,
    key_in_use: &'a AppKey,
    listed_signer: DeviceSigningPublicKey,
}

/// The exact active member with its own signer. Approval cannot substitute
/// another member's signing key after the vault grants have been opened.
pub struct KeyInUseApprover<'a> {
    membership: KeyInUseMembership<'a>,
    signing: &'a SigningIdentity,
}

/// The new key the verified member adds.
pub struct KeyInUseAddition<'a> {
    /// The new key's public member keys.
    pub member: &'a KeyringMemberKeys,
    pub created_at: &'a IsoTimestamp,
}

impl<'a> ProviderKeyringKeyInUse<'a> {
    /// Verify the provider's log and require the key in use among its
    /// members. A log the provider does not hold is refused too.
    pub fn verify(self) -> VaultResult<KeyInUseMembership<'a>> {
        if self.events.is_empty() {
            return Err(KeyInUseMembership::refused(
                "the provider holds no control log for this keyring",
            )
            .into());
        }
        let log = KeyringControlLog::new(self.keyring_id.clone())
            .union_storage_bytes(self.events)
            .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        let listed_signer = match state.member(self.key_in_use.app_id()) {
            Some(member)
                if matches!(member.kind, KeyringMemberKind::App { .. })
                    && member.keys.encryption_public_key == self.key_in_use.public_key() =>
            {
                member.keys.signing_public_key.clone()
            }
            Some(_) | None => {
                return Err(KeyInUseMembership::refused(
                    "the key in use here is not a member of this keyring",
                )
                .into());
            }
        };
        Ok(KeyInUseMembership {
            log,
            state,
            key_in_use: self.key_in_use,
            listed_signer,
        })
    }
}

impl<'a> KeyInUseMembership<'a> {
    /// Check the signer before asking for passkey material or opening vault keys.
    pub fn authorize(self, signing: &'a SigningIdentity) -> VaultResult<KeyInUseApprover<'a>> {
        match signing.public_key() {
            public if public == self.listed_signer => Ok(KeyInUseApprover {
                membership: self,
                signing,
            }),
            _ => Err(Self::refused("the signer does not belong to the key in use").into()),
        }
    }

    fn refused(reason: &str) -> EventError {
        EventError::KeyringControlInvalid(reason.to_owned())
    }
}

impl KeyInUseApprover<'_> {
    /// Sign the addition of the new key on the log's heads, with every vault
    /// DEK the key in use opens wrapped to it. It must apply there.
    pub fn addition(self, addition: &KeyInUseAddition<'_>) -> VaultResult<AppliedKeyringWrite> {
        let KeyInUseMembership {
            state,
            log,
            key_in_use,
            ..
        } = self.membership;
        let operations = KeyringMemberAdd {
            state: &state,
            approver: key_in_use,
            member: addition.member,
        }
        .addition()?;
        let event = log.build_append(
            operations,
            &KeyringEventSigning {
                signing_key: self.signing.signing_key(),
                created_at: addition.created_at,
            },
        )?;
        SignedJoin {
            log,
            event,
            publisher: JoinPublisher::Member(key_in_use.app_id()),
        }
        .try_into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AddedKeyringSelection, AppKeyMembership, KeyringCreation, KeyringDirectory, KeyringEvent,
        KeyringGenesisRequest, MemberDevice, MemberLabelState, PasskeyKeyringAddition,
        ProviderKeyringLogEvents,
    };
    use nook_auth2::MemberLabel;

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
                label: MemberLabel::from_trusted("Laptop".to_owned()),
            }
        }
    }

    /// A keyring founded by a key, as a provider holds its log.
    struct ProviderLog {
        founder: Device,
        log: KeyringControlLog,
        at: IsoTimestamp,
    }

    impl ProviderLog {
        fn founded() -> anyhow::Result<Self> {
            let founder = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-10-30T09:00:00Z".to_owned());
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
            Ok(Self { founder, log, at })
        }

        fn founder_membership<'a>(
            &'a self,
            events: &'a [EventStorageBytes],
        ) -> VaultResult<KeyInUseMembership<'a>> {
            ProviderKeyringKeyInUse {
                keyring_id: self.log.keyring_id(),
                events,
                key_in_use: &self.founder.app,
            }
            .verify()
        }

        fn events(&self) -> anyhow::Result<Vec<EventStorageBytes>> {
            Ok(self
                .log
                .storage_bytes()?
                .into_iter()
                .map(|(_, bytes)| bytes)
                .collect())
        }
    }

    #[test]
    fn the_key_in_use_adds_a_new_key_for_the_keyring_on_its_own_device() -> anyhow::Result<()> {
        let mut provider = ProviderLog::founded()?;
        let events = provider.events()?;
        let new_key = Device::new()?;

        let write = provider
            .founder_membership(&events)?
            .authorize(&provider.founder.signer)?
            .addition(&KeyInUseAddition {
                member: &new_key.keys(),
                created_at: &provider.at,
            })?;

        assert_eq!(
            write.approved(),
            &provider.log.event_ids().into_iter().collect()
        );
        assert!(!write.approved().contains(write.event_id()));
        let event = KeyringEvent::parse_storage_bytes(write.bytes())?;
        assert_eq!(&event.id()?, write.event_id());
        provider.log = provider.log.clone().insert(event)?.log;
        let state = KeyringControlState::project(&provider.log)?;
        let added = state
            .member(new_key.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the new key must be a member"))?;
        assert_eq!(
            added.kind,
            KeyringMemberKind::App {
                device: MemberDevice::SameAs {
                    app_id: provider.founder.app.app_id().clone(),
                }
            }
        );
        // Both keys run on this browser: still one device.
        assert_eq!(state.device_members().count(), 1);
        Ok(())
    }

    #[test]
    fn the_keyring_is_added_beside_the_one_the_key_in_use_holds() -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        // The founder's key holds Personal on this browser.
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &provider.founder.app,
            member_label: MemberLabelState::Unnamed,
        })?;
        let personal = created.keyring_id;
        let new_key = AppKey::generate()?;
        let (new_signing, new_signer) = SigningIdentity::generate()?;
        let mut events = provider.events()?;
        let write = provider
            .founder_membership(&events)?
            .authorize(&provider.founder.signer)?
            .addition(&KeyInUseAddition {
                member: &KeyringMemberKeys {
                    app_id: new_key.app_id().clone(),
                    encryption_public_key: new_key.public_key(),
                    signing_public_key: new_signing.public_key(),
                    label: MemberLabel::from_trusted("Laptop".to_owned()),
                },
                created_at: &provider.at,
            })?;
        events.push(write.bytes().clone());

        let added = PasskeyKeyringAddition {
            app_key: &new_key,
            signer: &new_signer,
            keyring_id: provider.log.keyring_id(),
            keyring_logs: &[ProviderKeyringLogEvents {
                keyring_id: provider.log.keyring_id().clone(),
                events,
            }],
            directory: &created.directory,
        }
        .add()?;

        assert_eq!(added.selection, AddedKeyringSelection::BesideKeyringInUse);
        // Each key still holds one keyring here.
        assert_eq!(
            added.directory.keyring_for_app_key(&provider.founder.app)?,
            AppKeyMembership::Enrolled(personal)
        );
        assert_eq!(
            added.directory.keyring_for_app_key(&new_key)?,
            AppKeyMembership::Enrolled(provider.log.keyring_id().clone())
        );
        Ok(())
    }

    #[test]
    fn a_key_that_is_no_member_or_a_missing_log_is_refused_before_anything_is_asked()
    -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        let stranger = Device::new()?;
        assert!(
            ProviderKeyringKeyInUse {
                keyring_id: provider.log.keyring_id(),
                events: &provider.events()?,
                key_in_use: &stranger.app,
            }
            .verify()
            .is_err()
        );
        assert!(
            ProviderKeyringKeyInUse {
                keyring_id: provider.log.keyring_id(),
                events: &[],
                key_in_use: &provider.founder.app,
            }
            .verify()
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn an_addition_signed_by_another_key_does_not_apply() -> anyhow::Result<()> {
        let provider = ProviderLog::founded()?;
        let mut events = provider.events()?;
        let other = Device::new()?;
        let founder = &provider.founder;
        // A stranger cannot use the founder's grants.
        assert!(
            provider
                .founder_membership(&events)?
                .authorize(&other.signer)
                .is_err()
        );

        let write = provider
            .founder_membership(&events)?
            .authorize(&founder.signer)?
            .addition(&KeyInUseAddition {
                member: &other.keys(),
                created_at: &provider.at,
            })?;
        events.push(write.bytes().clone());
        // Even after the second app is a real signer on the same device,
        // it may authorize only its own publisher and SameAs binding.
        ProviderKeyringKeyInUse {
            keyring_id: provider.log.keyring_id(),
            events: &events,
            key_in_use: &other.app,
        }
        .verify()?
        .authorize(&other.signer)?;
        assert!(
            provider
                .founder_membership(&events)?
                .authorize(&other.signer)
                .is_err()
        );
        Ok(())
    }
}
