//! Admission of the editable wire draft. Only a validated remote setup
//! can be staged, and only a mount can enter duplicate handling.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::oauth_file::PendingOAuth;
use super::{
    GithubDraft, GithubDraftToken, LocalFolderDraft, ProviderDraft, ProviderDraftGap, S3Draft,
};
use crate::errors::{ValidationError, ValidationResult};
use crate::{
    GithubPat, GithubProvider, LocalFolderProvider, OAuthFileProvider, S3Connection,
    S3DraftValidation, S3KeyDraft, S3Location, StorageConnection, StoredGithubRepository,
    StoredProvider,
};

/// An admitted step in provider setup. A repository waiting for a PAT
/// cannot accept an S3 key, and neither step can be completed twice.
///
/// ```compile_fail,E0599
/// use nook_core::{ProviderDraft, ProviderSetup, S3KeyDraft, StoredGithubRepository};
/// fn wrong_key(draft: ProviderDraft, key: &S3KeyDraft) -> anyhow::Result<()> {
///     let invitation = ProviderSetup::<StoredGithubRepository>::try_from(draft)?;
///     invitation.with_s3_key(key);
///     Ok(())
/// }
/// ```
/// ```compile_fail,E0382
/// use nook_core::{ProviderDraft, ProviderSetup, S3KeyDraft, S3Location};
/// fn reuse(draft: ProviderDraft, key: &S3KeyDraft) -> anyhow::Result<()> {
///     let invitation = ProviderSetup::<S3Location>::try_from(draft)?;
///     let first = invitation.with_s3_key(key);
///     let second = invitation.with_s3_key(key);
///     Ok(())
/// }
/// ```
pub struct ProviderSetup<State> {
    pub(super) state: State,
}

impl TryFrom<ProviderDraft> for ProviderSetup<StoredGithubRepository> {
    type Error = ValidationError;

    /// Check the incoming draft before parsing a token, so a stale request
    /// still reports the original credential mismatch.
    fn try_from(draft: ProviderDraft) -> ValidationResult<Self> {
        let Setup::Pending(PendingSetup::GithubToken(waiting)) = Setup::from(draft) else {
            return Err(ValidationError::EnrollmentCredentialMismatch);
        };
        Ok(waiting)
    }
}

impl TryFrom<ProviderDraft> for ProviderSetup<S3Location> {
    type Error = ValidationError;

    fn try_from(draft: ProviderDraft) -> ValidationResult<Self> {
        let Setup::Pending(PendingSetup::S3Key(waiting)) = Setup::from(draft) else {
            return Err(ValidationError::S3StorageTargetInvalid);
        };
        Ok(waiting)
    }
}

impl ProviderSetup<StoredGithubRepository> {
    pub fn with_github_token(self, token: GithubPat) -> ValidationResult<GithubProvider> {
        Ok(GithubProvider {
            repository: self.state,
            token: token.try_into()?,
        })
    }
}

impl ProviderSetup<S3Location> {
    #[must_use]
    pub fn with_s3_key(self, key: &S3KeyDraft) -> S3DraftValidation {
        self.state.with_key(key)
    }
}

/// Existing setup may keep an unfinished draft. Only a bound OAuth
/// provider has authorization that can be applied to an earlier row.
pub(in super::super) enum SignInProjection {
    Unchanged(ProviderDraft),
    Bound(OAuthFileProvider),
}

impl From<ProviderDraft> for SignInProjection {
    fn from(draft: ProviderDraft) -> Self {
        let ProviderDraft::OauthFile(oauth) = draft else {
            return Self::Unchanged(draft);
        };
        match OAuthFileProvider::try_from(oauth) {
            Ok(provider) => Self::Bound(provider),
            Err(pending) => Self::Unchanged(ProviderDraft::OauthFile(pending.into())),
        }
    }
}

pub(in super::super) enum Setup {
    Browser,
    Mount(Mount),
    Pending(PendingSetup),
}

pub(in super::super) enum Mount {
    Folder(LocalFolderProvider),
    Remote(RemoteSetup),
}

pub(in super::super) enum RemoteSetup {
    Github(GithubProvider),
    OAuth(OAuthFileProvider),
    S3(S3Connection),
}

pub(in super::super) enum PendingSetup {
    LocalFolder,
    GithubToken(ProviderSetup<StoredGithubRepository>),
    OAuth(PendingOAuth),
    S3Connection,
    S3Key(ProviderSetup<S3Location>),
}

impl From<PendingSetup> for ProviderDraftGap {
    fn from(pending: PendingSetup) -> Self {
        match pending {
            PendingSetup::LocalFolder => Self::LocalFolder,
            PendingSetup::GithubToken(_) => Self::GithubToken,
            PendingSetup::OAuth(oauth) => oauth.into(),
            PendingSetup::S3Connection => Self::S3Connection,
            PendingSetup::S3Key(_) => Self::S3Key,
        }
    }
}

