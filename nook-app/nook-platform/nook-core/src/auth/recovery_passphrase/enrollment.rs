//! One successful word check authorizes one recording attempt.
use super::super::keyring_join::{OpenedGrants, RespondingInstallation, RespondingMember};
use super::super::opened_keyring_vaults::RecoveryEnrollment;
use crate::errors::{VaultError, VaultResult};
use nook_auth2::{
    AppKey, MemberLabel, RecoveryPassphraseError, RecoveryPhrase, RecoverySecret, RecoveryStrength,
    TypedRecoveryWords,
};
use nook_event_log::{EventError, KeyringControlOperation, KeyringControlState, KeyringMemberKeys};
use secrecy::SecretString;

/// The member keys a recovery secret publishes, under its label.
struct RecoveryMemberKeys<'a> {
    secret: &'a RecoverySecret,
    label: &'a MemberLabel,
}

impl TryFrom<RecoveryMemberKeys<'_>> for KeyringMemberKeys {
    type Error = VaultError;

    fn try_from(input: RecoveryMemberKeys<'_>) -> VaultResult<Self> {
        let signing_public_key =
            nook_auth2::DeviceSigningPublicKey::try_from(input.secret.signing_seed())
                .map_err(EventError::from)?;
        Ok(Self {
            app_id: input.secret.app_key().app_id().clone(),
            encryption_public_key: input.secret.app_key().public_key(),
            signing_public_key,
            label: input.label.clone(),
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
        self.phrase.words().join("-").into()
    }

    /// Wrong words return ownership to the same enrollment. A successful
    /// enrollment can produce only one outstanding proof.
    #[must_use]
    pub fn confirm(self, typed: &TypedRecoveryWords) -> RecoveryConfirmation {
        match self.phrase.confirm(typed) {
            Ok(()) => {
                RecoveryConfirmation::Confirmed(ConfirmedRecoveryPassphrase { pending: self })
            }
            Err(refusal) => RecoveryConfirmation::Retry {
                pending: self,
                refusal,
            },
        }
    }
}

pub enum RecoveryConfirmation {
    Confirmed(ConfirmedRecoveryPassphrase),
    Retry {
        pending: PendingRecoveryPassphrase,
        refusal: RecoveryPassphraseError,
    },
}

pub struct ConfirmedRecoveryPassphrase {
    pending: PendingRecoveryPassphrase,
}

/// An interrupted write must go through confirmation again.
pub struct InterruptedRecovery(PendingRecoveryPassphrase);

impl From<InterruptedRecovery> for PendingRecoveryPassphrase {
    fn from(InterruptedRecovery(pending): InterruptedRecovery) -> Self {
        pending
    }
}

impl From<ConfirmedRecoveryPassphrase> for PendingRecoveryPassphrase {
    fn from(confirmed: ConfirmedRecoveryPassphrase) -> Self {
        confirmed.pending
    }
}

pub struct RecoveryPassphraseWrite {
    pub retry: InterruptedRecovery,
    pub operations: VaultResult<Vec<KeyringControlOperation>>,
}

impl ConfirmedRecoveryPassphrase {
    #[must_use]
    pub fn recording(self, recording: &RecoveryPassphraseRecording<'_>) -> RecoveryPassphraseWrite {
        let operations = self.prepare(recording);
        RecoveryPassphraseWrite {
            operations,
            retry: InterruptedRecovery(self.pending),
        }
    }

    fn prepare(
        &self,
        recording: &RecoveryPassphraseRecording<'_>,
    ) -> VaultResult<Vec<KeyringControlOperation>> {
        let member = RespondingMember::try_from(RespondingInstallation {
            state: recording.state,
            key: recording.adder,
        })?;
        let vaults = OpenedGrants::try_from(member)?;
        let member = KeyringMemberKeys::try_from(RecoveryMemberKeys {
            secret: &self.pending.secret,
            label: &self.pending.label,
        })?;
        vaults.enroll(&RecoveryEnrollment {
            member: &member,
            sealed_secret: self.pending.secret.seal(&self.pending.phrase)?,
            strength: self.pending.phrase.strength(),
        })
    }
}
