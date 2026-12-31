#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::ValidationError;
use nook_authenticator_domain::BackupCodeAttachMode;
use std::mem;
use zeroize::Zeroizing;

/// Maximum recovery codes accepted on a single authenticator item.
pub const MAX_AUTHENTICATOR_BACKUP_CODES: usize = 64;
/// Maximum Unicode scalar count for one recovery code.
pub const MAX_AUTHENTICATOR_BACKUP_CODE_LEN: usize = 64;

/// Borrowed recovery codes awaiting normalization; no enrollment bounds are implied.
#[derive(derive_more::From)]
pub struct BackupCodeInput<'a> {
    codes: &'a [String],
}

impl<'a> BackupCodeInput<'a> {
    /// Trim, deduplicate and enforce the recovery-code bounds in input order.
    pub fn normalize(&self) -> Result<Vec<String>, ValidationError> {
        self.normalize_with(&[])
    }

    fn normalize_with(&self, additional: &[String]) -> Result<Vec<String>, ValidationError> {
        let mut normalized = Zeroizing::new(Vec::<String>::new());
        for code in self.codes.iter().chain(additional) {
            let trimmed = code.trim();
            if trimmed.is_empty() || normalized.iter().any(|existing| existing == trimmed) {
                continue;
            }
            Self::check_bounds(normalized.len() + 1, trimmed)?;
            normalized.push(trimmed.to_owned());
        }
        Ok(mem::take(&mut *normalized))
    }

    pub(super) fn validate_bounds(&self) -> Result<(), ValidationError> {
        for code in self.codes {
            Self::check_bounds(self.codes.len(), code)?;
        }
        Ok(())
    }

    fn check_bounds(count: usize, code: &str) -> Result<(), ValidationError> {
        match (count, code.chars().count()) {
            (..=MAX_AUTHENTICATOR_BACKUP_CODES, ..=MAX_AUTHENTICATOR_BACKUP_CODE_LEN) => Ok(()),
            _ => Err(ValidationError::AuthenticatorBackupCodesInvalid),
        }
    }
}

/// The existing set, reviewed input, and selected attachment policy.
pub struct BackupCodeApplication<'a> {
    pub existing: &'a [String],
    pub incoming: &'a [String],
    pub mode: BackupCodeAttachMode,
}

impl BackupCodeApplication<'_> {
    pub fn apply(self) -> Result<Vec<String>, ValidationError> {
        match self.mode {
            BackupCodeAttachMode::Replace => BackupCodeInput::from(self.incoming).normalize(),
            BackupCodeAttachMode::Merge => {
                BackupCodeInput::from(self.existing).normalize_with(self.incoming)
            }
        }
    }
}

/// Verify that encrypted persistence retained both the intended result and the reviewed input.
pub struct BackupCodePersistenceVerification<'a> {
    pub persisted: &'a [String],
    pub intended: &'a [String],
    pub reviewed: &'a [String],
    pub mode: BackupCodeAttachMode,
}

