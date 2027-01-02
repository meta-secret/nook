//! English page-copy recognition. Literal phrases belong only to this lexical boundary;
//! callers receive semantic subjects, preservation actions, and candidate observations.
use crate::{AuthenticationBackupCodesObservation, AuthenticationControlText};
use secrecy::{ExposeSecret, SecretString};

/// Non-secret evidence that candidate material exists; never carries the codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupCodeCandidatePresence {
    Absent,
    Present,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecoveryCodeSubject {
    Backup,
    Recovery,
    Emergency,
}
impl RecoveryCodeSubject {
    const ALL: [Self; 3] = [Self::Backup, Self::Recovery, Self::Emergency];

    pub(crate) fn plural_phrases() -> impl Iterator<Item = AuthenticationControlText<'static>> {
        Self::ALL
            .into_iter()
            .map(Self::plural_phrase)
            .map(AuthenticationControlText::from)
    }

    fn singular_phrase(self) -> &'static str {
        match self {
            Self::Backup => "backup code",
            Self::Recovery => "recovery code",
            Self::Emergency => "emergency code",
        }
    }
    fn plural_phrase(self) -> &'static str {
        match self {
            Self::Backup => "backup codes",
            Self::Recovery => "recovery codes",
            Self::Emergency => "emergency codes",
        }
    }
    fn matches_hint(self, normalized: &str) -> bool {
        let text = AuthenticationControlText::from(normalized);
        text.contains_word_phrase(self.singular_phrase())
            || text.contains_word_phrase(self.plural_phrase())
    }
}

/// Earlier variants take precedence when a page contains several instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PreservationInstruction {
    Save,
    Store,
    Keep,
    Download,
    Print,
    Copy,
    Generated,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecoverySubjectObservation {
    Absent,
    Observed(RecoveryCodeSubject),
}
/// A recognized instruction always outranks ordinary prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PreservationObservation {
    Observed(PreservationInstruction),
    Absent,
}

impl From<&str> for PreservationObservation {
    fn from(word: &str) -> Self {
        match word {
            "save" => Self::Observed(PreservationInstruction::Save),
            "store" => Self::Observed(PreservationInstruction::Store),
            "keep" => Self::Observed(PreservationInstruction::Keep),
            "download" => Self::Observed(PreservationInstruction::Download),
            "print" => Self::Observed(PreservationInstruction::Print),
            "copy" => Self::Observed(PreservationInstruction::Copy),
            "generated" => Self::Observed(PreservationInstruction::Generated),
            _ => Self::Absent,
        }
    }
}

pub(crate) struct RecoveryCopyRecognition {
    subject: RecoverySubjectObservation,
    preservation: PreservationObservation,
}
impl From<&str> for RecoveryCopyRecognition {
    fn from(text: &str) -> Self {
        let normalized = SecretString::from(text.to_ascii_lowercase());
        let normalized = normalized.expose_secret();
        // Recovery offers intentionally retain plural substring recognition. This
        // is distinct from the word-phrase boundary used to exclude prose candidates.
        let subject = match RecoveryCodeSubject::ALL
            .into_iter()
            .find(|subject| normalized.contains(subject.plural_phrase()))
        {
            Some(subject) => RecoverySubjectObservation::Observed(subject),
            None => RecoverySubjectObservation::Absent,
        };
        let preservation = normalized
            .split(|character: char| !character.is_ascii_alphanumeric())
            .map(PreservationObservation::from)
            .fold(PreservationObservation::Absent, Ord::min);
        Self {
            subject,
            preservation,
        }
    }
}

