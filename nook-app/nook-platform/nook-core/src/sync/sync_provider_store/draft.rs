#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! The provider being set up: the one value the web keeps from the picker
//! until it is saved and connected.
//!
//! Each provider states what its setup has gathered as named dimensions; a
//! complete draft converts into its stored provider with no defaults, and an
//! incomplete one names the [`ProviderDraftGap`] that stops it.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::errors::{ValidationError, ValidationResult};
use crate::{
    DraftStorageConnection, GithubPat, GithubProvider, LocalFolderProvider, OAuthFilePreset,
    OAuthFileProvider, ProviderKind, ProviderSecretText, S3Connection, S3DraftValidation,
    S3KeyDraft, S3Location, StagedStorageConnection, StorageConnection, StoredGithubRepository,
    StoredProvider,
};

mod oauth_file;

pub use oauth_file::{
    GoogleDriveAccess, GoogleDriveDraft, GoogleDriveFolder, GoogleDriveFolderBinding,
    GoogleDriveSignIn, GoogleDriveSignInRequest, ICloudAccess, ICloudDraft, ICloudShare,
    ICloudShareBinding, ICloudSignIn, ICloudSignInRequest, OAuthFileDraft, ProviderDraftMismatch,
};

/// The provider being set up, tagged by its `type` like a stored provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProviderDraft {
    Local {},
    LocalFolder(LocalFolderDraft),
    Github(GithubDraft),
    OauthFile(OAuthFileDraft),
    S3(S3Draft),
}

/// A local folder before and after the browser's folder picker chose one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
pub enum LocalFolderDraft {
    AwaitingFolder {},
    Selected(LocalFolderProvider),
}

/// A GitHub repository and the token typed for it so far.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GithubDraft {
    pub repository: StoredGithubRepository,
    pub token: GithubDraftToken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum GithubDraftToken {
    AwaitingToken,
    Entered(ProviderSecretText),
}

/// What the GitHub setup form holds. The typed token is wiped when the form
/// is dropped.
#[derive(Deserialize, Tsify, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GithubDraftForm {
    pub token: String,
    #[zeroize(skip)]
    pub repository: String,
}

/// An S3 location before and after its setup form validated. An invite
/// that leaves the key to the new device names the location already: the
/// form then asks only for the key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
pub enum S3Draft {
    AwaitingConnection {},
    AwaitingKey(S3Location),
    Ready(S3Connection),
}

/// Why a draft cannot become a provider row or connect yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderDraftGap {
    LocalFolder,
    GithubToken,
    #[serde(rename = "oauthSignIn")]
    OAuthSignIn,
    SharedTarget,
    S3Connection,
    S3Key,
}

/// Whether a draft holds the credentials its provider needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", content = "gap", rename_all = "camelCase")]
pub enum ProviderCredentialReadiness {
    Ready,
    Required(ProviderDraftGap),
}

impl From<ProviderDraftGap> for keys::ErrorsKey {
    /// The message a connect or save that the gap stops reports.
    fn from(gap: ProviderDraftGap) -> Self {
        match gap {
            ProviderDraftGap::LocalFolder => keys::ErrorsKey::LocalBackupFolderRequired,
            ProviderDraftGap::GithubToken => keys::ErrorsKey::ValidationGithubPatEmpty,
            ProviderDraftGap::OAuthSignIn => keys::ErrorsKey::ValidationOauthAccessTokenEmpty,
            ProviderDraftGap::SharedTarget => {
                keys::ErrorsKey::ValidationSharedStorageTargetRequired
            }
            ProviderDraftGap::S3Connection => keys::ErrorsKey::ValidationS3StorageTargetInvalid,
            ProviderDraftGap::S3Key => keys::ErrorsKey::ValidationS3AccessKeyIdRequired,
        }
    }
}

/// The form's text, trimmed once: a blank token is not entered yet and a
/// blank repository is the default one.
impl From<GithubDraftForm> for GithubDraft {
    fn from(form: GithubDraftForm) -> Self {
        let token = match ProviderSecretText::try_from(form.token.trim().to_owned()) {
            Ok(token) => GithubDraftToken::Entered(token),
            Err(_) => GithubDraftToken::AwaitingToken,
        };
        let repository = match form.repository.trim() {
            "" => StoredGithubRepository::DefaultRepository,
            name => StoredGithubRepository::Repository(name.to_owned()),
        };
        Self { repository, token }
    }
}