impl BackupCodePersistenceVerification<'_> {
    pub fn verify(&self) -> Result<(), ValidationError> {
        let verification = self;
        if verification.persisted != verification.intended {
            return Err(ValidationError::AuthenticatorBackupCodesInvalid);
        }
        let reviewed_matches = match verification.mode {
            BackupCodeAttachMode::Replace => verification.persisted == verification.reviewed,
            BackupCodeAttachMode::Merge => verification
                .reviewed
                .iter()
                .all(|code| verification.persisted.contains(code)),
        };
        if reviewed_matches {
            Ok(())
        } else {
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BackupCodeApplication, BackupCodeInput, BackupCodePersistenceVerification,
        MAX_AUTHENTICATOR_BACKUP_CODE_LEN, MAX_AUTHENTICATOR_BACKUP_CODES,
    };
    use crate::ValidationError;
    use nook_authenticator_domain::BackupCodeAttachMode;

    #[test]
    fn backup_code_replace_and_merge_enforce_bounds() -> anyhow::Result<()> {
        let existing = vec!["keep-me".to_owned(), "old-code".to_owned()];
        let incoming = vec![
            "  new-code ".to_owned(),
            "keep-me".to_owned(),
            String::new(),
        ];
        assert_eq!(
            BackupCodeApplication {
                existing: &existing,
                incoming: &incoming,
                mode: BackupCodeAttachMode::Replace
            }
            .apply()?,
            ["new-code", "keep-me"]
        );
        assert_eq!(
            BackupCodeApplication {
                existing: &existing,
                incoming: &incoming,
                mode: BackupCodeAttachMode::Merge
            }
            .apply()?,
            ["keep-me", "old-code", "new-code"]
        );

        let too_long = vec!["a".repeat(MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1)];
        assert!(
            BackupCodeInput::from(too_long.as_slice())
                .normalize()
                .is_err()
        );
        let too_many = (0..=MAX_AUTHENTICATOR_BACKUP_CODES)
            .map(|index| format!("code-{index}"))
            .collect::<Vec<_>>();
        assert!(
            BackupCodeInput::from(too_many.as_slice())
                .normalize()
                .is_err()
        );
        assert!(BackupCodeAttachMode::parse("append").is_err());

        let persisted = vec!["old-code".to_owned(), "new-code".to_owned()];
        assert!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &persisted,
                reviewed: &["new-code".to_owned()],
                mode: BackupCodeAttachMode::Merge,
            }
            .verify()
            .is_ok()
        );
        assert!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &persisted,
                reviewed: &["wrong-code".to_owned()],
                mode: BackupCodeAttachMode::Merge,
            }
            .verify()
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn normalization_preserves_first_occurrence_case_and_unicode() -> anyhow::Result<()> {
        let codes = vec![
            " A ".to_owned(),
            "a".to_owned(),
            "A".to_owned(),
            "\u{2003}".to_owned(),
            " 密碼 ".to_owned(),
        ];
        assert_eq!(
            BackupCodeInput::from(codes.as_slice()).normalize()?,
            ["A", "a", "密碼"]
        );
        assert_eq!(codes.first().map(String::as_str), Some(" A "));
        Ok(())
    }

    #[test]
    fn bounds_apply_after_deduplication_and_count_unicode_scalars() -> anyhow::Result<()> {
        let code = "密".repeat(MAX_AUTHENTICATOR_BACKUP_CODE_LEN);
        let duplicates = vec![code.clone(); MAX_AUTHENTICATOR_BACKUP_CODES + 1];
        assert_eq!(
            BackupCodeInput::from(duplicates.as_slice()).normalize()?,
            [code]
        );
        let too_long = vec!["密".repeat(MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1)];
        assert!(matches!(
            BackupCodeInput::from(too_long.as_slice()).normalize(),
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        ));
        let at_limit = (0..MAX_AUTHENTICATOR_BACKUP_CODES)
            .map(|index| format!("code-{index}"))
            .collect::<Vec<_>>();
        assert_eq!(
            BackupCodeInput::from(at_limit.as_slice()).normalize()?,
            at_limit
        );
        Ok(())
    }

    #[test]
    fn replace_checks_only_incoming_codes_and_merge_checks_the_union() -> anyhow::Result<()> {
        let existing = vec!["x".repeat(MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1)];
        let incoming = vec![" valid ".to_owned()];
        assert_eq!(
            BackupCodeApplication {
                existing: &existing,
                incoming: &incoming,
                mode: BackupCodeAttachMode::Replace
            }
            .apply()?,
            ["valid"]
        );
        assert!(matches!(
            BackupCodeApplication {
                existing: &existing,
                incoming: &incoming,
                mode: BackupCodeAttachMode::Merge
            }
            .apply(),
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        ));
        assert_eq!(
            existing.first().map(String::len),
            Some(MAX_AUTHENTICATOR_BACKUP_CODE_LEN + 1)
        );
        assert_eq!(incoming, [" valid "]);
        Ok(())
    }

    #[test]
    fn verification_requires_exact_intended_order_even_for_merge() {
        let persisted = vec!["a".to_owned(), "b".to_owned()];
        let reversed = vec!["b".to_owned(), "a".to_owned()];
        assert!(matches!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &reversed,
                reviewed: &persisted,
                mode: BackupCodeAttachMode::Merge
            }
            .verify(),
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        ));
        assert!(matches!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &persisted,
                reviewed: &reversed,
                mode: BackupCodeAttachMode::Replace
            }
            .verify(),
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        ));
        assert!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &persisted,
                reviewed: &reversed,
                mode: BackupCodeAttachMode::Merge
            }
            .verify()
            .is_ok()
        );
    }

    #[test]
    fn empty_review_does_not_bypass_intended_equality() {
        let persisted = vec!["a".to_owned()];
        assert!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &persisted,
                reviewed: &[],
                mode: BackupCodeAttachMode::Merge
            }
            .verify()
            .is_ok()
        );
        assert!(matches!(
            BackupCodePersistenceVerification {
                persisted: &persisted,
                intended: &[],
                reviewed: &[],
                mode: BackupCodeAttachMode::Merge
            }
            .verify(),
            Err(ValidationError::AuthenticatorBackupCodesInvalid)
        ));
        assert!(
            BackupCodeApplication {
                existing: &persisted,
                incoming: &[],
                mode: BackupCodeAttachMode::Replace
            }
            .apply()
            .is_ok_and(|codes| codes.is_empty())
        );
    }
}
