//! Add a keyring a sync provider holds to this browser, proven by its
//! passkey.
//!
//! A checked passkey re-derives one app key and its member's event signer.
//! The keyring is added only when that key is an active member of the
//! keyring's control log at the source and the log lists that very signer
//! for it. The directory then gains the keyring under its original id,
//! beside the keyrings already here, with the members the log lists and
//! the key's grant for each vault at its current key epoch. The keyring in
//! use stays selected. Anything else adds nothing.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::errors::{VaultError, VaultResult};
use crate::{
    AppKey, DeviceSigningPublicKey, EventError, KeyringControlLog, KeyringControlState,
    KeyringDirectory, KeyringId, KeyringMemberKind, KeyringPublicName, KeyringSelection,
    KeyringWords, MultiDeviceError, ProviderKeyringLogEvents, ReplicatedKeyringAddition,
    ReplicatedKeyringMembership, ReplicatedKeyringStanding, ReplicatedMembershipRequest,
    SigningSeedHex, StoreId,
};
use nook_auth2::ProviderDisplayName;

/// A checked passkey's app key and signer, one keyring a source holds, and
/// this browser's directory.
pub struct PasskeyKeyringAddition<'a> {
    pub app_key: &'a AppKey,
    /// The member's event signer, derived from the same passkey.
    pub signer: &'a SigningSeedHex,
    pub keyring_id: &'a KeyringId,
    /// The source's keyring logs; only the named keyring's is read.
    pub keyring_logs: &'a [ProviderKeyringLogEvents],
    pub directory: &'a KeyringDirectory,
}

/// Which keyring is in use once the keyring is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum AddedKeyringSelection {
    /// No keyring was in use, so the added one is.
    InUse,
    /// The keyring in use stays selected; the user switches in Keyrings.
    BesideKeyringInUse,
}

/// What adding the keyring changes on this browser.
#[derive(Debug)]
pub struct PasskeyKeyringAdded {
    /// The keyring's control log as the source holds it, verified.
    pub log: KeyringControlLog,
    /// This browser's directory with the keyring added.
    pub directory: KeyringDirectory,
    /// The keyring's vaults whose current key the passkey's app key opens.
    pub vaults: Vec<StoreId>,
    pub selection: AddedKeyringSelection,
}

impl PasskeyKeyringAddition<'_> {
    /// Decide the addition. The directory passed in is never changed; a
    /// refusal leaves nothing to write.
    pub fn add(self) -> VaultResult<PasskeyKeyringAdded> {
        RestorableKeyring::try_from(self)?.install()
    }
}

/// Only an active member with the listed signer can reach installation.
/// The seed and the untrusted provider bytes do not cross this boundary.
struct RestorableKeyring<'a> {
    directory: &'a KeyringDirectory,
    app_key: &'a AppKey,
    log: KeyringControlLog,
    state: KeyringControlState,
}

impl<'a> TryFrom<PasskeyKeyringAddition<'a>> for RestorableKeyring<'a> {
    type Error = VaultError;

    fn try_from(request: PasskeyKeyringAddition<'a>) -> VaultResult<Self> {
        let listed = request
            .keyring_logs
            .iter()
            .find(|listed| &listed.keyring_id == request.keyring_id)
            .filter(|listed| !listed.events.is_empty())
            .ok_or(MultiDeviceError::KeyringNotFound)?;
        let log = KeyringControlLog::from(request.keyring_id.clone())
            .union_storage_bytes(&listed.events)
            .map_err(|rejection| rejection.cause)?;
        let state = KeyringControlState::project(&log)?;
        let app_id = request.app_key.app_id();
        let member = match ReplicatedKeyringStanding::of(&state, app_id) {
            ReplicatedKeyringStanding::ActiveMember => state
                .member(app_id)
                .ok_or(MultiDeviceError::KeyringNotFound),
            ReplicatedKeyringStanding::Revoked => Err(MultiDeviceError::AppKeyRevokedFromKeyring),
            ReplicatedKeyringStanding::PendingJoin | ReplicatedKeyringStanding::NotListed => {
                Err(MultiDeviceError::AppKeyNotKeyringMember)
            }
        }?;
        // A member whose signer the passkey does not derive could not sign
        // here, so it is not added.
        let signer = DeviceSigningPublicKey::try_from(request.signer).map_err(EventError::from)?;
        if member.keys.signing_public_key != signer {
            return Err(MultiDeviceError::PasskeySignerNotListed.into());
        }
        match &member.kind {
            KeyringMemberKind::App { .. }
                if member.keys.encryption_public_key == request.app_key.public_key() =>
            {
                Ok(Self {
                    directory: request.directory,
                    app_key: request.app_key,
                    log,
                    state,
                })
            }
            KeyringMemberKind::App { .. } | KeyringMemberKind::Recovery(_) => {
                Err(MultiDeviceError::AppKeyNotKeyringMember.into())
            }
        }
    }
}

