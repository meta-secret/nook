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
use crate::{
    AppKey, EventError, EventId, EventStorageBytes, IsoTimestamp, KeyringControlLog,
    KeyringControlState, KeyringEventInsertStatus, KeyringEventSigning, KeyringId,
    KeyringMemberAdd, KeyringMemberKeys, SigningIdentity,
};
use std::collections::BTreeSet;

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
}

/// The new key the key in use adds, and what signs the addition.
pub struct KeyInUseAddition<'a> {
    /// The new key's public member keys.
    pub member: &'a KeyringMemberKeys,
    /// The key in use's event signer.
    pub signing: &'a SigningIdentity,
    pub created_at: &'a IsoTimestamp,
}

/// The addition to put into the keyring's log at the provider. The new key
/// is a member once it is there.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeyringJoinAdditionWrite {
    /// Verified provider inventory before this write, for detecting concurrent changes.
    pub approved: BTreeSet<EventId>,
    pub event_id: EventId,
    pub bytes: EventStorageBytes,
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
        if state.member(self.key_in_use.app_id()).is_none() {
            return Err(KeyInUseMembership::refused(
                "the key in use here is not a member of this keyring",
            )
            .into());
        }
        Ok(KeyInUseMembership {
            log,
            state,
            key_in_use: self.key_in_use,
        })
    }
}

impl KeyInUseMembership<'_> {
    fn refused(reason: &str) -> EventError {
        EventError::KeyringControlInvalid(reason.to_owned())
    }

    /// Sign the addition of the new key on the log's heads, with every vault
    /// DEK the key in use opens wrapped to it. It must apply there.
    pub fn addition(
        self,
        addition: &KeyInUseAddition<'_>,
    ) -> VaultResult<KeyringJoinAdditionWrite> {
        let operations = KeyringMemberAdd {
            state: &self.state,
            approver: self.key_in_use,
            member: addition.member,
        }
        .addition()?;
        let event = self.log.build_append(
            operations,
            &KeyringEventSigning {
                signing_key: addition.signing.signing_key(),
                created_at: addition.created_at,
            },
        )?;
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let approved = self.log.event_ids().into_iter().collect();
        let inserted = self
            .log
            .insert(event)
            .map_err(|rejection| rejection.cause)?;
        match inserted.status {
            KeyringEventInsertStatus::Applied => Ok(KeyringJoinAdditionWrite {
                approved,
                event_id,
                bytes,
            }),
            KeyringEventInsertStatus::Pending { .. }
            | KeyringEventInsertStatus::Quarantined { .. }
            | KeyringEventInsertStatus::Duplicate => {
                Err(Self::refused("the addition does not apply to the keyring log").into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AddedKeyringSelection, AppKeyMembership, KeyringCreation, KeyringDirectory, KeyringEvent,
        KeyringGenesisRequest, KeyringMemberKind, MemberDevice, MemberLabelState,
        PasskeyKeyringAddition, ProviderKeyringLogEvents,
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

        let write = ProviderKeyringKeyInUse {
            keyring_id: provider.log.keyring_id(),
            events: &events,
            key_in_use: &provider.founder.app,
        }
        .verify()?
        .addition(&KeyInUseAddition {
            member: &new_key.keys(),
            signing: &provider.founder.signer,
            created_at: &provider.at,
        })?;

        assert_eq!(
            write.approved,
            provider.log.event_ids().into_iter().collect()
        );
        assert!(!write.approved.contains(&write.event_id));
        let event = KeyringEvent::parse_storage_bytes(&write.bytes)?;
        assert_eq!(event.id()?, write.event_id);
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
        let write = ProviderKeyringKeyInUse {
            keyring_id: provider.log.keyring_id(),
            events: &events,
            key_in_use: &provider.founder.app,
        }
        .verify()?
        .addition(&KeyInUseAddition {
            member: &KeyringMemberKeys {
                app_id: new_key.app_id().clone(),
                encryption_public_key: new_key.public_key(),
                signing_public_key: new_signing.public_key(),
                label: MemberLabel::from_trusted("Laptop".to_owned()),
            },
            signing: &provider.founder.signer,
            created_at: &provider.at,
        })?;
        events.push(write.bytes);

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
        let events = provider.events()?;
        let new_key = Device::new()?;
        let impostor = Device::new()?;
        let forged = ProviderKeyringKeyInUse {
            keyring_id: provider.log.keyring_id(),
            events: &events,
            key_in_use: &provider.founder.app,
        }
        .verify()?
        .addition(&KeyInUseAddition {
            member: &new_key.keys(),
            signing: &impostor.signer,
            created_at: &provider.at,
        });
        assert!(forged.is_err());
        Ok(())
    }
}