impl From<ProviderKind> for ProviderDraft {
    /// A new setup of `kind`, with every dimension still awaiting.
    fn from(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Local => Self::Local {},
            ProviderKind::LocalFolder => Self::LocalFolder(LocalFolderDraft::AwaitingFolder {}),
            ProviderKind::Github => Self::Github(GithubDraft {
                repository: StoredGithubRepository::DefaultRepository,
                token: GithubDraftToken::AwaitingToken,
            }),
            ProviderKind::OauthFile(preset) => Self::OauthFile(OAuthFileDraft::from(preset)),
            ProviderKind::S3 => Self::S3(S3Draft::AwaitingConnection {}),
        }
    }
}

impl From<&ProviderDraft> for ProviderKind {
    fn from(draft: &ProviderDraft) -> Self {
        match draft {
            ProviderDraft::Local {} => ProviderKind::Local,
            ProviderDraft::LocalFolder(_) => ProviderKind::LocalFolder,
            ProviderDraft::Github(_) => ProviderKind::Github,
            ProviderDraft::OauthFile(oauth) => {
                ProviderKind::OauthFile(OAuthFilePreset::from(oauth))
            }
            ProviderDraft::S3(_) => ProviderKind::S3,
        }
    }
}

impl TryFrom<ProviderDraft> for StoredProvider {
    type Error = ProviderDraftGap;

    /// The stored provider a complete draft becomes, or what it still lacks.
    fn try_from(draft: ProviderDraft) -> Result<Self, Self::Error> {
        match draft {
            ProviderDraft::Local {} => Ok(StoredProvider::Local {}),
            ProviderDraft::LocalFolder(LocalFolderDraft::Selected(folder)) => {
                Ok(StoredProvider::LocalFolder(folder))
            }
            ProviderDraft::LocalFolder(LocalFolderDraft::AwaitingFolder {}) => {
                Err(ProviderDraftGap::LocalFolder)
            }
            ProviderDraft::Github(GithubDraft {
                repository,
                token: GithubDraftToken::Entered(token),
            }) => Ok(StoredProvider::Github(GithubProvider { repository, token })),
            ProviderDraft::Github(GithubDraft {
                token: GithubDraftToken::AwaitingToken,
                ..
            }) => Err(ProviderDraftGap::GithubToken),
            ProviderDraft::OauthFile(oauth) => {
                OAuthFileProvider::try_from(oauth).map(StoredProvider::OauthFile)
            }
            ProviderDraft::S3(S3Draft::Ready(connection)) => Ok(StoredProvider::S3(connection)),
            ProviderDraft::S3(S3Draft::AwaitingConnection {}) => {
                Err(ProviderDraftGap::S3Connection)
            }
            ProviderDraft::S3(S3Draft::AwaitingKey(_)) => Err(ProviderDraftGap::S3Key),
        }
    }
}

impl From<ProviderDraft> for DraftStorageConnection {
    /// Where the manager opens a vault through this draft, or what it lacks.
    /// A local folder in any stage opens this browser's store, as it syncs
    /// beside it; every other draft must be complete.
    fn from(draft: ProviderDraft) -> Self {
        match draft {
            ProviderDraft::Local {} | ProviderDraft::LocalFolder(_) => {
                DraftStorageConnection::Ready {
                    connection: StorageConnection::Local,
                }
            }
            remote => match StoredProvider::try_from(remote) {
                Ok(provider) => DraftStorageConnection::Ready {
                    connection: StorageConnection::from(provider),
                },
                Err(gap) => DraftStorageConnection::Incomplete { gap },
            },
        }
    }
}

