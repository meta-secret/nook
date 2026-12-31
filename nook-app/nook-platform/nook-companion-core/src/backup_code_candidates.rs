//! Portable backup/recovery-code candidate extraction for auth companions.
//!
//! Browser adapters supply page text; this module owns which lines look like
//! recovery codes versus prose, URLs, or hint copy.

use crate::recovery_code_language::{AuthenticationCodeHint, AuthenticationCodeSubject};
use serde::Serialize;
use std::fmt;
use tsify::Tsify;
use zeroize::Zeroizing;

/// Borrowed page copy used for recovery-code discovery and extraction.
pub struct BackupCodePageText<'a> {
    value: &'a str,
}

impl<'a> From<&'a str> for BackupCodePageText<'a> {
    fn from(value: &'a str) -> Self {
        Self { value }
    }
}

const MAX_CANDIDATES: usize = 64;
const MAX_CODE_LEN: usize = 64;
const MIN_CODE_LEN: usize = 6;

/// Only post-approval extraction retains normalized candidates. Neither
/// individual codes nor their underlying strings are exposed to Rust callers.
#[derive(Serialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "string[]")]
pub struct BackupCodeCandidates(Vec<BackupCodeToken>);

impl fmt::Debug for BackupCodeCandidates {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

#[derive(PartialEq, Eq, Serialize)]
#[serde(transparent)]
struct BackupCodeToken(Zeroizing<String>);

#[derive(Debug, thiserror::Error)]
#[error("invalid backup code candidate")]
struct InvalidBackupCodeToken;

impl TryFrom<&str> for BackupCodeToken {
    type Error = InvalidBackupCodeToken;

    fn try_from(line: &str) -> Result<Self, Self::Error> {
        // Keep list markers in the published code. Only whitespace changes.
        let mut normalized = Zeroizing::new(String::with_capacity(line.len().min(MAX_CODE_LEN)));
        for word in line.split_whitespace() {
            let separator = !normalized.is_empty();
            if normalized.len() + usize::from(separator) + word.len() > MAX_CODE_LEN {
                return Err(InvalidBackupCodeToken);
            }
            if separator {
                normalized.push(' ');
            }
            normalized.push_str(word);
        }
        if !BackupCodePageText::from(normalized.as_str()).is_candidate_line() {
            return Err(InvalidBackupCodeToken);
        }
        Ok(Self(normalized))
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

    /// Apply the same bounded normalization as extraction, dropping the
    /// zeroizing result immediately. Also detect inline tokens within prose.
    #[must_use]
    pub fn contains_backup_code_candidate(&self) -> bool {
        self.value.split(['\n', '\r']).any(|line| {
            BackupCodeToken::try_from(line).is_ok()
                || line
                    .split(|character: char| {
                        !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
                    })
                    .any(|token| Self::from(token).is_candidate_line())
        })
    }

    fn is_candidate_line(&self) -> bool {
        let text = self.value.trim();
        if !(MIN_CODE_LEN..=MAX_CODE_LEN).contains(&text.len()) {
            return false;
        }
        let body = text
            .strip_prefix("- ")
            .or_else(|| text.strip_prefix("* "))
            .or_else(|| text.strip_prefix("• "))
            .unwrap_or(text);
        let [first, middle @ .., last] = body.as_bytes() else {
            return false;
        };
        if !(4..=62).contains(&middle.len())
            || !first.is_ascii_alphanumeric()
            || !last.is_ascii_alphanumeric()
            || !middle
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'_' | b'-'))
        {
            return false;
        }
        // The original length and word limits include a leading list marker.
        // Requiring a digit also rules out two purely alphabetic words.
        text.split(' ').count() <= 2
            && text.bytes().any(|byte| byte.is_ascii_digit())
            && text
                .chars()
                .filter(|c| !c.is_ascii_whitespace() && !matches!(c, '_' | '-'))
                .count()
                >= MIN_CODE_LEN
            && !text
                .get(text.len() - "-digit".len()..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case("-digit"))
            && !Self::from(text).page_has_backup_code_hint()
    }

