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
/// use nook_core::{ProviderDraft, S3KeyDraft};
/// fn wrong_key(draft: ProviderDraft, key: &S3KeyDraft) -> anyhow::Result<()> {
///     let invitation = draft.awaiting_github_token()?;
///     invitation.with_s3_key(key);
///     Ok(())
/// }
/// ```
/// ```compile_fail,E0382
/// use nook_core::{ProviderDraft, S3KeyDraft};
/// fn reuse(draft: ProviderDraft, key: &S3KeyDraft) -> anyhow::Result<()> {
///     let invitation = draft.awaiting_s3_key()?;
///     let first = invitation.with_s3_key(key);
///     let second = invitation.with_s3_key(key);
///     Ok(())
/// }
/// ```
pub struct ProviderSetup<State> {
    pub(super) state: State,
}

impl ProviderDraft {
    /// Check the incoming draft before parsing a token, so a stale request
    /// still reports the original credential mismatch.
    pub fn awaiting_github_token(self) -> ValidationResult<ProviderSetup<StoredGithubRepository>> {
        let Setup::Pending(PendingSetup::GithubToken(waiting)) = Setup::from(self) else {
            return Err(ValidationError::EnrollmentCredentialMismatch);
        };
        Ok(waiting)
    }

    pub fn awaiting_s3_key(self) -> ValidationResult<ProviderSetup<S3Location>> {
        let Setup::Pending(PendingSetup::S3Key(waiting)) = Setup::from(self) else {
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
        match oauth.into_bound() {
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

impl PendingSetup {
    pub(in super::super) fn gap(self) -> ProviderDraftGap {
        match self {
            Self::LocalFolder => ProviderDraftGap::LocalFolder,
            Self::GithubToken(_) => ProviderDraftGap::GithubToken,
            Self::OAuth(pending) => pending.gap(),
            Self::S3Connection => ProviderDraftGap::S3Connection,
            Self::S3Key(_) => ProviderDraftGap::S3Key,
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
            ProviderDraft::OauthFile(oauth) => match oauth.into_bound() {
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

impl RemoteSetup {
    /// Move the exact credential into the transport. Drop unused account
    /// metadata, expiry and spare S3 keys together with the setup.
    pub(super) fn connect(self) -> StorageConnection {
        match self {
            Self::Github(github) => StorageConnection::Github {
                repo: github.repository.name().to_owned(),
                token: github.token,
            },
            Self::OAuth(OAuthFileProvider::GoogleDrive(drive)) => StorageConnection::GoogleDrive {
                token: drive.authorization.access_token,
                folder_id: drive.folder_id,
            },
            Self::OAuth(OAuthFileProvider::ICloud(icloud)) => StorageConnection::ICloud {
                token: icloud.web_auth_token,
                share_target: icloud.share_target,
            },
            Self::S3(mut connection) => {
                connection.spare_keys.clear();
                StorageConnection::S3 { connection }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GithubPat, ProviderDraft, S3Connection, S3Draft, ValidationError};
    use crate::{ProviderKind, StoredProvider};

    #[test]
    fn invitation_admission_rejects_stale_or_cross_provider_requests() -> anyhow::Result<()> {
        let github = ProviderDraft::begin(ProviderKind::Github).awaiting_github_token()?;
        let entered = github.with_github_token(GithubPat::parse(" github_pat_TEST-ONLY ")?)?;
        assert_eq!(
            entered.token,
            crate::ProviderSecretText::try_from("github_pat_TEST-ONLY".to_owned())?
        );
        assert_eq!(GithubPat::parse(" "), Err(ValidationError::GithubPatEmpty));
        assert!(matches!(
            ProviderDraft::from(StoredProvider::Github(entered)).awaiting_github_token(),
            Err(ValidationError::EnrollmentCredentialMismatch)
        ));
        let connection = S3Connection::fixture()?;
        assert!(matches!(
            ProviderDraft::S3(S3Draft::AwaitingKey(connection.location())).awaiting_github_token(),
            Err(ValidationError::EnrollmentCredentialMismatch)
        ));
        for draft in [
            ProviderDraft::begin(ProviderKind::S3),
            ProviderDraft::from(StoredProvider::S3(connection)),
            ProviderDraft::begin(ProviderKind::Github),
        ] {
            assert!(matches!(
                draft.awaiting_s3_key(),
                Err(ValidationError::S3StorageTargetInvalid)
            ));
        }
        Ok(())
    }
}