impl From<ProviderDraft> for Setup {
    fn from(draft: ProviderDraft) -> Self {
        let remote = match draft {
            ProviderDraft::Local {} => return Self::Browser,
            ProviderDraft::LocalFolder(LocalFolderDraft::Selected(folder)) => {
                return Self::Mount(Mount::Folder(folder));
            }
            ProviderDraft::LocalFolder(LocalFolderDraft::AwaitingFolder {}) => {
                return Self::Pending(PendingSetup::LocalFolder);
            }
            ProviderDraft::Github(GithubDraft {
                repository,
                token: GithubDraftToken::Entered(token),
            }) => RemoteSetup::Github(GithubProvider { repository, token }),
            ProviderDraft::Github(GithubDraft {
                repository,
                token: GithubDraftToken::AwaitingToken,
            }) => {
                return Self::Pending(PendingSetup::GithubToken(ProviderSetup {
                    state: repository,
                }));
            }
            ProviderDraft::OauthFile(oauth) => match OAuthFileProvider::try_from(oauth) {
                Ok(bound) => RemoteSetup::OAuth(bound),
                Err(pending) => return Self::Pending(PendingSetup::OAuth(pending)),
            },
            ProviderDraft::S3(S3Draft::Ready(connection)) => RemoteSetup::S3(connection),
            ProviderDraft::S3(S3Draft::AwaitingConnection {}) => {
                return Self::Pending(PendingSetup::S3Connection);
            }
            ProviderDraft::S3(S3Draft::AwaitingKey(state)) => {
                return Self::Pending(PendingSetup::S3Key(ProviderSetup { state }));
            }
        };
        Self::Mount(Mount::Remote(remote))
    }
}

impl From<Mount> for StoredProvider {
    fn from(mount: Mount) -> Self {
        match mount {
            Mount::Folder(folder) => Self::LocalFolder(folder),
            Mount::Remote(RemoteSetup::Github(github)) => Self::Github(github),
            Mount::Remote(RemoteSetup::OAuth(oauth)) => Self::OauthFile(oauth),
            Mount::Remote(RemoteSetup::S3(connection)) => Self::S3(connection),
        }
    }
}

impl From<RemoteSetup> for StorageConnection {
    /// Move the exact credential into the transport. Drop unused account
    /// metadata, expiry and spare S3 keys together with the setup.
    fn from(remote: RemoteSetup) -> Self {
        match remote {
            RemoteSetup::Github(github) => Self::Github {
                repo: github.repository.name().to_owned(),
                token: github.token,
            },
            RemoteSetup::OAuth(OAuthFileProvider::GoogleDrive(drive)) => Self::GoogleDrive {
                token: drive.authorization.access_token,
                folder_id: drive.folder_id,
            },
            RemoteSetup::OAuth(OAuthFileProvider::ICloud(icloud)) => Self::ICloud {
                token: icloud.web_auth_token,
                share_target: icloud.share_target,
            },
            RemoteSetup::S3(mut connection) => {
                connection.spare_keys.clear();
                Self::S3 { connection }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GithubPat, ProviderDraft, ProviderSetup, S3Connection, S3Draft, S3Location,
        StoredGithubRepository, ValidationError,
    };
    use crate::{ProviderKind, StoredProvider};

    #[test]
    fn invitation_admission_rejects_stale_or_cross_provider_requests() -> anyhow::Result<()> {
        let github = ProviderSetup::<StoredGithubRepository>::try_from(ProviderDraft::from(
            ProviderKind::Github,
        ))?;
        let entered = github.with_github_token(GithubPat::parse(" github_pat_TEST-ONLY ")?)?;
        assert_eq!(
            entered.token,
            crate::ProviderSecretText::try_from("github_pat_TEST-ONLY".to_owned())?
        );
        assert_eq!(GithubPat::parse(" "), Err(ValidationError::GithubPatEmpty));
        assert!(matches!(
            ProviderSetup::<StoredGithubRepository>::try_from(ProviderDraft::from(
                StoredProvider::Github(entered)
            )),
            Err(ValidationError::EnrollmentCredentialMismatch)
        ));
        let connection = S3Connection::fixture()?;
        assert!(matches!(
            ProviderSetup::<StoredGithubRepository>::try_from(ProviderDraft::S3(
                S3Draft::AwaitingKey(S3Location::from(connection))
            )),
            Err(ValidationError::EnrollmentCredentialMismatch)
        ));
        for draft in [
            ProviderDraft::from(ProviderKind::S3),
            ProviderDraft::from(StoredProvider::s3_fixture()?),
            ProviderDraft::from(ProviderKind::Github),
        ] {
            assert!(matches!(
                ProviderSetup::<S3Location>::try_from(draft),
                Err(ValidationError::S3StorageTargetInvalid)
            ));
        }
        Ok(())
    }
}