impl From<ProviderDraft> for StagedStorageConnection {
    /// The remote connection a staged setup can open, if it is complete.
    fn from(draft: ProviderDraft) -> Self {
        match draft {
            ProviderDraft::Local {} | ProviderDraft::LocalFolder(_) => {
                StagedStorageConnection::Incomplete
            }
            remote => match StoredProvider::try_from(remote) {
                Ok(provider) => StagedStorageConnection::Ready(StorageConnection::from(provider)),
                Err(_) => StagedStorageConnection::Incomplete,
            },
        }
    }
}

impl From<&ProviderDraft> for ProviderCredentialReadiness {
    /// Whether the credentials exist: a signed-in OAuth draft is ready before
    /// its shared target is bound.
    fn from(draft: &ProviderDraft) -> Self {
        match draft {
            ProviderDraft::Local {}
            | ProviderDraft::LocalFolder(LocalFolderDraft::Selected(_))
            | ProviderDraft::Github(GithubDraft {
                token: GithubDraftToken::Entered(_),
                ..
            })
            | ProviderDraft::S3(S3Draft::Ready(_)) => ProviderCredentialReadiness::Ready,
            ProviderDraft::LocalFolder(LocalFolderDraft::AwaitingFolder {}) => {
                ProviderCredentialReadiness::Required(ProviderDraftGap::LocalFolder)
            }
            ProviderDraft::Github(GithubDraft {
                token: GithubDraftToken::AwaitingToken,
                ..
            }) => ProviderCredentialReadiness::Required(ProviderDraftGap::GithubToken),
            ProviderDraft::OauthFile(oauth) => ProviderCredentialReadiness::from(oauth),
            ProviderDraft::S3(S3Draft::AwaitingConnection {}) => {
                ProviderCredentialReadiness::Required(ProviderDraftGap::S3Connection)
            }
            ProviderDraft::S3(S3Draft::AwaitingKey(_)) => {
                ProviderCredentialReadiness::Required(ProviderDraftGap::S3Key)
            }
        }
    }
}

impl ProviderDraft {
    /// An S3 draft that names its location, with a key typed for it: the
    /// key is validated field by field as the setup form's is.
    pub fn with_s3_key(self, key: &S3KeyDraft) -> ValidationResult<S3DraftValidation> {
        match self {
            Self::S3(S3Draft::AwaitingKey(location)) => Ok(location.with_key(key)),
            Self::Local {}
            | Self::LocalFolder(_)
            | Self::Github(_)
            | Self::OauthFile(_)
            | Self::S3(S3Draft::AwaitingConnection {} | S3Draft::Ready(_)) => {
                Err(ValidationError::S3StorageTargetInvalid)
            }
        }
    }

    /// A GitHub draft that awaits its token, with the token typed for it.
    pub fn with_github_token(self, token: &str) -> ValidationResult<Self> {
        match self {
            Self::Github(GithubDraft {
                repository,
                token: GithubDraftToken::AwaitingToken,
            }) => Ok(Self::Github(GithubDraft {
                repository,
                token: GithubDraftToken::Entered(ProviderSecretText::try_from(
                    GithubPat::parse(token.trim())?.into_inner(),
                )?),
            })),
            Self::Local {}
            | Self::LocalFolder(_)
            | Self::Github(_)
            | Self::OauthFile(_)
            | Self::S3(_) => Err(ValidationError::EnrollmentCredentialMismatch),
        }
    }

    /// The label the setup shows. A local folder and an OAuth draft read as
    /// their provider; an S3 draft names its location once it is ready.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Local {} => "This device".to_owned(),
            Self::LocalFolder(_) => "Local backup".to_owned(),
            Self::Github(github) => github.repository.label(),
            Self::OauthFile(oauth) => OAuthFilePreset::from(oauth).provider_label().to_owned(),
            Self::S3(S3Draft::Ready(connection)) => connection.label(),
            Self::S3(S3Draft::AwaitingKey(location)) => location.label(),
            Self::S3(S3Draft::AwaitingConnection {}) => "S3".to_owned(),
        }
    }
}

