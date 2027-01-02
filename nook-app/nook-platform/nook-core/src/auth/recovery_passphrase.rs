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

pub use nook_auth2::SealableKeyringName as RecoveredKeyringName;
use nook_auth2::{
    AdoptedKeyringLabel, AppId, DeviceIdentityFailure, IsoTimestamp, KeyringPublicName,
    MultiDeviceError, RecoveryPassphraseError, RecoveryPhrase, RecoverySealError, RecoverySecret,
    TypedRecoveryWords,
};
use nook_event_log::{
    EventError, KeyringControlError, KeyringControlLog, KeyringControlState, KeyringEvent,
    KeyringEventInsertStatus, KeyringEventSigning, KeyringMemberKeys, KeyringMemberKind,
    KeyringResealing, SigningIdentity,
};

use super::opened_keyring_vaults::{Applicant, OpenedKeyringVaults};
use crate::errors::VaultResult;
use std::vec;

mod enrollment;
pub use enrollment::{
    ConfirmedRecoveryPassphrase, InterruptedRecovery, PendingRecoveryPassphrase,
    RecoveryConfirmation, RecoveryPassphraseRecording, RecoveryPassphraseStart,
    RecoveryPassphraseWrite,
};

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

/// The keyring's name as the recovery passphrase opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveredKeyringLabel {
    Named(RecoveredKeyringName),
    /// No sealed name needs to be carried to the new device.
    Unnamed,
}

/// Publication is possible only after checking the recovery and applicant keys.
#[derive(Debug)]
pub struct RecoveredKeyring(RecoveryPublication);

#[derive(Debug)]
enum RecoveryPublication {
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

impl RecoveredKeyring {
    /// Publish the signed approval before its dependent naming event.
    #[must_use]
    pub fn iter(&self) -> vec::IntoIter<&KeyringEvent> {
        let Self(publication) = self;
        match publication {
            RecoveryPublication::Named {
                approval, naming, ..
            } => vec![approval, naming.as_ref()],
            RecoveryPublication::Unnamed { approval } => vec![approval],
            RecoveryPublication::AlreadyMember { .. } => Vec::new(),
        }
        .into_iter()
    }
}

impl<'a> IntoIterator for &'a RecoveredKeyring {
    type Item = &'a KeyringEvent;
    type IntoIter = vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> From<&'a RecoveredKeyring> for AdoptedKeyringLabel<'a> {
    fn from(RecoveredKeyring(publication): &'a RecoveredKeyring) -> Self {
        match publication {
            RecoveryPublication::Named { name, .. }
            | RecoveryPublication::AlreadyMember {
                label: RecoveredKeyringLabel::Named(name),
            } => Self::Recovered(name),
            RecoveryPublication::Unnamed { .. }
            | RecoveryPublication::AlreadyMember {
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
            KeyringEventInsertStatus::Quarantined { reason } => {
                Err(EventError::from(KeyringControlError::RecoveryQuarantined(reason)).into())
            }
            KeyringEventInsertStatus::Pending { .. } | KeyringEventInsertStatus::Duplicate => Err(
                EventError::from(KeyringControlError::RecoveryDidNotApply(inserted.status)).into(),
            ),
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
    pub fn approval(self) -> VaultResult<RecoveredKeyring> {
        VerifiedRecovery::try_from(self)?
            .recover()
            .map(RecoveredKeyring)
    }
}

/// The words opened this log's exact recovery member. Neither an existing
/// membership nor an available name allows bypassing those key checks.
struct VerifiedRecovery<'a> {
    log: &'a KeyringControlLog,
    applicant: RecoveryApplicant<'a>,
    created_at: &'a IsoTimestamp,
    state: KeyringControlState,
    secret: RecoverySecret,
    signer: SigningIdentity,
}

enum RecoveryApplicant<'a> {
    Existing,
    Joining {
        member: &'a KeyringMemberKeys,
        signer: &'a SigningIdentity,
    },
}

impl<'a> TryFrom<RecoveryPassphraseUse<'a>> for VerifiedRecovery<'a> {
    type Error = crate::VaultError;

    fn try_from(request: RecoveryPassphraseUse<'a>) -> VaultResult<Self> {
        let state = KeyringControlState::project(request.log)?;
        let (member, recovery) = state.recovery_member(request.recovery).ok_or_else(|| {
            EventError::from(KeyringControlError::NotRecoveryPassphrase(
                request.recovery.clone(),
            ))
        })?;
        let phrase = RecoveryPhrase::parse(request.typed, recovery.strength)?;
        let secret = recovery.sealed_secret.unseal(&phrase)?;
        let signer = SigningIdentity::try_from(secret.signing_seed())?;
        if secret.app_key().app_id() != &member.keys.app_id
            || crate::DeviceSigningPublicKey::from(&signer) != member.keys.signing_public_key
        {
            return Err(
                RecoveryPassphraseError::Unreadable(RecoverySealError::MemberMismatch).into(),
            );
        }
        let public_key = match crate::DeviceSigningPublicKey::from(request.device_signer) {
            key if key == request.member.signing_public_key => key,
            _ => {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    DeviceIdentityFailure::ApplicantSignerMismatch,
                )
                .into());
            }
        };
        let applicant = match state.member(&request.member.app_id) {
            Some(active)
                if matches!(active.kind, KeyringMemberKind::App { .. })
                    && active.keys.signing_public_key == public_key
                    && active.keys.encryption_public_key
                        == request.member.encryption_public_key =>
            {
                RecoveryApplicant::Existing
            }
            Some(_) => {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    DeviceIdentityFailure::ApplicantMemberMismatch,
                )
                .into());
            }
            None => RecoveryApplicant::Joining {
                member: request.member,
                signer: request.device_signer,
            },
        };
        Ok(Self {
            log: request.log,
            created_at: request.created_at,
            applicant,
            state,
            secret,
            signer,
        })
    }
}

