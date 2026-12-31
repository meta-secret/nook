//! Keyring recovery passphrases between the keyring control log and the
//! devices that add and use them.
//!
//! A member's device adds one: it generates the words and the recovery
//! member's keys, shows the words once, and records the member only after
//! the words are typed back. A new device uses one: it unseals the recovery
//! member's keys with the typed words, opens every vault with them, and signs
//! the approval of its own fresh app key as the recovery member. Words,
//! recovery keys, and DEKs stay here.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::fmt;

use nook_auth2::{
    AdoptedKeyringLabel, AppId, AppKey, IsoTimestamp, KeyringPublicName, MemberLabel,
    RecoveryPassphraseError, RecoveryPhrase, RecoverySecret, RecoveryStrength, TypedRecoveryWords,
};
use nook_event_log::{
    EventError, KeyringControlLog, KeyringControlOperation, KeyringControlState, KeyringEvent,
    KeyringEventInsertStatus, KeyringEventSigning, KeyringMemberKeys, KeyringNaming,
    KeyringRecoveryAddition, KeyringRecoveryApproval, SigningIdentity,
};
use secrecy::SecretString;
use zeroize::ZeroizeOnDrop;

use super::keyring_join::KeyringJoinProgress;
use super::opened_keyring_vaults::OpenedKeyringVaults;
use crate::errors::VaultResult;

/// The member keys a recovery secret publishes, under its label.
struct RecoveryMemberKeys<'a> {
    secret: &'a RecoverySecret,
    label: &'a MemberLabel,
}

impl TryFrom<RecoveryMemberKeys<'_>> for KeyringMemberKeys {
    type Error = crate::VaultError;

    fn try_from(member: RecoveryMemberKeys<'_>) -> VaultResult<Self> {
        let signing_public_key =
            nook_auth2::DeviceSigningPublicKey::try_from(member.secret.signing_seed())
                .map_err(EventError::from)?;
        Ok(Self {
            app_id: member.secret.app_key().app_id().clone(),
            encryption_public_key: member.secret.app_key().public_key(),
            signing_public_key,
            label: member.label.clone(),
        })
    }
}

/// What a member chose for a new recovery passphrase.
pub struct RecoveryPassphraseStart<'a> {
    pub label: &'a str,
    pub strength: RecoveryStrength,
}

/// A recovery passphrase shown on a member's device and not yet recorded:
/// its words and its member's keys exist only in memory until the words are
/// typed back.
pub struct PendingRecoveryPassphrase {
    label: MemberLabel,
    phrase: RecoveryPhrase,
    secret: RecoverySecret,
}

/// Named values a member's device needs to record a confirmed passphrase.
pub struct RecoveryPassphraseRecording<'a> {
    pub state: &'a KeyringControlState,
    /// The adding member's app key, which opens every vault to wrap it.
    pub adder: &'a AppKey,
}

impl PendingRecoveryPassphrase {
    /// Generate the words and the recovery member's keys. A blank label is
    /// refused.
    pub fn begin(start: &RecoveryPassphraseStart<'_>) -> VaultResult<Self> {
        let label = match start.label.trim() {
            "" => return Err(RecoveryPassphraseError::LabelRequired.into()),
            label => MemberLabel::from(label.to_owned()),
        };
        Ok(Self {
            label,
            phrase: RecoveryPhrase::generate(start.strength)?,
            secret: RecoverySecret::generate()?,
        })
    }

    /// The single phrase shown during enrollment. The recovery secret is
    /// always sealed with the canonical words, independent of presentation.
    #[must_use]
    pub fn display(&self) -> SecretString {
        self.words().join("-").into()
    }