/// A saved provider as the draft of its complete setup.
impl From<StoredProvider> for ProviderDraft {
    fn from(provider: StoredProvider) -> Self {
        match provider {
            StoredProvider::Local {} => Self::Local {},
            StoredProvider::LocalFolder(folder) => {
                Self::LocalFolder(LocalFolderDraft::Selected(folder))
            }
            StoredProvider::Github(GithubProvider { repository, token }) => {
                Self::Github(GithubDraft {
                    repository,
                    token: GithubDraftToken::Entered(token),
                })
            }
            StoredProvider::OauthFile(oauth) => Self::OauthFile(OAuthFileDraft::from(oauth)),
            StoredProvider::S3(connection) => Self::S3(S3Draft::Ready(connection)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GithubDraft, GithubDraftForm, GithubDraftToken, LocalFolderDraft,
        ProviderCredentialReadiness, ProviderDraft, ProviderDraftGap, S3Draft,
    };
    use crate::{
        DraftStorageConnection, OAuthFilePreset, ProviderKind, S3Connection, S3Location,
        StagedStorageConnection, StorageConnection, StoredGithubRepository, StoredProvider,
    };
    use nook_i18n::keys;
    use serde_json::json;

    const KINDS: [ProviderKind; 6] = [
        ProviderKind::Local,
        ProviderKind::LocalFolder,
        ProviderKind::Github,
        ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive),
        ProviderKind::OauthFile(OAuthFilePreset::ICloud),
        ProviderKind::S3,
    ];

    #[test]
    fn a_new_draft_of_each_kind_awaits_every_dimension() {
        let local = ProviderDraft::from(ProviderKind::Local);
        assert_eq!(ProviderKind::from(&local), ProviderKind::Local);
        assert_eq!(
            ProviderCredentialReadiness::from(&local),
            ProviderCredentialReadiness::Ready
        );
        assert_eq!(
            StoredProvider::try_from(local),
            Ok(StoredProvider::Local {})
        );
        for (kind, gap) in [
            (ProviderKind::LocalFolder, ProviderDraftGap::LocalFolder),
            (ProviderKind::Github, ProviderDraftGap::GithubToken),
            (
                ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive),
                ProviderDraftGap::OAuthSignIn,
            ),
            (
                ProviderKind::OauthFile(OAuthFilePreset::ICloud),
                ProviderDraftGap::OAuthSignIn,
            ),
            (ProviderKind::S3, ProviderDraftGap::S3Connection),
        ] {
            let draft = ProviderDraft::from(kind);
            assert_eq!(ProviderKind::from(&draft), kind);
            assert_eq!(
                ProviderCredentialReadiness::from(&draft),
                ProviderCredentialReadiness::Required(gap)
            );
            assert_eq!(StoredProvider::try_from(draft), Err(gap));
        }
    }

    #[test]
    fn a_saved_provider_is_the_draft_of_its_complete_setup() -> anyhow::Result<()> {
        for provider in StoredProvider::every_fixture()? {
            let draft = ProviderDraft::from(provider.clone());
            assert_eq!(ProviderKind::from(&draft), ProviderKind::from(&provider));
            assert_eq!(
                ProviderCredentialReadiness::from(&draft),
                ProviderCredentialReadiness::Ready
            );
            let wire = serde_json::to_value(&draft)?;
            assert_eq!(serde_json::from_value::<ProviderDraft>(wire)?, draft);
            assert_eq!(StoredProvider::try_from(draft), Ok(provider));
        }
        Ok(())
    }

