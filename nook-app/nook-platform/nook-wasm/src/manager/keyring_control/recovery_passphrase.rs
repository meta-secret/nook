//! Keyring recovery passphrases at the web boundary.
//!
//! A member's device adds one: [`NookVaultManager::begin_recovery_passphrase`]
//! returns the generated words for one-time display and keeps the pending
//! passphrase here; [`NookVaultManager::confirm_recovery_passphrase`] checks
//! the words typed back and only then records the recovery member. A new
//! device recovers a keyring found on a provider: after the same key choice
//! and protection a keyring join uses, [`NookVaultManager::recover_keyring_with_passphrase`]
//! unseals the recovery member's keys with the typed words and approves this
//! device's fresh app key, then completes the join. Words, recovery keys, and
//! DEKs never reach JavaScript.

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppId, KeyringControlLog, KeyringControlState, KeyringId, KeyringInvitationBinding,
    KeyringInvitationBindingRequest, KeyringRecoveryPassphraseView, PendingRecoveryPassphrase,
    RecoveryConfirmation, RecoveryPassphraseError, RecoveryPassphraseRecording,
    RecoveryPassphraseStart, RecoveryPassphraseUse, RecoveryStrength, RecoveryWordCount,
    RecoveryWordPosition, TypedRecoveryWords, VaultError,
};
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::mem;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use super::join_request::{KeyringJoinLog, NookKeyringJoinCompletion};
use super::membership::MemberKeyPublication;
use crate::manager::NookVaultManager;
use crate::manager::RecoveryEnrollment;
use crate::manager::access_check::NookProviderSource;
use crate::storage::provider_vault_listing::KeyringEventPut;
use crate::{NookDatabase, NookError};

/// The words of a new recovery passphrase, shown once to be written down.
#[derive(Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookRecoveryWords {
    pub words: String,
}

impl Drop for NookRecoveryWords {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.words);
    }
}

/// The recovery passphrases of a keyring on a provider, by label. The
/// keyring's name stays sealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookRecoveryPassphrases {
    pub passphrases: Vec<KeyringRecoveryPassphraseView>,
}

/// What typed recovery words did. A slip is reported here, word by word,
/// before any passphrase work runs; other failures are errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NookRecoveryWordsCheck {
    /// Confirming: the passphrase is saved in the keyring. Recovering: this
    /// device joined the keyring.
    Accepted,
    /// Nothing was typed.
    Empty,
    /// Typed words the list does not hold, by position from zero.
    #[serde(rename_all = "camelCase")]
    UnknownWords {
        #[tsify(type = "number[]")]
        positions: Vec<RecoveryWordPosition>,
    },
    /// The passphrase has `expected` words; `typed` were typed.
    #[serde(rename_all = "camelCase")]
    WrongWordCount {
        #[tsify(type = "number")]
        expected: RecoveryWordCount,
        #[tsify(type = "number")]
        typed: RecoveryWordCount,
    },
    /// Every word is a list word, but confirming: they are not the words
    /// shown; recovering: they do not open this passphrase.
    WrongWords,
}

impl TryFrom<RecoveryPassphraseError> for NookRecoveryWordsCheck {
    type Error = NookError;

    /// The check a refusal of typed words reports, or the error it is.
    fn try_from(error: RecoveryPassphraseError) -> Result<Self, Self::Error> {
        match error {
            RecoveryPassphraseError::Empty => Ok(Self::Empty),
            RecoveryPassphraseError::UnknownWords(unknown) => Ok(Self::UnknownWords {
                positions: unknown.iter().map(|word| word.position).collect(),
            }),
            RecoveryPassphraseError::WordCount { expected, typed } => {
                Ok(Self::WrongWordCount { expected, typed })
            }
            RecoveryPassphraseError::NotTheShownWords | RecoveryPassphraseError::WrongWords(_) => {
                Ok(Self::WrongWords)
            }
            RecoveryPassphraseError::LabelRequired
            | RecoveryPassphraseError::Unreadable(_)
            | RecoveryPassphraseError::Random(_) => Err(VaultError::from(error).into()),
        }
    }
}

impl TryFrom<VaultError> for NookRecoveryWordsCheck {
    type Error = NookError;

    /// A recovery that failed: a refusal of the typed words, or the error.
    fn try_from(error: VaultError) -> Result<Self, Self::Error> {
        match error {
            VaultError::RecoveryPassphrase(refusal) => Self::try_from(refusal),
            other => Err(other.into()),
        }
    }
}

