#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! A repository of the token's GitHub account.

use nook_auth2::ProviderPrincipal;
use nook_event_log::KeyringMountTarget;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::{
    DEFAULT_GITHUB_REPO_NAME, ProviderSecretText, ProviderTargetKey, StorageConnection,
    StoredGithubRepository,
};

/// A GitHub repository and the token that reaches it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GithubProvider {
    pub repository: StoredGithubRepository,
    pub token: ProviderSecretText,
}

impl StoredGithubRepository {
    /// The repository a row or a draft connects to: its name, or `nook`.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Repository(name) if !name.trim().is_empty() => name.trim(),
            Self::Repository(_) | Self::DefaultRepository => DEFAULT_GITHUB_REPO_NAME,
        }
    }

    /// `GitHub · name`, or `GitHub` for the default repository.
    #[must_use]
    pub fn label(&self) -> String {
        match self.name() {
            DEFAULT_GITHUB_REPO_NAME => "GitHub".to_owned(),
            name => format!("GitHub · {name}"),
        }
    }
}

impl From<&GithubProvider> for ProviderTargetKey {
    /// One repository of one token is one target; repository names compare
    /// without case.
    fn from(github: &GithubProvider) -> Self {
        ProviderPrincipal::Github(&github.token).at(format!(
            "github:{}",
            github.repository.name().to_lowercase()
        ))
    }
}

impl From<&GithubProvider> for nook_event_log::KeyringMountTargetV1 {
    fn from(github: &GithubProvider) -> Self {
        KeyringMountTarget::Github {
            repository: github.repository.name().to_owned(),
        }
    }
}

impl From<GithubProvider> for StorageConnection {
    fn from(github: GithubProvider) -> Self {
        StorageConnection::Github {
            token: github.token,
            repo: github.repository.name().to_owned(),
        }
    }
}

impl GithubProvider {
    /// The detail line: the repository and a hint of its token.
    #[must_use]
    pub fn storage_detail(&self) -> String {
        self.token.github_storage_detail(self.repository.name())
    }

    pub(crate) fn transition_secrets<E>(
        &self,
        mut transition: impl FnMut(&ProviderSecretText) -> Result<ProviderSecretText, E>,
    ) -> Result<Self, E> {
        Ok(Self {
            repository: self.repository.clone(),
            token: transition(&self.token)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::GithubProvider;
    use crate::{
        KeyringMountTarget, ProviderSecretText, ProviderTargetKey, StorageConnection,
        StoredGithubRepository,
    };

    impl GithubProvider {
        pub(crate) fn fixture(repository: &str, token: &str) -> anyhow::Result<Self> {
            Ok(Self {
                repository: StoredGithubRepository::Repository(repository.to_owned()),
                token: ProviderSecretText::try_from(token.to_owned())?,
            })
        }
    }

    #[test]
    fn a_repository_names_its_label_detail_key_and_mount() -> anyhow::Result<()> {
        let named = GithubProvider::fixture(" Team-Vault ", "github_pat_11AAAAAAAAAAAAAA")?;
        assert_eq!(named.repository.label(), "GitHub · Team-Vault");
        assert_eq!(named.storage_detail(), "Team-Vault · github_pat_11A…");
        assert_eq!(
            KeyringMountTarget::from(&named),
            KeyringMountTarget::Github {
                repository: "Team-Vault".to_owned()
            }
        );
        assert_eq!(
            ProviderTargetKey::from(&named),
            ProviderTargetKey::from(&GithubProvider::fixture(
                "team-vault",
                "github_pat_11AAAAAAAAAAAAAA"
            )?)
        );
        assert_ne!(
            ProviderTargetKey::from(&named),
            ProviderTargetKey::from(&GithubProvider::fixture("team-vault", "ghp_other")?)
        );
        for default in [
            StoredGithubRepository::DefaultRepository,
            StoredGithubRepository::Repository(" ".to_owned()),
            StoredGithubRepository::Repository("nook".to_owned()),
        ] {
            assert_eq!(default.label(), "GitHub");
            assert_eq!(default.name(), "nook");
        }
        let StorageConnection::Github { token, repo } = StorageConnection::from(named) else {
            anyhow::bail!("a GitHub row connects to GitHub");
        };
        assert_eq!(
            token,
            ProviderSecretText::try_from("github_pat_11AAAAAAAAAAAAAA".to_owned())?
        );
        assert_eq!(repo, "Team-Vault");
        Ok(())
    }
}