    /// The individual words in their original order.
    #[must_use]
    pub fn words(&self) -> Vec<&'static str> {
        self.phrase.words()
    }

    /// Check the words typed back. Until they match, nothing is recorded.
    pub fn confirm(&self, typed: &TypedRecoveryWords) -> Result<(), RecoveryPassphraseError> {
        self.phrase.confirm(typed)
    }

    /// The operations that record this passphrase: the recovery member with
    /// its keys sealed under the words, and every vault's current DEK wrapped
    /// to it. The adding member must open every vault.
    pub fn recording(
        &self,
        recording: &RecoveryPassphraseRecording<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let vaults = OpenedKeyringVaults::open(recording.state, recording.adder)?;
        let member = KeyringMemberKeys::try_from(RecoveryMemberKeys {
            secret: &self.secret,
            label: &self.label,
        })?;
        Ok(recording
            .state
            .recovery_addition_operations(&KeyringRecoveryAddition {
                member: &member,
                sealed_secret: &self.secret.seal(&self.phrase)?,
                strength: self.phrase.strength(),
                vaults: &Vec::from(&vaults),
            })?)
    }
}

/// Named values a new device needs to approve its own app key with a
/// recovery passphrase.
pub struct RecoveryPassphraseUse<'a> {
    /// The keyring's log, as the provider holds it.
    pub log: &'a KeyringControlLog,
    /// The recovery passphrase chosen by its label.
    pub recovery: &'a AppId,
    pub typed: &'a TypedRecoveryWords,
    /// The new device's fresh app key.
    pub member: &'a KeyringMemberKeys,
    /// The new device's own event signer, which re-seals the keyring's name.
    pub device_signer: &'a SigningIdentity,
    pub created_at: &'a IsoTimestamp,
}

/// The keyring's name, as the recovery passphrase opened it.
#[derive(Clone, PartialEq, Eq, ZeroizeOnDrop)]
pub struct RecoveredKeyringName(String);

impl fmt::Debug for RecoveredKeyringName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecoveredKeyringName([REDACTED])")
    }
}

/// The keyring's name as the recovery passphrase opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveredKeyringLabel {
    Named(RecoveredKeyringName),
    /// No sealed name needs to be carried to the new device.
    Unnamed,
}

/// What a recovery writes to the keyring's log, in order.
#[derive(Debug, Clone)]
pub enum RecoveredKeyring {
    /// The keyring has a name: the recovery member's approval of the new
    /// app key, then the new app key's naming that re-seals the name to
    /// every member, itself included, so it reads the name with every other
    /// device lost.
    Named {
        approval: KeyringEvent,
        naming: Box<KeyringEvent>,
        name: RecoveredKeyringName,
    },
    /// No member named the keyring: the approval alone.
    Unnamed { approval: KeyringEvent },
    /// This device's app key already is a member, as when it joined with a
    /// passkey before: the words opened the passphrase, and nothing is
    /// written.
    AlreadyMember { label: RecoveredKeyringLabel },
}

impl<'a> From<&'a RecoveredKeyring> for Vec<&'a KeyringEvent> {
    /// The events to write, in causal order.
    fn from(recovered: &'a RecoveredKeyring) -> Self {
        match recovered {
            RecoveredKeyring::Named {
                approval, naming, ..
            } => vec![approval, naming],
            RecoveredKeyring::Unnamed { approval } => vec![approval],
            RecoveredKeyring::AlreadyMember { .. } => Vec::new(),
        }
    }
}

impl<'a> From<&'a RecoveredKeyring> for AdoptedKeyringLabel<'a> {
    /// The local keyring's name once the device joins: the keyring's own
    /// name when it has one.
    fn from(recovered: &'a RecoveredKeyring) -> Self {
        match recovered {
            RecoveredKeyring::Named {
                name: RecoveredKeyringName(name),
                ..
            }
            | RecoveredKeyring::AlreadyMember {
                label: RecoveredKeyringLabel::Named(RecoveredKeyringName(name)),
            } => Self::Invited(name),
            RecoveredKeyring::Unnamed { .. }
            | RecoveredKeyring::AlreadyMember {
                label: RecoveredKeyringLabel::Unnamed,
            } => Self::Kept,
        }
    }
}

/// An event that must apply to the log it extends.
struct AppliedAppend<'a> {
    log: &'a KeyringControlLog,
    event: &'a KeyringEvent,
}

impl AppliedAppend<'_> {
    fn insert(&self) -> VaultResult<KeyringControlLog> {
        let inserted = self
            .log
            .clone()
            .insert(self.event.clone())
            .map_err(|rejection| rejection.cause)?;
        match inserted.status {
            KeyringEventInsertStatus::Applied => Ok(inserted.log),
            KeyringEventInsertStatus::Pending { .. }
            | KeyringEventInsertStatus::Quarantined { .. }
            | KeyringEventInsertStatus::Duplicate => Err(EventError::KeyringControlInvalid(
                format!("the recovery event did not apply: {:?}", inserted.status),
            )
            .into()),
        }
    }
}