impl RecoveryCopyRecognition {
    pub(crate) fn classify(
        self,
        candidates: BackupCodeCandidatePresence,
    ) -> AuthenticationBackupCodesObservation {
        match (self.subject, self.preservation, candidates) {
            (RecoverySubjectObservation::Absent, _, _) => {
                AuthenticationBackupCodesObservation::Absent
            }
            (RecoverySubjectObservation::Observed(_), PreservationObservation::Observed(_), _)
            | (
                RecoverySubjectObservation::Observed(_),
                PreservationObservation::Absent,
                BackupCodeCandidatePresence::Present,
            ) => AuthenticationBackupCodesObservation::Present,
            (
                RecoverySubjectObservation::Observed(_),
                PreservationObservation::Absent,
                BackupCodeCandidatePresence::Absent,
            ) => AuthenticationBackupCodesObservation::Absent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthenticationCodeSubject {
    Recovery(RecoveryCodeSubject),
    OneTime,
    TwoFactor,
    MultiFactor,
    Authenticator,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthenticationCodeHint {
    Absent,
    Observed(AuthenticationCodeSubject),
}
impl AuthenticationCodeSubject {
    // Preserve the historical recognition priority, including one-time aliases.
    const ALL: [Self; 7] = [
        Self::Recovery(RecoveryCodeSubject::Backup),
        Self::Recovery(RecoveryCodeSubject::Recovery),
        Self::OneTime,
        Self::Recovery(RecoveryCodeSubject::Emergency),
        Self::TwoFactor,
        Self::MultiFactor,
        Self::Authenticator,
    ];
    fn matches_hint(self, normalized: &str) -> bool {
        let text = AuthenticationControlText::from(normalized);
        match self {
            Self::Recovery(subject) => subject.matches_hint(normalized),
            Self::OneTime => {
                text.contains_word_phrase("one-time code")
                    || text.contains_word_phrase("one-time codes")
                    || text.contains_word_phrase("one time code")
                    || text.contains_word_phrase("one time codes")
            }
            Self::TwoFactor => {
                text.contains_word_phrase("2fa code") || text.contains_word_phrase("2fa codes")
            }
            Self::MultiFactor => {
                text.contains_word_phrase("mfa code") || text.contains_word_phrase("mfa codes")
            }
            Self::Authenticator => {
                text.contains_word_phrase("authenticator code")
                    || text.contains_word_phrase("authenticator codes")
            }
        }
    }
    pub(crate) fn recognize_hint(text: &str) -> AuthenticationCodeHint {
        let normalized = SecretString::from(text.to_ascii_lowercase());
        let normalized = normalized.expose_secret();
        match Self::ALL
            .into_iter()
            .find(|subject| subject.matches_hint(normalized))
        {
            Some(subject) => AuthenticationCodeHint::Observed(subject),
            None => AuthenticationCodeHint::Absent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preservation_actions_have_whole_token_boundaries() {
        for (word, instruction) in [
            ("save", PreservationInstruction::Save),
            ("store", PreservationInstruction::Store),
            ("keep", PreservationInstruction::Keep),
            ("download", PreservationInstruction::Download),
            ("print", PreservationInstruction::Print),
            ("copy", PreservationInstruction::Copy),
            ("generated", PreservationInstruction::Generated),
        ] {
            assert_eq!(
                RecoveryCopyRecognition::from(format!("({word})!").as_str()).preservation,
                PreservationObservation::Observed(instruction)
            );
            assert_eq!(
                RecoveryCopyRecognition::from(format!("x{word}x").as_str()).preservation,
                PreservationObservation::Absent
            );
        }
        assert_eq!(
            RecoveryCopyRecognition::from("generated: COPY or Save").preservation,
            PreservationObservation::Observed(PreservationInstruction::Save)
        );
    }
    #[test]
    fn ordinary_words_do_not_displace_an_earlier_higher_priority_instruction() {
        assert_eq!(
            PreservationObservation::from("welcome"),
            PreservationObservation::Absent
        );
        assert_eq!(
            RecoveryCopyRecognition::from("Store these recovery codes. You may also print a copy.")
                .preservation,
            PreservationObservation::Observed(PreservationInstruction::Store)
        );
        assert_eq!(
            RecoveryCopyRecognition::from("").preservation,
            PreservationObservation::Absent
        );
    }

    #[test]
    fn recovery_offers_keep_plural_substrings_and_candidate_assistance() {
        for subject in RecoveryCodeSubject::ALL {
            let copy =
                RecoveryCopyRecognition::from(format!("SAVE {}", subject.plural_phrase()).as_str());
            assert_eq!(
                copy.classify(BackupCodeCandidatePresence::Absent),
                AuthenticationBackupCodesObservation::Present
            );
            assert_eq!(
                RecoveryCopyRecognition::from(subject.plural_phrase())
                    .classify(BackupCodeCandidatePresence::Present),
                AuthenticationBackupCodesObservation::Present
            );
            assert_eq!(
                RecoveryCopyRecognition::from(subject.plural_phrase())
                    .classify(BackupCodeCandidatePresence::Absent),
                AuthenticationBackupCodesObservation::Absent
            );
            assert_eq!(
                RecoveryCopyRecognition::from(
                    format!("save {}", subject.singular_phrase()).as_str()
                )
                .classify(BackupCodeCandidatePresence::Absent),
                AuthenticationBackupCodesObservation::Absent
            );
        }
    }
    #[test]
    fn general_code_hints_remain_broader_than_recovery_offers() {
        for phrase in [
            "one-time code",
            "one time codes",
            "2fa codes",
            "mfa code",
            "authenticator codes",
        ] {
            assert!(matches!(
                AuthenticationCodeSubject::recognize_hint(phrase),
                AuthenticationCodeHint::Observed(_)
            ));
            assert_eq!(
                RecoveryCopyRecognition::from(phrase)
                    .classify(BackupCodeCandidatePresence::Present),
                AuthenticationBackupCodesObservation::Absent
            );
        }
        assert_eq!(
            AuthenticationCodeSubject::recognize_hint("notbackup codessuffix"),
            AuthenticationCodeHint::Absent
        );
        // Offer recognition historically accepts plural substrings, unlike hints.
        assert_eq!(
            RecoveryCopyRecognition::from("save notbackup codessuffix")
                .classify(BackupCodeCandidatePresence::Absent),
            AuthenticationBackupCodesObservation::Present
        );
    }
}