impl VerifiedRecovery<'_> {
    fn label(&self) -> VaultResult<RecoveredKeyringLabel> {
        if let KeyringPublicName::Published(_) = self.state.public_name {
            return Ok(RecoveredKeyringLabel::Unnamed);
        }
        let Some(sealed) = self.state.sealed_name_for(self.secret.app_key().app_id()) else {
            return Ok(RecoveredKeyringLabel::Unnamed);
        };
        let opened = self.secret.app_key().open_utf8(sealed)?;
        Ok(match RecoveredKeyringName::try_from(opened) {
            Ok(name) => RecoveredKeyringLabel::Named(name),
            Err(_) => RecoveredKeyringLabel::Unnamed,
        })
    }

    fn recover(self) -> VaultResult<RecoveryPublication> {
        let label = self.label()?;
        let RecoveryApplicant::Joining { member, signer } = self.applicant else {
            return Ok(RecoveryPublication::AlreadyMember { label });
        };
        let vaults = OpenedKeyringVaults::open(&self.state, self.secret.app_key())?;
        let operation = vaults.approve(&Applicant::Recovered(member))?;
        drop(self.secret);
        let approval = self.log.build_append(
            vec![operation],
            &KeyringEventSigning {
                signing_key: self.signer.signing_key(),
                created_at: self.created_at,
            },
        )?;
        drop(self.signer);
        let approved = AppliedAppend {
            log: self.log,
            event: &approval,
        }
        .insert()?;
        let RecoveredKeyringLabel::Named(name) = label else {
            return Ok(RecoveryPublication::Unnamed { approval });
        };
        ApprovedNamedRecovery {
            approved,
            approval,
            name,
            device_signer: signer,
            created_at: self.created_at,
        }
        .reseal()
    }
}

/// Only the post-approval log can include the new device as a recipient.
struct ApprovedNamedRecovery<'a> {
    approved: KeyringControlLog,
    approval: KeyringEvent,
    name: RecoveredKeyringName,
    device_signer: &'a SigningIdentity,
    created_at: &'a IsoTimestamp,
}