impl NookVaultManager {
    /// The recovery member a removal names, which must be one.
    async fn recovery_removal(&self, id: &AppId) -> Result<KeyringControlState, NookError> {
        let state = self.current_keyring_state().await?;
        if state.recovery_member(id).is_none() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::RecoveryPassphraseMismatch,
            ));
        }
        Ok(state)
    }

    /// The keyring's log at a source, read and verified.
    async fn keyring_log_at(
        &self,
        source: &NookProviderSource,
        keyring_id: &KeyringId,
    ) -> Result<(KeyringControlLog, Vec<nook_core::EventStorageBytes>), NookError> {
        let events = self
            .keyring_source(source)
            .await?
            .keyring_events(keyring_id)
            .await?;
        if events.is_empty() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::KeyringLogMissing,
            ));
        }
        let log = KeyringControlLog::from(keyring_id.clone())
            .union_storage_bytes(&events)
            .map_err(|rejection| rejection.cause)?;
        Ok((log, events))
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Start adding a recovery passphrase named `label` to the keyring in
    /// use: generate its words and keys, keep them here, and return the
    /// words to show once. Starting again replaces the pending one.
    #[wasm_bindgen]
    pub async fn begin_recovery_passphrase(
        &mut self,
        label: String,
        strength: &tsify::Ts<RecoveryStrength>,
    ) -> Result<tsify::Ts<NookRecoveryWords>, crate::NookRejection> {
        self.recovery_passphrase = RecoveryEnrollment::Idle;
        let strength = strength.decode()?;
        // Only a member of a replicated keyring can add one.
        let state = self.current_keyring_state().await?;
        let app_key = self.unlocked_app_key()?;
        state
            .app_members()
            .find(|(app, _)| {
                &app.keys.app_id == app_key.app_id()
                    && app.keys.encryption_public_key == app_key.public_key()
            })
            .ok_or(NookError::Precondition(
                nook_core::EnginePrecondition::NotKeyringMember,
            ))?;
        let pending = PendingRecoveryPassphrase::begin(&RecoveryPassphraseStart {
            label: &label,
            strength,
        })?;
        let words = NookRecoveryWords {
            words: pending.display().expose_secret().to_owned(),
        };
        let displayed = words.encode()?;
        self.recovery_passphrase = RecoveryEnrollment::from(pending);
        Ok(displayed)
    }

    /// Check the words typed back for the pending recovery passphrase. Only
    /// when they are the words shown is the passphrase recorded in the
    /// keyring; until then it stays pending and nothing is written.
    #[wasm_bindgen]
    pub async fn confirm_recovery_passphrase(
        &mut self,
        words: String,
    ) -> Result<tsify::Ts<NookRecoveryWordsCheck>, crate::NookRejection> {
        let typed = TypedRecoveryWords::from(words);
        let RecoveryEnrollment::AwaitingConfirmation(pending) =
            mem::replace(&mut self.recovery_passphrase, RecoveryEnrollment::Idle)
        else {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::RecoveryNotPending).into(),
            );
        };
        let confirmed = match (*pending).confirm(&typed) {
            RecoveryConfirmation::Confirmed(confirmed) => confirmed,
            RecoveryConfirmation::Retry { pending, refusal } => {
                self.recovery_passphrase = RecoveryEnrollment::from(pending);
                return Ok(NookRecoveryWordsCheck::try_from(refusal)?.encode()?);
            }
        };
        drop(typed);
        let signing = self
            .current_keyring_state()
            .await
            .and_then(|state| self.unlocked_app_key().map(|app_key| (state, app_key)));
        let write = match signing {
            Ok((state, app_key)) => confirmed.recording(&RecoveryPassphraseRecording {
                state: &state,
                adder: &app_key,
            }),
            Err(error) => {
                self.recovery_passphrase =
                    RecoveryEnrollment::from(PendingRecoveryPassphrase::from(confirmed));
                return Err(error.into());
            }
        };
        let result = match write.operations {
            Ok(operations) => self.append_keyring_operations(operations).await,
            Err(error) => Err(error.into()),
        };
        if let Err(error) = result {
            self.recovery_passphrase =
                RecoveryEnrollment::from(PendingRecoveryPassphrase::from(write.retry));
            return Err(error.into());
        }
        Ok(NookRecoveryWordsCheck::Accepted.encode()?)
    }

    /// Drop the pending recovery passphrase and its words.
    #[wasm_bindgen]
    pub fn cancel_recovery_passphrase(&mut self) {
        self.recovery_passphrase = RecoveryEnrollment::Idle;
    }

    /// Remove a recovery passphrase from the keyring. The open vault rotates
    /// now; every other vault rotates before its next write, so the removed
    /// words cannot read anything written afterwards.
    #[wasm_bindgen]
    pub async fn remove_recovery_passphrase(
        &mut self,
        id: String,
    ) -> Result<(), crate::NookRejection> {
        let id = AppId::parse(&id)?;
        let revocation = self
            .recovery_removal(&id)
            .await?
            .revocation_operation(&id)?;
        self.append_keyring_operations(vec![revocation]).await?;
        if !self.vault.store_id.trim().is_empty() && self.vault.crypto.is_unlocked() {
            self.reconcile_open_vault_with_keyring_log().await?;
        }
        Ok(())
    }

    /// The recovery passphrases of a keyring found at a source, by label,
    /// read from its signed log. Nothing is decrypted.
    #[wasm_bindgen]
    pub async fn recovery_passphrases_at_source(
        &self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
    ) -> Result<tsify::Ts<NookRecoveryPassphrases>, crate::NookRejection> {
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let (log, _) = self.keyring_log_at(&source, &keyring_id).await?;
        let passphrases = NookRecoveryPassphrases {
            passphrases: KeyringRecoveryPassphraseView::select(
                KeyringControlState::project(&log)?.members,
            ),
        };
        Ok(passphrases.encode()?)
    }

    /// Recover a keyring found at a source with one of its recovery
    /// passphrases. Start as a keyring join does: `begin_keyring_join`
    /// chooses this device's key, and the key's protection ceremony runs
    /// first. The typed words unseal the recovery member's keys here; it
    /// approves this device's fresh app key with every Simple vault's DEK,
    /// the approval is written to the source, and the join completes as an
    /// approved join request does. Each Simple vault then self-enrolls on its
    /// first open (`connect_keyring_vault`); Sentinel vaults still need
    /// their ceremony. Typed words that are refused are reported in the
    /// result, and nothing is written.
    #[wasm_bindgen]
    pub async fn recover_keyring_with_passphrase(
        &mut self,
        source: &tsify::Ts<NookProviderSource>,
        keyring_id: String,
        recovery_id: String,
        words: String,
    ) -> Result<tsify::Ts<NookRecoveryWordsCheck>, crate::NookRejection> {
        let typed = TypedRecoveryWords::from(words);
        let source = source.decode()?;
        let keyring_id = KeyringId::parse(&keyring_id)?;
        let recovery = AppId::parse(&recovery_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_keyring_log(&app_key).await?;
        let binding = NookDatabase::load_keyring_directory()
            .await?
            .invitation_binding(&KeyringInvitationBindingRequest {
                app_key: &app_key,
                invited: &keyring_id,
                local_log,
            })
            .map_err(NookError::from)?;
        if binding == KeyringInvitationBinding::AlreadyBound {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::AlreadyEnrolled).into(),
            );
        }
        let (log, mut events) = self.keyring_log_at(&source, &keyring_id).await?;
        let device_signer = self.ensure_signing_identity().await?;
        let member = MemberKeyPublication {
            app_key: &app_key,
            signing_public_key: (&device_signer).into(),
        }
        .load()
        .await?;
        let recovered = match (RecoveryPassphraseUse {
            log: &log,
            recovery: &recovery,
            typed: &typed,
            member: &member,
            device_signer: &device_signer,
            created_at: &Self::keyring_event_time()?,
        })
        .approval()
        {
            Ok(recovered) => recovered,
            Err(refusal) => return Ok(NookRecoveryWordsCheck::try_from(refusal)?.encode()?),
        };
        drop(typed);
        let location = self.keyring_source(&source).await?;
        let mut approved = log.event_ids().into_iter().collect::<BTreeSet<_>>();
        for event in &recovered {
            let event_id = event.id()?;
            let bytes = event.serialize_storage_yaml()?;
            location
                .put_keyring_event(KeyringEventPut {
                    keyring_id: &keyring_id,
                    // A recovery member signs the approval. This device publishes it.
                    publisher: app_key.app_id(),
                    approved: &approved,
                    event_id: &event_id,
                    bytes: &bytes,
                })
                .await?;
            approved.insert(event_id);
            events.push(bytes);
        }
        // The keyring's own name replaces the one this device picked. A
        // device that already is a member writes nothing and joins from the
        // log as it stands.
        match self
            .complete_join_from_log(KeyringJoinLog {
                keyring_id: &keyring_id,
                app_key: &app_key,
                events: &events,
                label: (&recovered).into(),
            })
            .await?
        {
            NookKeyringJoinCompletion::Approved => Ok(NookRecoveryWordsCheck::Accepted.encode()?),
            NookKeyringJoinCompletion::Pending | NookKeyringJoinCompletion::Denied => Err(
                NookError::Precondition(nook_core::EnginePrecondition::RecoveryApprovalRejected)
                    .into(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn typed_word_refusals_stay_distinct_from_recovery_failures() -> Result<(), NookError> {
        assert_eq!(
            NookRecoveryWordsCheck::try_from(RecoveryPassphraseError::Empty)?,
            NookRecoveryWordsCheck::Empty
        );
        assert_eq!(
            NookRecoveryWordsCheck::try_from(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::NotTheShownWords,
            ))?,
            NookRecoveryWordsCheck::WrongWords
        );
        assert!(matches!(
            NookRecoveryWordsCheck::try_from(RecoveryPassphraseError::LabelRequired),
            Err(NookError::Vault(VaultError::RecoveryPassphrase(
                RecoveryPassphraseError::LabelRequired
            )))
        ));
        Ok(())
    }
}