impl RecoveryPassphraseUse<'_> {
    /// Check the typed words against the list, unseal the recovery member's
    /// keys with them, open every vault, and sign the approval of the new app
    /// key as the recovery member. When the keyring is named, the recovery
    /// member opens the name and the new app key re-seals it to every member.
    /// When the new app key already is a member, the checked words write
    /// nothing. Wrong words fail closed with
    /// [`RecoveryPassphraseError::WrongWords`]; every event must apply to the
    /// log.
    pub fn approval(&self) -> VaultResult<RecoveredKeyring> {
        let state = KeyringControlState::project(self.log)?;
        let (member, recovery) = state.recovery_member(self.recovery).ok_or_else(|| {
            EventError::KeyringControlInvalid(format!(
                "{} is not a recovery passphrase of this keyring",
                self.recovery
            ))
        })?;
        let phrase = RecoveryPhrase::parse(self.typed, recovery.strength)?;
        let secret = recovery.sealed_secret.unseal(&phrase)?;
        let signer = SigningIdentity::from_seed_hex_stored(secret.signing_seed().as_str())?;
        if secret.app_key().app_id() != &member.keys.app_id
            || crate::DeviceSigningPublicKey::from(&signer) != member.keys.signing_public_key
        {
            return Err(RecoveryPassphraseError::Unreadable(
                "the sealed keys are not this recovery passphrase's".to_owned(),
            )
            .into());
        }
        let label = RecoveryNameOpening {
            state: &state,
            recovery: self.recovery,
            secret: &secret,
        }
        .label()?;
        if KeyringJoinProgress::of(&state, &self.member.app_id) == KeyringJoinProgress::Approved {
            return Ok(RecoveredKeyring::AlreadyMember { label });
        }
        let vaults = OpenedKeyringVaults::open(&state, secret.app_key())?;
        let operation = state.recovery_approval_operation(&KeyringRecoveryApproval {
            recovery: self.recovery,
            member: self.member,
            vaults: &Vec::from(&vaults),
        })?;
        let approval = self.log.build_append(
            vec![operation],
            &KeyringEventSigning {
                signing_key: signer.signing_key(),
                created_at: self.created_at,
            },
        )?;
        let approved = AppliedAppend {
            log: self.log,
            event: &approval,
        }
        .insert()?;
        let RecoveredKeyringLabel::Named(name) = label else {
            return Ok(RecoveredKeyring::Unnamed { approval });
        };
        let RecoveredKeyringName(text) = &name;
        let naming = approved.build_append(
            vec![
                KeyringControlState::project(&approved)?.naming_operation(&KeyringNaming {
                    name: text,
                    joining: None,
                })?,
            ],
            &KeyringEventSigning {
                signing_key: self.device_signer.signing_key(),
                created_at: self.created_at,
            },
        )?;
        AppliedAppend {
            log: &approved,
            event: &naming,
        }
        .insert()?;
        Ok(RecoveredKeyring::Named {
            approval,
            naming: Box::new(naming),
            name,
        })
    }
}

/// The recovery member opens the keyring's name sealed to it.
struct RecoveryNameOpening<'a> {
    state: &'a KeyringControlState,
    recovery: &'a AppId,
    secret: &'a RecoverySecret,
}

