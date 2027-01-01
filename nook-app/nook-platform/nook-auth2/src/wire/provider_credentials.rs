//! Provider credentials stay redacted while validating a PAT or comparing
//! storage targets. The comparison key never leaves this owner as text.
use super::{ProviderSecretText, ValidationError, ValidationResult};
use crate::OAuthAccountIdentity;
use std::{fmt, mem};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A nonblank, trimmed GitHub personal access token.
#[derive(Clone, PartialEq, Eq, Hash, ZeroizeOnDrop)]
pub struct GithubPat(String);

impl TryFrom<&str> for GithubPat {
    type Error = ValidationError;

    fn try_from(raw: &str) -> ValidationResult<Self> {
        match raw.trim() {
            "" => Err(ValidationError::GithubPatEmpty),
            token => Ok(Self(token.to_owned())),
        }
    }
}

impl TryFrom<&ProviderSecretText> for GithubPat {
    type Error = ValidationError;

    fn try_from(ProviderSecretText(token): &ProviderSecretText) -> ValidationResult<Self> {
        match token.trim() {
            "" => Err(ValidationError::GithubPatEmpty),
            trimmed => Ok(Self(trimmed.to_owned())),
        }
    }
}

impl TryFrom<GithubPat> for ProviderSecretText {
    type Error = ValidationError;

    fn try_from(mut pat: GithubPat) -> ValidationResult<Self> {
        let GithubPat(token) = &mut pat;
        Self::try_from(mem::take(token))
    }
}

impl fmt::Debug for GithubPat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GithubPat([REDACTED])")
    }
}

impl fmt::Display for GithubPat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, formatter)
    }
}

/// The hint never contains an entire token. The UI supplies the missing label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubPatMask {
    NoToken,
    Hint(String),
}

impl From<&str> for GithubPatMask {
    fn from(raw: &str) -> Self {
        match raw.trim() {
            "" => Self::NoToken,
            token => Self::Hint(Self::hint(token)),
        }
    }
}

impl GithubPatMask {
    fn hint(token: &str) -> String {
        let prefix_len = if token.starts_with("github_pat_") {
            14
        } else {
            10
        };
        if token.chars().count() <= prefix_len {
            return "••••".to_owned();
        }
        let mut hint: String = token.chars().take(prefix_len).collect();
        hint.push('…');
        hint
    }
}

impl ProviderSecretText {
    #[must_use]
    pub fn github_storage_detail(&self, repository: &str) -> String {
        let Self(token) = self;
        format!("{repository} · {}", GithubPatMask::hint(token.trim()))
    }
}

/// An OAuth principal prefers its named account. GitHub and unnamed accounts
/// use the exact trimmed token for local duplicate detection.
pub enum ProviderPrincipal<'a> {
    Github(&'a ProviderSecretText),
    OAuth {
        account: &'a OAuthAccountIdentity,
        token: &'a ProviderSecretText,
    },
}

/// Local duplicate detection can include a secret, so the key is redacted
/// and wiped when discarded.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct ProviderTargetKey(String);

impl From<String> for ProviderTargetKey {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl ProviderPrincipal<'_> {
    /// Bind this credential once to its provider's public location prefix.
    #[must_use]
    pub fn at(self, mut target: String) -> ProviderTargetKey {
        target.push(':');
        match self {
            ProviderPrincipal::OAuth {
                account: OAuthAccountIdentity::Email(email),
                ..
            } if !email.trim().is_empty() => target.push_str(email.trim()),
            ProviderPrincipal::Github(ProviderSecretText(token))
            | ProviderPrincipal::OAuth {
                token: ProviderSecretText(token),
                ..
            } => {
                target.push_str(token.trim());
            }
        }
        ProviderTargetKey(target)
    }
}

impl fmt::Debug for ProviderTargetKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ProviderTargetKey([redacted])")
    }
}
