#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use std::fmt;

use super::{DEFAULT_GITHUB_REPO_NAME, ValidationError, ValidationResult};

/// Validated GitHub repository name (not `owner/name`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GithubRepoName(String);

impl GithubRepoName {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let repo = if raw.trim().is_empty() {
            DEFAULT_GITHUB_REPO_NAME.to_owned()
        } else {
            raw.trim().to_owned()
        };
        if repo.len() > 100 {
            return Err(ValidationError::GithubRepoLength);
        }
        if repo == "." || repo == ".." {
            return Err(ValidationError::GithubRepoInvalid);
        }
        if !repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return Err(ValidationError::GithubRepoChars);
        }
        Ok(Self(repo))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for GithubRepoName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for GithubRepoName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GithubPatMask;

    #[test]
    fn validate_github_repo_name_defaults_and_rejects_invalid() -> anyhow::Result<()> {
        assert_eq!(
            GithubRepoName::parse("  ")?.as_str(),
            DEFAULT_GITHUB_REPO_NAME
        );
        assert_eq!(GithubRepoName::parse("work-vault")?.as_str(), "work-vault");
        assert!(GithubRepoName::parse(".").is_err());
        assert!(GithubRepoName::parse("bad name").is_err());
        Ok(())
    }

    #[test]
    fn mask_github_pat_named_states() {
        assert_eq!(GithubPatMask::from("   "), GithubPatMask::NoToken);
        assert_eq!(GithubPatMask::from(""), GithubPatMask::NoToken);
        assert_eq!(
            GithubPatMask::from("github_pat_11AAAAAAAAAA"),
            GithubPatMask::Hint("github_pat_11A…".to_owned())
        );
        assert_eq!(
            GithubPatMask::from("ghp_1234567890ABCDEF"),
            GithubPatMask::Hint("ghp_123456…".to_owned())
        );
        assert_eq!(
            GithubPatMask::from("ghp_short"),
            GithubPatMask::Hint("••••".to_owned())
        );
    }
}