impl ApprovedNamedRecovery<'_> {
    fn reseal(self) -> VaultResult<RecoveryPublication> {
        let recipients = KeyringControlState::project(&self.approved)?;
        let naming = self.approved.build_append(
            vec![recipients.resealing_operation(KeyringResealing::Members(&self.name))?],
            &KeyringEventSigning {
                signing_key: self.device_signer.signing_key(),
                created_at: self.created_at,
            },
        )?;
        AppliedAppend {
            log: &self.approved,
            event: &naming,
        }
        .insert()?;
        Ok(RecoveryPublication::Named {
            approval: self.approval,
            naming: Box::new(naming),
            name: self.name,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]
    use nook_event_log::KeyringNaming;

    use super::*;
    use crate::VaultError;
    use crate::{
        KeyringGenesisRequest, KeyringRecoveryPassphraseView, KeyringVaultRegistration,
        ProviderKeyringLogEvents, VaultHolderRotation, VaultRevokedHolders,
    };
    use nook_auth2::KeyringId;
    use nook_auth2::{AppKey, MemberLabel, RecoveryStrength};
    use nook_auth2::{StoreId, VaultKeys};
    use nook_event_log::KeyringControlOperation;
    use nook_event_log::KeyringMemberApprover;
    use nook_event_log::{EventId, KeyringVaultDekLookup, OpenedVaultDek};
    use secrecy::{ExposeSecret, SecretString};

    struct Device {
        app: AppKey,
        signer: SigningIdentity,
    }

    impl Device {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                app: AppKey::generate(),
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
            Self::empty()?.register_vault()?.register_vault()
        }

        fn empty() -> anyhow::Result<Self> {
            let laptop = Device::new()?;
            let at = IsoTimestamp::parse("2026-11-05T00:00:00Z")?;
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
            Ok(Self {
                laptop,
                at,
                vaults: Vec::new(),
                log,
            })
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
        fn add_passphrase(self, label: &str) -> anyhow::Result<(Self, SecretString)> {
            let pending = PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
                label,
                strength: RecoveryStrength::Standard,
            })?;
            let display = pending.display();
            let RecoveryConfirmation::Confirmed(confirmed) =
                pending.confirm(&typed(display.expose_secret()))
            else {
                anyhow::bail!("the displayed words must confirm");
            };
            let write = confirmed.recording(&RecoveryPassphraseRecording {
                state: &self.state()?,
                adder: &self.laptop.app,
            });
            Ok((self.append(write.operations?)?, display))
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
            let expected = MemberLabel::from(label.to_owned());
            KeyringRecoveryPassphraseView::select(self.state()?.members)
                .into_iter()
                .find(|listed| listed.label == expected)
                .map(|listed| listed.id)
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
        let display = pending.display();
        let words: Vec<_> = display.expose_secret().split('-').collect();
        assert_eq!(words.len(), 5);
        let other = RecoveryPhrase::generate(RecoveryStrength::High)?;
        let RecoveryConfirmation::Retry {
            pending,
            refusal: RecoveryPassphraseError::NotTheShownWords,
        } = pending.confirm(&typed(&other.words().join(" ")))
        else {
            anyhow::bail!("other words must preserve the same pending enrollment");
        };
        let RecoveryConfirmation::Retry {
            pending,
            refusal: RecoveryPassphraseError::UnknownWords(_),
        } = pending.confirm(&typed(&format!("{} qzqzq", words.join(" "))))
        else {
            anyhow::bail!("unknown words must preserve enrollment");
        };
        let RecoveryConfirmation::Retry {
            pending,
            refusal: RecoveryPassphraseError::WordCount { .. },
        } = pending.confirm(&typed(
            &words.iter().skip(1).copied().collect::<Vec<_>>().join(" "),
        ))
        else {
            anyhow::bail!("missing words must preserve enrollment");
        };
        let RecoveryConfirmation::Confirmed(confirmed) =
            pending.confirm(&typed(&display.expose_secret().to_uppercase()))
        else {
            anyhow::bail!("the same words must confirm after retries");
        };
        let write = confirmed.recording(&RecoveryPassphraseRecording {
            state: &keyring.state()?,
            adder: &keyring.laptop.app,
        });
        let keyring = keyring.append(write.operations?)?;
        let listed = KeyringRecoveryPassphraseView::select(keyring.state()?.members);
        let [passphrase] = listed.as_slice() else {
            anyhow::bail!("the keyring lists one passphrase");
        };
        assert_eq!(
            passphrase.label,
            MemberLabel::from("Paper in the safe".to_owned())
        );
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
    fn empty_keyring_enrollment_and_join_answers_require_an_active_app() -> anyhow::Result<()> {
        let (keyring, words) = Keyring::empty()?.add_passphrase("Recovery")?;
        let state = keyring.state()?;
        let recovery = keyring.passphrase_id("Recovery")?;
        let (_, listed) = state
            .recovery_member(&recovery)
            .ok_or_else(|| anyhow::anyhow!("missing recovery member"))?;
        let phrase = RecoveryPhrase::parse(&typed(words.expose_secret()), listed.strength)?;
        let recovery_key = listed.sealed_secret.unseal(&phrase)?;
        let outsider = Device::new()?;
        let mut pending = PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
            label: "Second",
            strength: RecoveryStrength::Standard,
        })?;
        let display = pending.display();
        for adder in [&outsider.app, recovery_key.app_key()] {
            let RecoveryConfirmation::Confirmed(confirmed) =
                pending.confirm(&typed(display.expose_secret()))
            else {
                anyhow::bail!("displayed words must confirm");
            };
            let write = confirmed.recording(&RecoveryPassphraseRecording {
                state: &state,
                adder,
            });
            assert!(matches!(
                write.operations,
                Err(VaultError::Event(EventError::KeyringControlInvalid(_)))
            ));
            pending = write.retry.into();
            let join = crate::KeyringJoinAnswer {
                state: &state,
                approver: adder,
                app_id: outsider.app.app_id(),
            };
            assert!(join.denial().is_err());
            assert!(join.approval().is_err());
        }
        let RecoveryConfirmation::Confirmed(confirmed) =
            pending.confirm(&typed(display.expose_secret()))
        else {
            anyhow::bail!("the failed write must remain retryable");
        };
        let write = confirmed.recording(&RecoveryPassphraseRecording {
            state: &state,
            adder: &keyring.laptop.app,
        });
        let applied = keyring.append(write.operations?)?;
        assert_eq!(applied.state()?.recovery_members().count(), 2);
        Ok(())
    }

    #[test]
    fn quarantined_recovery_append_keeps_the_policy_cause() -> anyhow::Result<()> {
        use nook_event_log::KeyringEventRejection;
        use std::error::Error;

        let keyring = Keyring::empty()?;
        let outsider = Device::new()?;
        let event = keyring.log.build_append(
            vec![KeyringControlOperation::MemberRenamed {
                app_id: keyring.laptop.app.app_id().clone(),
                label: MemberLabel::from("Taken over".to_owned()),
            }],
            &KeyringEventSigning {
                signing_key: outsider.signer.signing_key(),
                created_at: &keyring.at,
            },
        )?;
        let refused = AppliedAppend {
            log: &keyring.log,
            event: &event,
        }
        .insert();
        let Err(VaultError::Event(EventError::KeyringControlInvalid(cause))) = refused else {
            anyhow::bail!("expected a keyring event refusal");
        };
        assert!(matches!(cause, KeyringControlError::RecoveryQuarantined(_)));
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
            typed: &typed(&pending.expose_secret().split('-').collect::<String>()),
            member: &phone.keys("Phone"),
            device_signer: &phone.signer,
            created_at: &keyring.at,
        }
        .approval()?;
        let RecoveredKeyring(RecoveryPublication::Named { name, .. }) = &recovered else {
            anyhow::bail!("the named keyring is recovered with its name");
        };
        assert_eq!(name, &RecoveredKeyringName::try_from("Personal")?);
        let applied = recovered.iter().try_fold(provider_log, |log, event| {
            log.insert(event.clone()).map(|inserted| inserted.log)
        })?;
        let state = KeyringControlState::project(&applied)?;
        // The phone reads the name with every other device lost.
        let sealed = state
            .sealed_name_for(phone.app.app_id())
            .ok_or_else(|| anyhow::anyhow!("the name is sealed to the phone"))?;
        assert_eq!(
            &RecoveredKeyringName::try_from(phone.app.open_utf8(sealed)?)?,
            name
        );
        assert_eq!(state.vaults.len(), 3);
        for (store_id, keys) in &keyring.vaults {
            let vault = state
                .vaults
                .iter()
                .find(|vault| &vault.store_id == store_id)
                .ok_or_else(|| anyhow::anyhow!("missing registered vault {store_id}"))?;
            let KeyringVaultDekLookup::Granted(dek) = vault.current_dek_for(phone.app.app_id())
            else {
                anyhow::bail!("the phone lacks its envelope for {store_id}");
            };
            let opened = VaultKeys {
                secrets_key: phone.app.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                members_key: phone.app.decrypt_envelope(&dek.members_key_ciphertext)?,
            };
            assert!(opened.eq(keys), "the phone opens both current keys");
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
                RecoveryPassphraseError::WrongWords(_)
            ))
        ));
        // Words outside the list and a wrong count are refused before scrypt.
        let words: Vec<_> = pending.expose_secret().split('-').collect();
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
        let mismatch = RecoveryPassphraseUse {
            log: &provider_log,
            recovery: &recovery,
            typed: &typed(pending.expose_secret()),
            member: &phone.keys("Phone"),
            device_signer: &keyring.laptop.signer,
            created_at: &keyring.at,
        }
        .approval();
        assert!(matches!(
            mismatch,
            Err(VaultError::MultiDevice(
                MultiDeviceError::InvalidDeviceIdentity(_)
            ))
        ));
        // The right words recover an unnamed keyring with the approval alone.
        assert!(matches!(
            attempt(&words.join(" "))?,
            RecoveredKeyring(RecoveryPublication::Unnamed { .. })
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
                RecoveryPassphraseError::WrongWords(_)
            ))
        ));
        let other = Device::new()?;
        let mut substituted = keyring.laptop.keys("Laptop");
        substituted.signing_public_key = (&other.signer).into();
        let mismatch = RecoveryPassphraseUse {
            log: &provider_log,
            recovery: &recovery,
            typed: &typed(pending.expose_secret()),
            member: &substituted,
            device_signer: &other.signer,
            created_at: &keyring.at,
        }
        .approval();
        assert!(matches!(
            mismatch,
            Err(VaultError::MultiDevice(
                MultiDeviceError::InvalidDeviceIdentity(_)
            ))
        ));
        let recovered = attempt(pending.expose_secret())?;
        let RecoveredKeyring(RecoveryPublication::AlreadyMember { label }) = &recovered else {
            anyhow::bail!("a member recovers without a new approval: {recovered:?}");
        };
        assert_eq!(
            label,
            &RecoveredKeyringLabel::Named(RecoveredKeyringName::try_from("Personal")?)
        );
        assert!(recovered.iter().next().is_none());
        assert_eq!(
            AdoptedKeyringLabel::from(&recovered),
            AdoptedKeyringLabel::Recovered(&RecoveredKeyringName::try_from("Personal")?)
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
        let remaining = KeyringRecoveryPassphraseView::select(state.members);
        assert!(
            remaining
                .into_iter()
                .map(|view| view.label)
                .eq([MemberLabel::from("Desk drawer".to_owned())])
        );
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
                typed: &typed(pending.expose_secret()),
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