impl RestorableKeyring<'_> {
    fn install(self) -> VaultResult<PasskeyKeyringAdded> {
        let Self {
            directory: existing,
            app_key,
            log,
            state,
        } = self;
        let name = match &state.public_name {
            KeyringPublicName::Published(name) => ProviderDisplayName::from(name),
            KeyringPublicName::Unpublished => app_key.open_keyring_name(&state.sealed_name)?,
        };
        let label = match name {
            blank if blank.is_blank() => KeyringWords::of(log.keyring_id()).into(),
            name => name,
        };
        let projection = ReplicatedMembershipRequest {
            state: &state,
            app_key,
        }
        .project()?;
        let vaults = projection
            .own_grants
            .iter()
            .map(|grant| grant.store_id.clone())
            .collect();
        let directory = existing
            .clone()
            .add_replicated_keyring(&ReplicatedKeyringAddition {
                label,
                membership: ReplicatedKeyringMembership {
                    public_name: &state.public_name,
                    keyring_id: log.keyring_id(),
                    app_key,
                    members: projection.members,
                    revoked: projection.revoked,
                    own_grants: projection.own_grants,
                    removed_vaults: projection.removed_vaults,
                },
            })
            .map_err(MultiDeviceError::from)?;
        let selection = match existing.selection() {
            KeyringSelection::Empty => AddedKeyringSelection::InUse,
            KeyringSelection::Selected(_) => AddedKeyringSelection::BesideKeyringInUse,
        };
        Ok(PasskeyKeyringAdded {
            log,
            directory,
            vaults,
            selection,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EventId, IsoTimestamp, KeyringCreation, KeyringEvent, KeyringEventSigning,
        KeyringGenesisRequest, KeyringMemberKeys, KeyringNaming, KeyringVaultKeyOpening,
        KeyringVaultRegistration, MemberLabel, MemberLabelState, OpenedVaultDek,
        PasskeyDeviceProtectionMode, PasskeyMemberSigner, PasskeyRegistration,
        PasskeyRegistrationInput, SigningIdentity, VaultKeys, WebAuthnCredentialId,
        WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
    };

    /// The laptop's passkey: its app key and the signer it derives.
    struct LaptopPasskey {
        app_key: AppKey,
        signer: SigningSeedHex,
    }

    impl LaptopPasskey {
        fn new() -> anyhow::Result<Self> {
            let material = PasskeyRegistration::from(PasskeyRegistrationInput {
                credential_id: &WebAuthnCredentialId::try_from(vec![7; 48])?,
                user_handle: &WebAuthnUserHandle::try_from(vec![8; 32])?,
                prf_input: &WebAuthnPrfInput::deterministic(),
                mode: PasskeyDeviceProtectionMode::Standard,
            })
            .complete(&WebAuthnPrfOutput::try_from(vec![10; 32])?)?;
            let PasskeyMemberSigner::Derived(signer) = material.signer().clone() else {
                anyhow::bail!("a passkey-derived app key derives its signer");
            };
            Ok(Self {
                app_key: AppKey::try_from(material.identity_secret())?,
                signer,
            })
        }
    }

    /// How the provider's keyring was founded by the laptop.
    struct Founding<'a> {
        /// The seed the founder signed with.
        signer: &'a SigningSeedHex,
        name: Option<&'a str>,
    }

    /// A keyring on a provider, founded by the laptop, with one vault.
    struct ProviderKeyring {
        keyring_id: KeyringId,
        store_id: StoreId,
        keys: VaultKeys,
        keyring_logs: Vec<ProviderKeyringLogEvents>,
    }

    impl ProviderKeyring {
        fn new(laptop: &LaptopPasskey, founding: &Founding<'_>) -> anyhow::Result<Self> {
            let signer = SigningIdentity::try_from(founding.signer)?;
            let at = IsoTimestamp::parse("2026-10-27T17:28:00Z")?;
            let signing = KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: &at,
            };
            let keyring_id = KeyringId::generate()?;
            let store_id = StoreId::generate()?;
            let keys = VaultKeys::generate()?;
            let epoch = EventId::from_sha256_hex(
                nook_auth2::Sha256Hex::from_trusted("1".repeat(64)).as_str(),
            )?;
            let log = KeyringControlLog::from(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: KeyringMemberKeys {
                        app_id: laptop.app_key.app_id().clone(),
                        encryption_public_key: laptop.app_key.public_key(),
                        signing_public_key: (&signer).into(),
                        label: MemberLabel::from("Laptop".to_owned()),
                    },
                    signing: KeyringEventSigning {
                        signing_key: signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let state = KeyringControlState::project(&log)?;
            let mut operations =
                vec![
                    state.vault_registration_operation(KeyringVaultRegistration {
                        dek: OpenedVaultDek {
                            store_id: &store_id,
                            key_epoch: &epoch,
                            keys: &keys,
                        },
                    })?,
                ];
            if let Some(name) = founding.name {
                operations.push(state.naming_operation(&KeyringNaming {
                    name,
                    joining: None,
                })?);
            }
            let log = log
                .clone()
                .insert(log.build_append(operations, &signing)?)?
                .log;
            Ok(Self {
                keyring_logs: vec![ProviderKeyringLogEvents {
                    keyring_id: keyring_id.clone(),
                    events: log
                        .storage_bytes()?
                        .into_iter()
                        .map(|(_, bytes)| bytes)
                        .collect(),
                }],
                keyring_id,
                store_id,
                keys,
            })
        }

        fn add_to(
            &self,
            directory: &KeyringDirectory,
            passkey: &LaptopPasskey,
        ) -> VaultResult<PasskeyKeyringAdded> {
            PasskeyKeyringAddition {
                app_key: &passkey.app_key,
                signer: &passkey.signer,
                keyring_id: &self.keyring_id,
                keyring_logs: &self.keyring_logs,
                directory,
            }
            .add()
        }
    }

    /// The laptop's keyring named "Family", founded with its passkey signer.
    fn family(laptop: &LaptopPasskey) -> anyhow::Result<ProviderKeyring> {
        ProviderKeyring::new(
            laptop,
            &Founding {
                signer: &laptop.signer,
                name: Some("Family"),
            },
        )
    }

    /// This browser with the "Personal" keyring in use.
    fn browser_with_personal() -> anyhow::Result<(KeyringDirectory, KeyringId)> {
        let created = KeyringDirectory::empty().create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &AppKey::generate(),
            member_label: MemberLabelState::Unnamed,
        })?;
        Ok((created.directory, created.keyring_id))
    }

    #[test]
    fn a_member_passkey_adds_its_keyring_beside_the_one_in_use_under_its_original_id()
    -> anyhow::Result<()> {
        let laptop = LaptopPasskey::new()?;
        let family = family(&laptop)?;
        let (browser, personal) = browser_with_personal()?;

        let added = family.add_to(&browser, &laptop)?;

        assert_eq!(added.selection, AddedKeyringSelection::BesideKeyringInUse);
        assert_eq!(added.directory.selected()?.keyring_id, personal);
        let record = added
            .directory
            .keyrings()
            .iter()
            .find(|record| record.keyring_id == family.keyring_id)
            .ok_or_else(|| anyhow::anyhow!("the keyring keeps its original id"))?;
        assert_eq!(record.label, "Family");
        let [vault] = added.vaults.as_slice() else {
            anyhow::bail!("the keyring keeps one vault");
        };
        assert_eq!(vault, &family.store_id);
        assert_eq!(
            added.directory.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &laptop.app_key,
                store_id: family.store_id.clone(),
            })?,
            family.keys
        );
        assert!(!added.log.is_empty());
        assert!(matches!(
            family.add_to(&added.directory, &laptop),
            Err(VaultError::MultiDevice(
                MultiDeviceError::ReplicatedKeyringAlreadyLocal
            ))
        ));
        Ok(())
    }

    #[test]
    fn a_passkey_that_is_not_a_member_adds_nothing() -> anyhow::Result<()> {
        let family = family(&LaptopPasskey::new()?)?;
        let (browser, _) = browser_with_personal()?;
        let before = browser.clone();
        let stranger = LaptopPasskey {
            app_key: AppKey::generate(),
            signer: SigningIdentity::generate()?.1,
        };

        let refused = family.add_to(&browser, &stranger);

        assert!(matches!(
            refused,
            Err(VaultError::MultiDevice(
                MultiDeviceError::AppKeyNotKeyringMember
            ))
        ));
        let elsewhere = ProviderKeyring {
            keyring_id: KeyringId::generate()?,
            store_id: family.store_id.clone(),
            keys: family.keys.clone(),
            keyring_logs: family.keyring_logs.clone(),
        }
        .add_to(&browser, &LaptopPasskey::new()?);
        assert!(matches!(
            elsewhere,
            Err(VaultError::MultiDevice(MultiDeviceError::KeyringNotFound))
        ));
        assert_eq!(browser, before);
        Ok(())
    }

    #[test]
    fn a_missing_keyring_error_does_not_repeat_the_stored_identifier() -> anyhow::Result<()> {
        let laptop = LaptopPasskey::new()?;
        let keyring_id = serde_json::from_str(r#""private-keyring-id""#)?;
        let request = PasskeyKeyringAddition {
            app_key: &laptop.app_key,
            signer: &laptop.signer,
            keyring_id: &keyring_id,
            keyring_logs: &[],
            directory: &KeyringDirectory::empty(),
        };
        let Err(failure @ VaultError::MultiDevice(MultiDeviceError::KeyringNotFound)) =
            request.add()
        else {
            anyhow::bail!("missing keyring must be refused");
        };
        assert!(!format!("{failure} {failure:?}").contains("private-keyring-id"));
        Ok(())
    }

    #[test]
    fn a_member_whose_listed_signer_was_not_passkey_derived_cannot_be_added() -> anyhow::Result<()>
    {
        let laptop = LaptopPasskey::new()?;
        let installation_signer = SigningIdentity::generate()?.1;
        let earlier = ProviderKeyring::new(
            &laptop,
            &Founding {
                signer: &installation_signer,
                name: Some("Family"),
            },
        )?;
        let (browser, _) = browser_with_personal()?;

        let refused = earlier.add_to(&browser, &laptop);

        assert!(matches!(
            refused,
            Err(VaultError::MultiDevice(
                MultiDeviceError::PasskeySignerNotListed
            ))
        ));
        Ok(())
    }

    #[test]
    fn the_keyring_added_to_an_empty_browser_is_the_one_in_use_and_named_by_its_words()
    -> anyhow::Result<()> {
        let laptop = LaptopPasskey::new()?;
        let unnamed = ProviderKeyring::new(
            &laptop,
            &Founding {
                signer: &laptop.signer,
                name: None,
            },
        )?;

        let added = unnamed.add_to(&KeyringDirectory::empty(), &laptop)?;

        assert_eq!(added.selection, AddedKeyringSelection::InUse);
        let selected = added.directory.selected()?;
        assert_eq!(selected.keyring_id, unnamed.keyring_id);
        assert_eq!(
            selected.label,
            KeyringWords::of(&unnamed.keyring_id).words().join(" ")
        );
        Ok(())
    }
}