    #[must_use]
    pub fn extract_backup_code_candidates(&self) -> BackupCodeCandidates {
        let mut candidates = Vec::new();
        for line in self.value.split(['\n', '\r']) {
            let Ok(token) = BackupCodeToken::try_from(line) else {
                continue;
            };
            if !candidates.contains(&token) {
                candidates.push(token);
            }
            if candidates.len() == MAX_CANDIDATES {
                break;
            }
        }
        BackupCodeCandidates(candidates)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_deduplication_retains_first_order_and_redacts_debug() -> anyhow::Result<()> {
        let text = "ALPHA-1234\nBRAVO-5678\nALPHA-1234";
        let codes = BackupCodePageText::from(text).extract_backup_code_candidates();
        assert_eq!(format!("{codes:?}"), "[REDACTED]");
        assert!(
            serde_json::to_string(&codes)?.eq(r#"["ALPHA-1234","BRAVO-5678"]"#),
            "deduplication changed the first occurrence order"
        );
        Ok(())
    }

    #[test]
    fn grouped_and_listed_codes_preserve_whole_line_normalization() -> anyhow::Result<()> {
        for line in [
            "1234 5678",
            "1234\t  5678",
            "1234\u{a0}5678",
            "• AB12-CD34",
            "* AB12-CD34",
            "- AB12-CD34",
        ] {
            assert!(BackupCodePageText::from(line).contains_backup_code_candidate());
        }
        let text = "1234 5678\r\n 1234\t  5678 \r•\u{a0}AB12-CD34\n*  AB12-CD34\n- AB12-CD34\n12 34 56\n- 1234 5678";
        let codes = BackupCodePageText::from(text).extract_backup_code_candidates();
        assert!(
            serde_json::to_string(&codes)?
                .eq(r#"["1234 5678","• AB12-CD34","* AB12-CD34","- AB12-CD34"]"#),
            "grouped or listed backup codes were normalized incorrectly"
        );
        Ok(())
    }

    #[test]
    fn extracts_recovery_looking_lines_and_ignores_prose() -> anyhow::Result<()> {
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

        let codes = BackupCodePageText::from(text.as_str()).extract_backup_code_candidates();
        assert!(
            serde_json::to_string(&codes)?.eq(r#"["A1B2-C3D4-E5F6","G7H8-I9J0-K1L2"]"#),
            "extraction should keep only the recovery codes in page order"
        );
        Ok(())
    }

    #[test]
    fn recovery_hint_requires_codes_phrase_not_email_local_parts() {
        assert!(
            !BackupCodePageText::from("Email: alice-2fa@nook.test\nPassword: secret")
                .page_has_backup_code_hint()
        );
        assert!(
            BackupCodePageText::from("Save your backup codes\nA1B2-C3D4-E5F6")
                .page_has_backup_code_hint()
        );
        assert!(
            BackupCodePageText::from("Enable 2FA codes for your account")
                .page_has_backup_code_hint()
        );
    }

    #[test]
    fn candidate_detection_does_not_return_secret_material() {
        assert!(BackupCodePageText::from("A1B2-C3D4-E5F6").contains_backup_code_candidate());
        assert!(
            BackupCodePageText::from("Save your recovery codes: A1B2-C3D4-E5F6")
                .contains_backup_code_candidate()
        );
        assert!(BackupCodePageText::from("ABCD-EFGH-IJK1").contains_backup_code_candidate());
        assert!(
            !BackupCodePageText::from("Save your 8-digit backup codes")
                .contains_backup_code_candidate()
        );
        assert!(
            !BackupCodePageText::from("Save your backup codes").contains_backup_code_candidate()
        );
    }
}

mod extraction;
pub use extraction::{
    AuthenticationBackupCodeExtraction, AuthenticationBackupCodeExtractionRequest,
    AuthenticationBackupCodeText, AuthenticationBackupCodeTextError,
};
