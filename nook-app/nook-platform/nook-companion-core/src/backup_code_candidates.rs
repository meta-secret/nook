//! Portable backup/recovery-code candidate extraction for auth companions.
//!
//! Browser adapters supply page text; this module owns which lines look like
//! recovery codes versus prose, URLs, or hint copy.

use crate::recovery_code_language::{AuthenticationCodeHint, AuthenticationCodeSubject};
use zeroize::Zeroizing;

/// Borrowed page copy used for recovery-code discovery and extraction.
pub struct BackupCodePageText<'a> {
    value: &'a str,
}
impl<'a> BackupCodePageText<'a> {
    #[must_use]
    pub fn new(value: &'a str) -> Self {
        Self { value }
    }
}

const MAX_CANDIDATES: usize = 64;
const MAX_CODE_LEN: usize = 64;
const MIN_CODE_LEN: usize = 6;

/// A checked token borrows the browser copy. The presence scan never allocates
/// plaintext codes. Only extraction may retain an admitted candidate.
struct BackupCodeToken<'a> {
    text: &'a str,
}

struct InvalidBackupCodeToken;

impl<'a> TryFrom<&'a str> for BackupCodeToken<'a> {
    type Error = InvalidBackupCodeToken;

    fn try_from(value: &'a str) -> Result<Self, Self::Error> {
        let text = value.trim();
        if !(MIN_CODE_LEN..=MAX_CODE_LEN).contains(&text.len()) {
            return Err(InvalidBackupCodeToken);
        }
        let [first, .., last] = text.as_bytes() else {
            return Err(InvalidBackupCodeToken);
        };
        // This alphabet excludes prose, URLs, email addresses and internal
        // whitespace, including the spaces introduced by normalization.
        if !first.is_ascii_alphanumeric()
            || !last.is_ascii_alphanumeric()
            || !text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || !text.bytes().any(|byte| byte.is_ascii_digit())
            || text.bytes().filter(u8::is_ascii_alphanumeric).count() < MIN_CODE_LEN
            || text
                .get(text.len() - MIN_CODE_LEN..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case("-digit"))
            || BackupCodePageText::new(text).page_has_backup_code_hint()
        {
            return Err(InvalidBackupCodeToken);
        }
        Ok(Self { text })
    }
}

impl BackupCodePageText<'_> {
    #[must_use]
    pub fn page_has_backup_code_hint(&self) -> bool {
        matches!(
            AuthenticationCodeSubject::recognize_hint(self.value),
            AuthenticationCodeHint::Observed(_)
        )
    }

    /// Presence checks include tokens within a line. Extraction requires
    /// the entire trimmed line to be a candidate.
    #[must_use]
    pub fn contains_backup_code_candidate(&self) -> bool {
        self.value
            .split(|character: char| {
                !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
            })
            .any(|text| BackupCodeToken::try_from(text).is_ok())
    }

    #[must_use]
    pub fn extract_backup_code_candidates(&self) -> Vec<Zeroizing<String>> {
        let mut candidates: Vec<Zeroizing<String>> = Vec::new();
        for line in self.value.split(['\n', '\r']) {
            let Ok(token) = BackupCodeToken::try_from(line) else {
                continue;
            };
            if candidates
                .iter()
                .any(|candidate| candidate.as_str() == token.text)
            {
                continue;
            }
            candidates.push(Zeroizing::new(token.text.to_owned()));
            if candidates.len() == MAX_CANDIDATES {
                break;
            }
        }
        candidates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_deduplication_retains_first_order_and_redacts_debug() {
        let text = "ALPHA-1234\nBRAVO-5678\nALPHA-1234";
        let codes = BackupCodePageText::new(text).extract_backup_code_candidates();
        assert_eq!(codes.len(), 2);
        assert!(!format!("{codes:?}").contains("ALPHA"));
        assert!(
            codes
                .iter()
                .map(|code| code.as_str())
                .eq(["ALPHA-1234", "BRAVO-5678"])
        );
    }

    #[test]
    fn extracts_recovery_looking_lines_and_ignores_prose() {
        let text = [
            "Save your backup codes",
            "Keep these recovery codes safe.",
            "A1B2-C3D4-E5F6",
            "G7H8-I9J0-K1L2",
            "This sentence should not become a code.",
            "https://example.test/recovery",
            "alice@example.test",
        ]
        .join("\n");

        assert_eq!(
            BackupCodePageText::new(&text).extract_backup_code_candidates(),
            vec![
                Zeroizing::new("A1B2-C3D4-E5F6".to_owned()),
                Zeroizing::new("G7H8-I9J0-K1L2".to_owned())
            ]
        );
    }

    #[test]
    fn recovery_hint_requires_codes_phrase_not_email_local_parts() {
        assert!(
            !BackupCodePageText::new("Email: alice-2fa@nook.test\nPassword: secret")
                .page_has_backup_code_hint()
        );
        assert!(
            BackupCodePageText::new("Save your backup codes\nA1B2-C3D4-E5F6")
                .page_has_backup_code_hint()
        );
        assert!(
            BackupCodePageText::new("Enable 2FA codes for your account")
                .page_has_backup_code_hint()
        );
    }

    #[test]
    fn candidate_detection_does_not_return_secret_material() {
        assert!(BackupCodePageText::new("A1B2-C3D4-E5F6").contains_backup_code_candidate());
        assert!(
            BackupCodePageText::new("Save your recovery codes: A1B2-C3D4-E5F6")
                .contains_backup_code_candidate()
        );
        assert!(BackupCodePageText::new("ABCD-EFGH-IJK1").contains_backup_code_candidate());
        assert!(
            !BackupCodePageText::new("Save your 8-digit backup codes")
                .contains_backup_code_candidate()
        );
        assert!(
            !BackupCodePageText::new("Save your backup codes").contains_backup_code_candidate()
        );
    }
}

mod extraction;
pub use extraction::{
    AuthenticationBackupCodeExtraction, AuthenticationBackupCodeExtractionRequest,
    AuthenticationBackupCodeText, AuthenticationBackupCodeTextError,
};