impl RecoveryNameOpening<'_> {
    fn label(&self) -> VaultResult<RecoveredKeyringLabel> {
        if let KeyringPublicName::Published(_) = self.state.public_name {
            return Ok(RecoveredKeyringLabel::Unnamed);
        }
        let Some(sealed) = self.state.sealed_name_for(self.recovery) else {
            return Ok(RecoveredKeyringLabel::Unnamed);
        };
        Ok(
            match self.secret.app_key().open_utf8(sealed)?.as_str().trim() {
                "" => RecoveredKeyringLabel::Unnamed,
                name => RecoveredKeyringLabel::Named(RecoveredKeyringName(name.to_owned())),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]

    use super::*;
    use crate::VaultError;
    use crate::{
        KeyringGenesisRequest, KeyringRecoveryPassphraseView, KeyringVaultRegistration,
        ProviderKeyringLogEvents, VaultHolderRotation, VaultRevokedHolders,
    };
    use nook_auth2::KeyringId;
    use nook_auth2::{StoreId, VaultKeys};
    use nook_event_log::KeyringMemberApprover;
    use nook_event_log::{EventId, KeyringVaultDekLookup, OpenedVaultDek};
    use secrecy::ExposeSecret;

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

        fn keys(&self, label: &str) -> KeyringMemberKeys {
            KeyringMemberKeys {
                app_id: self.app.app_id().clone(),
                encryption_public_key: self.app.public_key(),
                signing_public_key: (&self.signer).into(),
                label: MemberLabel::from(label.to_owned()),
            }
        }
    }

    /// A keyring with two vaults, founded by one laptop.
    struct Keyring {
        laptop: Device,
        at: IsoTimestamp,
        vaults: Vec<(StoreId, VaultKeys)>,
        log: KeyringControlLog,
    }

    impl Keyring {
        fn founded() -> anyhow::Result<Self> {
            let laptop = Device::new()?;
            let at = IsoTimestamp::from_trusted("2026-11-05T00:00:00Z".to_owned());
            let keyring_id = KeyringId::generate()?;
            let log = KeyringControlLog::from(keyring_id.clone())
                .insert(KeyringEvent::genesis(KeyringGenesisRequest {
                    keyring_id: &keyring_id,
                    founder: laptop.keys("Laptop"),
                    signing: KeyringEventSigning {
                        signing_key: laptop.signer.signing_key(),
                        created_at: &at,
                    },
                })?)?
                .log;
            let keyring = Self {
                laptop,
                at,
                vaults: Vec::new(),
                log,
            };
            keyring.register_vault()?.register_vault()
        }

        fn state(&self) -> anyhow::Result<KeyringControlState> {
            Ok(KeyringControlState::project(&self.log)?)
        }

        fn append(mut self, operations: Vec<KeyringControlOperation>) -> anyhow::Result<Self> {
            let event = self.log.build_append(
                operations,
                &KeyringEventSigning {
                    signing_key: self.laptop.signer.signing_key(),
                    created_at: &self.at,
                },
            )?;
            let inserted = self.log.clone().insert(event)?;
            assert_eq!(inserted.status, KeyringEventInsertStatus::Applied);
            self.log = inserted.log;
            Ok(self)
        }

        fn register_vault(mut self) -> anyhow::Result<Self> {
            let store_id = StoreId::generate()?;
            let keys = VaultKeys::generate()?;
            let key_epoch = epoch(store_id.as_str())?;
            let register =
                self.state()?
                    .vault_registration_operation(KeyringVaultRegistration {
                        dek: OpenedVaultDek {
                            store_id: &store_id,
                            key_epoch: &key_epoch,
                            keys: &keys,
                        },
                    })?;
            self.vaults.push((store_id, keys));
            self.append(vec![register])
        }

        /// The laptop adds a passphrase once its words are typed back.
        fn add_passphrase(self, label: &str) -> anyhow::Result<(Self, PendingRecoveryPassphrase)> {
            let pending = PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
                label,
                strength: RecoveryStrength::Standard,
            })?;
            pending.confirm(&typed(&pending.words().join(" ")))?;
            let operations = pending.recording(&RecoveryPassphraseRecording {
                state: &self.state()?,
                adder: &self.laptop.app,
            })?;
            Ok((self.append(operations)?, pending))
        }

        /// The provider's copy of the log, as a new device reads it.
        fn on_provider(&self) -> anyhow::Result<KeyringControlLog> {
            let events = ProviderKeyringLogEvents {
                keyring_id: self.log.keyring_id().clone(),
                events: self
                    .log
                    .storage_bytes()?
                    .into_iter()
                    .map(|(_, bytes)| bytes)
                    .collect(),
            };
            Ok(KeyringControlLog::from(events.keyring_id)
                .union_storage_bytes(&events.events)
                .map_err(|rejection| rejection.cause)?)
        }

        fn passphrase_id(&self, label: &str) -> anyhow::Result<AppId> {
            self.state()?
                .recovery_members()
                .map(KeyringRecoveryPassphraseView::from)
                .find(|listed| listed.label == label)
                .map(|listed| AppId::parse(&listed.id))
                .transpose()?
                .ok_or_else(|| anyhow::anyhow!("the keyring lists {label}"))
        }
    }

    fn typed(text: &str) -> TypedRecoveryWords {
        TypedRecoveryWords::from(text.to_owned())
    }

    fn epoch(seed: &str) -> anyhow::Result<EventId> {
        Ok(EventId::from_sha256_hex(&hex::encode(
            <sha2::Sha256 as sha2::Digest>::digest(seed.as_bytes()),
        ))?)
    }

    #[test]
    fn a_passphrase_is_recorded_only_after_its_words_are_typed_back() -> anyhow::Result<()> {
        let keyring = Keyring::founded()?;
        assert!(matches!(
            PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
                label: "  ",
                strength: RecoveryStrength::High,
            }),
            Err(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::LabelRequired
            ))
        ));
        let pending = PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
            label: " Paper in the safe ",
            strength: RecoveryStrength::High,
        })?;
        let words = pending.words();
        assert_eq!(words.len(), 5);
        // Other list words, a slip, or a missing word are refused.
        let other = RecoveryPhrase::generate(RecoveryStrength::High)?;
        assert!(matches!(
            pending.confirm(&typed(&other.words().join(" "))),
            Err(RecoveryPassphraseError::NotTheShownWords)
        ));
        assert!(matches!(
            pending.confirm(&typed(&format!("{} qzqzq", words.join(" ")))),
            Err(RecoveryPassphraseError::UnknownWords(_))
        ));
        assert!(matches!(
            pending.confirm(&typed(
                &words.iter().skip(1).copied().collect::<Vec<_>>().join(" ")
            )),
            Err(RecoveryPassphraseError::WordCount { .. })
        ));
        let display = pending.display();
        assert!(display.expose_secret().split('-').eq(words.iter().copied()));
        pending.confirm(&typed(&words.join(" ")))?;
        pending.confirm(&typed(&display.expose_secret().to_uppercase()))?;

        let operations = pending.recording(&RecoveryPassphraseRecording {
            state: &keyring.state()?,
            adder: &keyring.laptop.app,
        })?;
        let keyring = keyring.append(operations)?;
        let listed = keyring
            .state()?
            .recovery_members()
            .map(KeyringRecoveryPassphraseView::from)
            .collect::<Vec<_>>();
        let [passphrase] = listed.as_slice() else {
            anyhow::bail!("the keyring lists one passphrase");
        };
        assert_eq!(passphrase.label, "Paper in the safe");
        assert_eq!(passphrase.strength, RecoveryStrength::High);
        // The log holds neither the words nor the recovery keys in the clear.
        for (_, bytes) in keyring.log.storage_bytes()? {
            let text = String::from_utf8(Vec::from(bytes))?;
            for word in &words {
                assert!(!text.contains(&format!(" {word} ")));
            }
            assert!(!text.contains("AGE-SECRET-KEY"));
        }
        Ok(())
    }

    #[test]
    fn a_new_device_recovers_the_keyring_and_opens_every_vault() -> anyhow::Result<()> {
        let (keyring, pending) = Keyring::founded()?.add_passphrase("Paper in the safe")?;
        // A vault registered after the passphrase reaches it too.
        let keyring = keyring.register_vault()?;
        let recovery = keyring.passphrase_id("Paper in the safe")?;
        // The laptop names the keyring; the name is sealed to every member,
        // the passphrase included.
        let naming = keyring.state()?.naming_operation(&KeyringNaming {
            name: "Personal",
            joining: None,
        })?;
        let keyring = keyring.append(vec![naming])?;

        // Every device is lost; a new one reads the log from the provider.
        let provider_log = keyring.on_provider()?;
        let phone = Device::new()?;
        let recovered = RecoveryPassphraseUse {
            log: &provider_log,
            recovery: &recovery,
            typed: &typed(&pending.words().concat()),
            member: &phone.keys("Phone"),
            device_signer: &phone.signer,
            created_at: &keyring.at,
        }
        .approval()?;
        let RecoveredKeyring::Named { name, .. } = &recovered else {
            anyhow::bail!("the named keyring is recovered with its name");
        };
        assert_eq!(name, &RecoveredKeyringName("Personal".to_owned()));
        let recovered = Vec::from(&recovered)
            .into_iter()
            .try_fold(provider_log, |log, event| {
                log.insert(event.clone()).map(|inserted| inserted.log)
            })?;
        let state = KeyringControlState::project(&recovered)?;
        // The phone reads the name with every other device lost.
        let sealed = state
            .sealed_name_for(phone.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the name is sealed to the phone"))?;
        assert_eq!(phone.app.open_utf8(sealed)?.as_str(), "Personal");
        assert_eq!(state.vaults.len(), 3);
        let opened = OpenedKeyringVaults::open(&state, &phone.app)?;
        let opened = opened.vaults();
        for (store_id, keys) in &keyring.vaults {
            let vault = opened
                .iter()
                .find(|vault| &vault.store_id == store_id)
                .ok_or_else(|| anyhow::anyhow!("the phone opens {store_id}"))?;
            assert_eq!(&vault.keys, keys);
        }
        let member = state
            .member(phone.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the phone is a member"))?;
        assert_eq!(
            member.approved_by,
            KeyringMemberApprover::RecoveryPassphrase {
                app_id: recovery.clone(),
                label: MemberLabel::from("Paper in the safe".to_owned()),
            }
        );
        // Two devices now: the lost laptop and the phone. The passphrase is none.
        assert_eq!(state.device_members().count(), 2);
        assert!(state.recovery_member(&recovery).is_some());
        Ok(())
    }

    #[test]
    fn wrong_words_fail_closed_and_add_nothing() -> anyhow::Result<()> {
        let (keyring, pending) = Keyring::founded()?.add_passphrase("Paper in the safe")?;
        let recovery = keyring.passphrase_id("Paper in the safe")?;
        let provider_log = keyring.on_provider()?;
        let phone = Device::new()?;
        let attempt = |words: &str| {
            RecoveryPassphraseUse {
                log: &provider_log,
                recovery: &recovery,
                typed: &typed(words),
                member: &phone.keys("Phone"),
                device_signer: &phone.signer,
                created_at: &keyring.at,
            }
            .approval()
        };
        let other = RecoveryPhrase::generate(RecoveryStrength::Standard)?;
        assert!(matches!(
            attempt(&other.words().join(" ")),
            Err(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::WrongWords
            ))
        ));
        // Words outside the list and a wrong count are refused before scrypt.
        let words = pending.words();
        assert!(matches!(
            attempt(&format!("qzqzq {}", words.iter().skip(1).copied().collect::<Vec<_>>().join(" "))),
            Err(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::UnknownWords(unknown)
            )) if unknown.iter().map(|word| u32::from(word.position)).collect::<Vec<_>>() == vec![0]
        ));
        assert!(matches!(
            attempt(&format!("{} {}", words.join(" "), words.join(" "))),
            Err(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::WordCount { .. }
            ))
        ));
        // An app key is no recovery passphrase.
        assert!(
            RecoveryPassphraseUse {
                log: &provider_log,
                recovery: keyring.laptop.app.app_id(),
                typed: &typed(&words.join(" ")),
                member: &phone.keys("Phone"),
                device_signer: &phone.signer,
                created_at: &keyring.at,
            }
            .approval()
            .is_err()
        );
        assert!(
            KeyringControlState::project(&provider_log)?
                .member(phone.app.app_id())
                .is_none()
        );
        // The right words recover an unnamed keyring with the approval alone.
        assert!(matches!(
            attempt(&words.join(" "))?,
            RecoveredKeyring::Unnamed { .. }
        ));
        Ok(())
    }

    #[test]
    fn a_device_that_already_is_a_member_recovers_with_its_words_and_writes_nothing()
    -> anyhow::Result<()> {
        let (keyring, pending) = Keyring::founded()?.add_passphrase("Paper in the safe")?;
        let recovery = keyring.passphrase_id("Paper in the safe")?;
        let naming = keyring.state()?.naming_operation(&KeyringNaming {
            name: "Personal",
            joining: None,
        })?;
        let keyring = keyring.append(vec![naming])?;
        // The laptop's app key already is a member, as after a passkey join.
        let provider_log = keyring.on_provider()?;
        let attempt = |words: &str| {
            RecoveryPassphraseUse {
                log: &provider_log,
                recovery: &recovery,
                typed: &typed(words),
                member: &keyring.laptop.keys("Laptop"),
                device_signer: &keyring.laptop.signer,
                created_at: &keyring.at,
            }
            .approval()
        };
        // Its words are still checked.
        let other = RecoveryPhrase::generate(RecoveryStrength::Standard)?;
        assert!(matches!(
            attempt(&other.words().join(" ")),
            Err(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::WrongWords
            ))
        ));
        let recovered = attempt(pending.display().expose_secret())?;
        let RecoveredKeyring::AlreadyMember { label } = &recovered else {
            anyhow::bail!("a member recovers without a new approval: {recovered:?}");
        };
        assert_eq!(
            label,
            &RecoveredKeyringLabel::Named(RecoveredKeyringName("Personal".to_owned()))
        );
        assert!(Vec::from(&recovered).is_empty());
        assert_eq!(
            AdoptedKeyringLabel::from(&recovered),
            AdoptedKeyringLabel::Invited("Personal")
        );
        Ok(())
    }

    #[test]
    fn removing_a_passphrase_rotates_every_vault_and_it_recovers_nothing_more() -> anyhow::Result<()>
    {
        let (keyring, pending) = Keyring::founded()?.add_passphrase("Paper in the safe")?;
        let (keyring, _drawer) = keyring.add_passphrase("Desk drawer")?;
        let recovery = keyring.passphrase_id("Paper in the safe")?;
        let remove = keyring.state()?.revocation_operation(&recovery)?;
        let mut keyring = keyring.append(vec![remove])?;
        let state = keyring.state()?;
        let remaining = state
            .recovery_members()
            .map(KeyringRecoveryPassphraseView::from);
        assert!(remaining.map(|view| view.label).eq(["Desk drawer"]));

        // Each vault is due to rotate: the removed passphrase still knows the
        // DEK of its current epoch, though it is on no vault roster.
        let vaults = state.vaults.clone();
        for vault in &vaults {
            assert_eq!(
                VaultRevokedHolders {
                    state: &state,
                    store_id: &vault.store_id,
                    key_epoch: &vault.current_key_epoch,
                }
                .rotation(),
                VaultHolderRotation::Due {
                    app_id: recovery.clone()
                }
            );
            // The vault rotates and rewraps its new epoch to the members left.
            let rotated = VaultKeys::generate()?;
            let rotated_epoch = epoch(&format!("rotated {}", vault.store_id))?;
            let rewrap = keyring.state()?.vault_rewrap_operation(&OpenedVaultDek {
                store_id: &vault.store_id,
                key_epoch: &rotated_epoch,
                keys: &rotated,
            })?;
            keyring = keyring.append(vec![rewrap])?;
            assert_eq!(
                VaultRevokedHolders {
                    state: &keyring.state()?,
                    store_id: &vault.store_id,
                    key_epoch: &rotated_epoch,
                }
                .rotation(),
                VaultHolderRotation::NotDue
            );
        }
        // The passphrase left holds every rotated DEK; the removed one holds
        // none and approves no device.
        let state = keyring.state()?;
        let drawer = keyring.passphrase_id("Desk drawer")?;
        for vault in &state.vaults {
            assert!(matches!(
                vault.current_dek_for(&drawer),
                KeyringVaultDekLookup::Granted(_)
            ));
            assert!(matches!(
                vault.current_dek_for(&recovery),
                KeyringVaultDekLookup::NotGranted
            ));
        }
        let phone = Device::new()?;
        assert!(
            RecoveryPassphraseUse {
                log: &keyring.on_provider()?,
                recovery: &recovery,
                typed: &typed(&pending.words().join(" ")),
                member: &phone.keys("Phone"),
                device_signer: &phone.signer,
                created_at: &keyring.at,
            }
            .approval()
            .is_err()
        );
        Ok(())
    }
}