    #[test]
    fn a_draft_connects_only_when_complete_and_a_folder_opens_this_browser() -> anyhow::Result<()> {
        for draft in [
            ProviderDraft::from(ProviderKind::Local),
            ProviderDraft::from(ProviderKind::LocalFolder),
            ProviderDraft::from(StoredProvider::local_folder_fixture()?),
        ] {
            assert_eq!(
                DraftStorageConnection::from(draft.clone()),
                DraftStorageConnection::Ready {
                    connection: StorageConnection::Local
                }
            );
            assert_eq!(
                StagedStorageConnection::from(draft),
                StagedStorageConnection::Incomplete
            );
        }
        for (kind, gap) in [
            (ProviderKind::Github, ProviderDraftGap::GithubToken),
            (ProviderKind::S3, ProviderDraftGap::S3Connection),
            (
                ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive),
                ProviderDraftGap::OAuthSignIn,
            ),
        ] {
            let draft = ProviderDraft::from(kind);
            assert_eq!(
                DraftStorageConnection::from(draft.clone()),
                DraftStorageConnection::Incomplete { gap }
            );
            assert_eq!(
                StagedStorageConnection::from(draft),
                StagedStorageConnection::Incomplete
            );
        }
        let github = ProviderDraft::from(StoredProvider::github_fixture()?);
        let StagedStorageConnection::Ready(StorageConnection::Github { repo, .. }) =
            StagedStorageConnection::from(github.clone())
        else {
            anyhow::bail!("a complete GitHub draft is staged ready");
        };
        assert_eq!(repo, "team-vault");
        assert!(matches!(
            DraftStorageConnection::from(github),
            DraftStorageConnection::Ready {
                connection: StorageConnection::Github { .. }
            }
        ));
        Ok(())
    }

    #[test]
    fn each_gap_names_its_connect_wording() {
        for (gap, connect) in [
            (
                ProviderDraftGap::LocalFolder,
                keys::ErrorsKey::LocalBackupFolderRequired,
            ),
            (
                ProviderDraftGap::GithubToken,
                keys::ErrorsKey::ValidationGithubPatEmpty,
            ),
            (
                ProviderDraftGap::OAuthSignIn,
                keys::ErrorsKey::ValidationOauthAccessTokenEmpty,
            ),
            (
                ProviderDraftGap::SharedTarget,
                keys::ErrorsKey::ValidationSharedStorageTargetRequired,
            ),
            (
                ProviderDraftGap::S3Connection,
                keys::ErrorsKey::ValidationS3StorageTargetInvalid,
            ),
            (
                ProviderDraftGap::S3Key,
                keys::ErrorsKey::ValidationS3AccessKeyIdRequired,
            ),
        ] {
            assert_eq!(keys::ErrorsKey::from(gap), connect);
        }
    }

    #[test]
    fn a_draft_labels_its_provider_and_a_ready_s3_location() -> anyhow::Result<()> {
        for (kind, label) in KINDS.into_iter().zip([
            "This device",
            "Local backup",
            "GitHub",
            "Google Drive",
            "iCloud",
            "S3",
        ]) {
            assert_eq!(ProviderDraft::from(kind).label(), label);
        }
        assert_eq!(
            ProviderDraft::from(StoredProvider::s3_fixture()?).label(),
            "S3 · nook-dev/e2e/run-1"
        );
        assert_eq!(
            ProviderDraft::from(StoredProvider::local_folder_fixture()?).label(),
            "Local backup"
        );
        assert_eq!(
            ProviderDraft::from(StoredProvider::github_fixture()?).label(),
            "GitHub · team-vault"
        );
        Ok(())
    }

    #[test]
    fn an_s3_draft_awaiting_its_key_names_the_location_and_waits_for_the_key() -> anyhow::Result<()>
    {
        let connection = S3Connection::fixture()?;
        let draft = ProviderDraft::S3(S3Draft::AwaitingKey(S3Location::from(connection)));
        assert_eq!(ProviderKind::from(&draft), ProviderKind::S3);
        assert_eq!(draft.label(), "S3 · nook-dev/e2e/run-1");
        assert_eq!(
            ProviderCredentialReadiness::from(&draft),
            ProviderCredentialReadiness::Required(ProviderDraftGap::S3Key)
        );
        assert_eq!(
            DraftStorageConnection::from(draft.clone()),
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::S3Key
            }
        );
        let wire = serde_json::to_value(&draft)?;
        assert_eq!(wire.get("state"), Some(&json!("awaitingKey")));
        assert!(wire.get("accessKeyId").is_none());
        assert_eq!(serde_json::from_value::<ProviderDraft>(wire)?, draft);
        assert_eq!(
            StoredProvider::try_from(draft),
            Err(ProviderDraftGap::S3Key)
        );
        Ok(())
    }

    #[test]
    fn a_draft_awaiting_its_key_takes_only_a_key_of_its_kind() -> anyhow::Result<()> {
        use crate::{S3DraftValidation, S3KeyDraft, ValidationError};
        let connection = S3Connection::fixture()?;
        let awaiting = ProviderDraft::S3(S3Draft::AwaitingKey(S3Location::from(connection)));
        let key = S3KeyDraft {
            access_key_id: "device-a".to_owned(),
            secret_access_key: "TEST-ONLY-device-a-secret-not-real".to_owned(),
        };
        assert_eq!(
            awaiting.clone().with_s3_key(&key)?,
            S3DraftValidation::Valid {
                configuration: S3Connection::fixture()?
            }
        );
        assert_eq!(
            ProviderDraft::from(ProviderKind::S3).with_s3_key(&key),
            Err(ValidationError::S3StorageTargetInvalid)
        );
        let github = ProviderDraft::from(ProviderKind::Github);
        let entered = github.clone().with_github_token(" github_pat_TEST-ONLY ")?;
        let ProviderDraft::Github(GithubDraft {
            token: GithubDraftToken::Entered(token),
            ..
        }) = &entered
        else {
            anyhow::bail!("a typed token is entered");
        };
        assert_eq!(token.expose(), "github_pat_TEST-ONLY");
        assert_eq!(
            github.with_github_token(" "),
            Err(ValidationError::GithubPatEmpty)
        );
        assert_eq!(
            entered.with_github_token("github_pat_TEST-ONLY-2"),
            Err(ValidationError::EnrollmentCredentialMismatch)
        );
        assert_eq!(
            awaiting.with_github_token("github_pat_TEST-ONLY"),
            Err(ValidationError::EnrollmentCredentialMismatch)
        );
        Ok(())
    }

    #[test]
    fn the_github_form_is_trimmed_once_into_its_draft() -> anyhow::Result<()> {
        let typed: GithubDraftForm = serde_json::from_value(json!({
            "token": "  github_pat_TEST-ONLY  ",
            "repository": " team-vault ",
        }))?;
        let draft = GithubDraft::from(typed);
        assert_eq!(
            draft.repository,
            StoredGithubRepository::Repository("team-vault".to_owned())
        );
        let GithubDraftToken::Entered(token) = &draft.token else {
            anyhow::bail!("a typed token is entered");
        };
        assert_eq!(token.expose(), "github_pat_TEST-ONLY");
        let blank = GithubDraft::from(GithubDraftForm {
            token: " \t".to_owned(),
            repository: String::new(),
        });
        assert_eq!(blank.token, GithubDraftToken::AwaitingToken);
        assert_eq!(blank.repository, StoredGithubRepository::DefaultRepository);
        Ok(())
    }

    #[test]
    fn a_draft_reads_back_only_in_its_tagged_shape() -> anyhow::Result<()> {
        assert_eq!(
            serde_json::to_value(ProviderDraft::from(ProviderKind::OauthFile(
                OAuthFilePreset::GoogleDrive
            )))?,
            json!({
                "type": "oauth-file",
                "preset": "google-drive",
                "signIn": { "state": "awaitingSignIn" },
                "folder": { "state": "notConnected" },
            })
        );
        assert_eq!(
            serde_json::to_value(ProviderDraft::LocalFolder(
                LocalFolderDraft::AwaitingFolder {}
            ))?,
            json!({ "type": "local-folder", "state": "awaitingFolder" })
        );
        assert_eq!(
            serde_json::to_value(ProviderDraft::S3(S3Draft::AwaitingConnection {}))?,
            json!({ "type": "s3", "state": "awaitingConnection" })
        );
        for damaged in [
            json!({ "type": "local", "token": "x" }),
            json!({ "type": "local-folder", "state": "awaitingFolder", "handleId": "h" }),
            json!({ "type": "github", "repository": { "state": "defaultRepository" } }),
            json!({ "type": "s3", "state": "ready" }),
            json!({
                "type": "oauth-file",
                "preset": "icloud",
                "signIn": { "state": "awaitingSignIn" },
                "folder": { "state": "notConnected" },
            }),
        ] {
            assert!(
                serde_json::from_value::<ProviderDraft>(damaged.clone()).is_err(),
                "{damaged}"
            );
        }
        Ok(())
    }
}
