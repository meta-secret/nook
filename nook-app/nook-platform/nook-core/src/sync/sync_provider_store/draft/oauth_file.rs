#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! The OAuth setups. Each has two independent dimensions: an owner signs in
//! and then binds the shared target, while a shared-grant joiner knows the
//! target from the invite and signs in afterwards.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::{ProviderDraft, ProviderDraftGap, ProviderSetup};
use crate::{
    GoogleDriveAuthorization, GoogleDriveFolderId, GoogleDriveProvider, ICloudProvider,
    ICloudShareTargetId, OAuthAccountIdentity, OAuthFilePreset, OAuthFileProvider,
    ProviderSecretText,
};

/// An OAuth setup, tagged by its preset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "preset", rename_all = "kebab-case")]
pub enum OAuthFileDraft {
    GoogleDrive(GoogleDriveDraft),
    #[serde(rename = "icloud")]
    ICloud(ICloudDraft),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoogleDriveDraft {
    pub sign_in: GoogleDriveSignIn,
    pub folder: GoogleDriveFolder,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum GoogleDriveSignIn {
    AwaitingSignIn,
    SignedIn(GoogleDriveAccess),
}

/// What a Google sign-in gives the setup: the authorization and the account
/// it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoogleDriveAccess {
    pub authorization: GoogleDriveAuthorization,
    pub account: OAuthAccountIdentity,
}

/// The vault folder, before and after it is created or chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum GoogleDriveFolder {
    NotConnected,
    Connected(GoogleDriveFolderId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ICloudDraft {
    pub sign_in: ICloudSignIn,
    pub share: ICloudShare,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ICloudSignIn {
    AwaitingSignIn,
    SignedIn(ICloudAccess),
}

/// What a `CloudKit` sign-in gives the setup: its web-auth token and the
/// account it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ICloudAccess {
    pub web_auth_token: ProviderSecretText,
    pub account: OAuthAccountIdentity,
}

/// The `CloudKit` share, before and after it is created or accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ICloudShare {
    Unbound,
    Shared(ICloudShareTargetId),
}

/// A draft operation for another provider than the draft's: binding a Drive
/// folder to an S3 draft, for example. It is a caller bug.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", ProviderDraftMismatch::KEY)]
pub struct ProviderDraftMismatch;

impl ProviderDraftMismatch {
    const KEY: &'static str = "errors.validation.provider_draft_mismatch";
}

/// A Google sign-in to apply to the draft being set up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoogleDriveSignInRequest {
    pub draft: ProviderDraft,
    pub access: GoogleDriveAccess,
}

/// A `CloudKit` sign-in to apply to the draft being set up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ICloudSignInRequest {
    pub draft: ProviderDraft,
    pub access: ICloudAccess,
}

/// The vault folder a Google Drive draft connects through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoogleDriveFolderBinding {
    pub draft: ProviderDraft,
    pub folder_id: GoogleDriveFolderId,
}

/// The `CloudKit` share an iCloud draft connects through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ICloudShareBinding {
    pub draft: ProviderDraft,
    pub share_target: ICloudShareTargetId,
}

impl From<OAuthFilePreset> for OAuthFileDraft {
    /// A preset's setup before its sign-in and its target.
    fn from(preset: OAuthFilePreset) -> Self {
        match preset {
            OAuthFilePreset::GoogleDrive => Self::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::AwaitingSignIn,
                folder: GoogleDriveFolder::NotConnected,
            }),
            OAuthFilePreset::ICloud => Self::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::AwaitingSignIn,
                share: ICloudShare::Unbound,
            }),
        }
    }
}

impl From<&OAuthFileDraft> for OAuthFilePreset {
    fn from(draft: &OAuthFileDraft) -> Self {
        match draft {
            OAuthFileDraft::GoogleDrive(_) => OAuthFilePreset::GoogleDrive,
            OAuthFileDraft::ICloud(_) => OAuthFilePreset::ICloud,
        }
    }
}

impl TryFrom<OAuthFileDraft> for OAuthFileProvider {
    type Error = PendingOAuth;

    /// Admit the two independent dimensions only once. The pending states
    /// preserve the first half for existing setups and invitation handoffs.
    fn try_from(draft: OAuthFileDraft) -> Result<Self, Self::Error> {
        match draft {
            OAuthFileDraft::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::AwaitingSignIn,
                folder,
            }) => Err(PendingOAuth::DriveSignIn(folder)),
            OAuthFileDraft::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::AwaitingSignIn,
                share,
            }) => Err(PendingOAuth::ICloudSignIn(share)),
            OAuthFileDraft::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::SignedIn(access),
                folder,
            }) => {
                let signed_in = ProviderSetup::from(access);
                match folder {
                    GoogleDriveFolder::NotConnected => Err(PendingOAuth::DriveFolder(signed_in)),
                    GoogleDriveFolder::Connected(folder_id) => {
                        Ok(Self::GoogleDrive(signed_in.bind(folder_id)))
                    }
                }
            }
            OAuthFileDraft::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::SignedIn(access),
                share,
            }) => {
                let signed_in = ProviderSetup::from(access);
                match share {
                    ICloudShare::Unbound => Err(PendingOAuth::ICloudShare(signed_in)),
                    ICloudShare::Shared(share_target) => {
                        Ok(Self::ICloud(signed_in.bind(share_target)))
                    }
                }
            }
        }
    }
}

/// An incomplete conversion retains the original setup for the next step.
pub enum PendingOAuth {
    DriveSignIn(GoogleDriveFolder),
    ICloudSignIn(ICloudShare),
    DriveFolder(ProviderSetup<GoogleDriveAccess>),
    ICloudShare(ProviderSetup<ICloudAccess>),
}

impl From<PendingOAuth> for ProviderDraftGap {
    fn from(pending: PendingOAuth) -> Self {
        match pending {
            PendingOAuth::DriveSignIn(_) | PendingOAuth::ICloudSignIn(_) => Self::OAuthSignIn,
            PendingOAuth::DriveFolder(_) | PendingOAuth::ICloudShare(_) => Self::SharedTarget,
        }
    }
}

impl From<GoogleDriveFolderId> for OAuthFileDraft {
    fn from(folder_id: GoogleDriveFolderId) -> Self {
        PendingOAuth::DriveSignIn(GoogleDriveFolder::Connected(folder_id)).into()
    }
}

impl From<ICloudShareTargetId> for OAuthFileDraft {
    fn from(share_target: ICloudShareTargetId) -> Self {
        PendingOAuth::ICloudSignIn(ICloudShare::Shared(share_target)).into()
    }
}

impl From<PendingOAuth> for OAuthFileDraft {
    fn from(pending: PendingOAuth) -> Self {
        match pending {
            PendingOAuth::DriveSignIn(folder) => Self::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::AwaitingSignIn,
                folder,
            }),
            PendingOAuth::ICloudSignIn(share) => Self::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::AwaitingSignIn,
                share,
            }),
            PendingOAuth::DriveFolder(setup) => Self::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::SignedIn(setup.state),
                folder: GoogleDriveFolder::NotConnected,
            }),
            PendingOAuth::ICloudShare(setup) => Self::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::SignedIn(setup.state),
                share: ICloudShare::Unbound,
            }),
        }
    }
}

/// A saved OAuth provider as the draft of its complete setup.
impl From<OAuthFileProvider> for OAuthFileDraft {
    fn from(provider: OAuthFileProvider) -> Self {
        match provider {
            OAuthFileProvider::GoogleDrive(drive) => Self::GoogleDrive(GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::SignedIn(GoogleDriveAccess {
                    authorization: drive.authorization,
                    account: drive.account,
                }),
                folder: GoogleDriveFolder::Connected(drive.folder_id),
            }),
            OAuthFileProvider::ICloud(icloud) => Self::ICloud(ICloudDraft {
                sign_in: ICloudSignIn::SignedIn(ICloudAccess {
                    web_auth_token: icloud.web_auth_token,
                    account: icloud.account,
                }),
                share: ICloudShare::Shared(icloud.share_target),
            }),
        }
    }
}

impl From<GoogleDriveAccess> for ProviderSetup<GoogleDriveAccess> {
    fn from(state: GoogleDriveAccess) -> Self {
        Self { state }
    }
}

impl From<ICloudAccess> for ProviderSetup<ICloudAccess> {
    fn from(state: ICloudAccess) -> Self {
        Self { state }
    }
}

impl ProviderSetup<GoogleDriveAccess> {
    #[must_use]
    fn reauthenticate(self, mut fresh: GoogleDriveAccess) -> Self {
        if let OAuthAccountIdentity::Unknown = fresh.account {
            fresh.account = self.state.account;
        }
        Self::from(fresh)
    }

    fn bind(self, folder_id: GoogleDriveFolderId) -> GoogleDriveProvider {
        GoogleDriveProvider {
            folder_id,
            authorization: self.state.authorization,
            account: self.state.account,
        }
    }
}

impl ProviderSetup<GoogleDriveFolderId> {
    fn sign_in(self, access: ProviderSetup<GoogleDriveAccess>) -> GoogleDriveProvider {
        access.bind(self.state)
    }
}

impl ProviderSetup<ICloudAccess> {
    #[must_use]
    fn reauthenticate(self, mut fresh: ICloudAccess) -> Self {
        if let OAuthAccountIdentity::Unknown = fresh.account {
            fresh.account = self.state.account;
        }
        Self::from(fresh)
    }

    fn bind(self, share_target: ICloudShareTargetId) -> ICloudProvider {
        ICloudProvider {
            share_target,
            web_auth_token: self.state.web_auth_token,
            account: self.state.account,
        }
    }
}

impl ProviderSetup<ICloudShareTargetId> {
    fn sign_in(self, access: ProviderSetup<ICloudAccess>) -> ICloudProvider {
        access.bind(self.state)
    }
}

impl GoogleDriveSignInRequest {
    /// Signing into another provider starts a fresh setup. Only a Drive
    /// setup may retain its folder and a previously known account.
    #[must_use]
    pub fn apply(self) -> ProviderDraft {
        let draft = match self.draft {
            ProviderDraft::OauthFile(OAuthFileDraft::GoogleDrive(drive)) => drive,
            ProviderDraft::Local {}
            | ProviderDraft::LocalFolder(_)
            | ProviderDraft::Github(_)
            | ProviderDraft::OauthFile(OAuthFileDraft::ICloud(_))
            | ProviderDraft::S3(_) => GoogleDriveDraft {
                sign_in: GoogleDriveSignIn::AwaitingSignIn,
                folder: GoogleDriveFolder::NotConnected,
            },
        };
        let access = match draft.sign_in {
            GoogleDriveSignIn::AwaitingSignIn => ProviderSetup::from(self.access),
            GoogleDriveSignIn::SignedIn(earlier) => {
                ProviderSetup::from(earlier).reauthenticate(self.access)
            }
        };
        let next = match draft.folder {
            GoogleDriveFolder::Connected(folder_id) => {
                let target = ProviderSetup { state: folder_id };
                OAuthFileDraft::from(OAuthFileProvider::GoogleDrive(target.sign_in(access)))
            }
            GoogleDriveFolder::NotConnected => PendingOAuth::DriveFolder(access).into(),
        };
        ProviderDraft::OauthFile(next)
    }
}

impl ICloudSignInRequest {
    #[must_use]
    pub fn apply(self) -> ProviderDraft {
        let draft = match self.draft {
            ProviderDraft::OauthFile(OAuthFileDraft::ICloud(icloud)) => icloud,
            ProviderDraft::Local {}
            | ProviderDraft::LocalFolder(_)
            | ProviderDraft::Github(_)
            | ProviderDraft::OauthFile(OAuthFileDraft::GoogleDrive(_))
            | ProviderDraft::S3(_) => ICloudDraft {
                sign_in: ICloudSignIn::AwaitingSignIn,
                share: ICloudShare::Unbound,
            },
        };
        let access = match draft.sign_in {
            ICloudSignIn::AwaitingSignIn => ProviderSetup::from(self.access),
            ICloudSignIn::SignedIn(earlier) => {
                ProviderSetup::from(earlier).reauthenticate(self.access)
            }
        };
        let next = match draft.share {
            ICloudShare::Shared(share_target) => {
                let target = ProviderSetup {
                    state: share_target,
                };
                OAuthFileDraft::from(OAuthFileProvider::ICloud(target.sign_in(access)))
            }
            ICloudShare::Unbound => PendingOAuth::ICloudShare(access).into(),
        };
        ProviderDraft::OauthFile(next)
    }
}

impl GoogleDriveFolderBinding {
    pub fn apply(self) -> Result<ProviderDraft, ProviderDraftMismatch> {
        let ProviderDraft::OauthFile(OAuthFileDraft::GoogleDrive(drive)) = self.draft else {
            return Err(ProviderDraftMismatch);
        };
        let next = match drive.sign_in {
            GoogleDriveSignIn::AwaitingSignIn => OAuthFileDraft::from(self.folder_id),
            GoogleDriveSignIn::SignedIn(access) => {
                let drive = ProviderSetup::from(access).bind(self.folder_id);
                OAuthFileDraft::from(OAuthFileProvider::GoogleDrive(drive))
            }
        };
        Ok(ProviderDraft::OauthFile(next))
    }
}

impl ICloudShareBinding {
    pub fn apply(self) -> Result<ProviderDraft, ProviderDraftMismatch> {
        let ProviderDraft::OauthFile(OAuthFileDraft::ICloud(icloud)) = self.draft else {
            return Err(ProviderDraftMismatch);
        };
        let next = match icloud.sign_in {
            ICloudSignIn::AwaitingSignIn => OAuthFileDraft::from(self.share_target),
            ICloudSignIn::SignedIn(access) => {
                let icloud = ProviderSetup::from(access).bind(self.share_target);
                OAuthFileDraft::from(OAuthFileProvider::ICloud(icloud))
            }
        };
        Ok(ProviderDraft::OauthFile(next))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GoogleDriveAccess, GoogleDriveFolder, GoogleDriveFolderBinding, GoogleDriveSignIn,
        GoogleDriveSignInRequest, ICloudAccess, ICloudShare, ICloudShareBinding, ICloudSignIn,
        ICloudSignInRequest, OAuthFileDraft, ProviderDraftMismatch,
    };
    use crate::{
        DraftStorageConnection, GoogleDriveAuthorization, GoogleDriveFolderId, ICloudShareTargetId,
        OAuthAccountIdentity, OAuthFilePreset, ProviderCredentialReadiness, ProviderDraft,
        ProviderDraftGap, ProviderKind, ProviderSecretText, StorageConnection,
    };

    impl GoogleDriveAccess {
        fn fixture(account: OAuthAccountIdentity) -> anyhow::Result<Self> {
            Ok(Self {
                authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-drive")?,
                account,
            })
        }
    }

    impl ICloudAccess {
        fn fixture(account: OAuthAccountIdentity) -> anyhow::Result<Self> {
            Ok(Self {
                web_auth_token: ProviderSecretText::try_from("TEST-ONLY-icloud".to_owned())?,
                account,
            })
        }
    }

    #[test]
    fn a_drive_sign_in_keeps_the_folder_and_the_known_account() -> anyhow::Result<()> {
        let folder_id = GoogleDriveFolderId::parse("folder-1")?;
        let bound = GoogleDriveFolderBinding {
            draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive)),
            folder_id: folder_id.clone(),
        }
        .apply()?;
        assert_eq!(
            DraftStorageConnection::from(bound.clone()),
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::OAuthSignIn
            }
        );
        let account = OAuthAccountIdentity::Email("a@b.c".to_owned());
        let signed_in = GoogleDriveSignInRequest {
            draft: bound,
            access: GoogleDriveAccess::fixture(account.clone())?,
        }
        .apply();
        let fresh = GoogleDriveAuthorization::fixture("TEST-ONLY-fresh")?;
        let refreshed = GoogleDriveSignInRequest {
            draft: signed_in,
            access: GoogleDriveAccess {
                authorization: fresh.clone(),
                account: OAuthAccountIdentity::Unknown,
            },
        }
        .apply();
        let ProviderDraft::OauthFile(OAuthFileDraft::GoogleDrive(drive)) = refreshed else {
            anyhow::bail!("expected a Drive draft");
        };
        assert_eq!(drive.folder, GoogleDriveFolder::Connected(folder_id));
        assert_eq!(
            drive.sign_in,
            GoogleDriveSignIn::SignedIn(GoogleDriveAccess {
                authorization: fresh,
                account,
            })
        );
        Ok(())
    }

    #[test]
    fn another_draft_becomes_an_unbound_drive_or_icloud_draft() -> anyhow::Result<()> {
        let from_github = GoogleDriveSignInRequest {
            draft: ProviderDraft::from(ProviderKind::Github),
            access: GoogleDriveAccess::fixture(OAuthAccountIdentity::Unknown)?,
        }
        .apply();
        assert_eq!(
            ProviderCredentialReadiness::from(from_github.clone()),
            ProviderCredentialReadiness::Ready
        );
        assert_eq!(
            DraftStorageConnection::from(from_github),
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::SharedTarget,
            }
        );

        let share_target = ICloudShareTargetId::fixture()?;
        let icloud = ICloudSignInRequest {
            draft: ICloudShareBinding {
                draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::ICloud)),
                share_target: share_target.clone(),
            }
            .apply()?,
            access: ICloudAccess::fixture(OAuthAccountIdentity::Email("m@icloud.com".to_owned()))?,
        }
        .apply();
        assert!(matches!(
            DraftStorageConnection::from(icloud.clone()),
            DraftStorageConnection::Ready {
                connection: StorageConnection::ICloud { share_target: actual, .. },
            } if actual == share_target
        ));
        let switched = GoogleDriveSignInRequest {
            draft: icloud,
            access: GoogleDriveAccess::fixture(OAuthAccountIdentity::Unknown)?,
        }
        .apply();
        let ProviderDraft::OauthFile(OAuthFileDraft::GoogleDrive(drive)) = &switched else {
            anyhow::bail!("expected a Drive draft");
        };
        assert_eq!(drive.folder, GoogleDriveFolder::NotConnected);
        assert_eq!(
            drive.sign_in,
            GoogleDriveSignIn::SignedIn(GoogleDriveAccess::fixture(OAuthAccountIdentity::Unknown)?)
        );
        let back = ICloudSignInRequest {
            draft: switched,
            access: ICloudAccess::fixture(OAuthAccountIdentity::Unknown)?,
        }
        .apply();
        let ProviderDraft::OauthFile(OAuthFileDraft::ICloud(back)) = back else {
            anyhow::bail!("expected an iCloud draft");
        };
        assert_eq!(back.share, ICloudShare::Unbound);
        assert_eq!(
            back.sign_in,
            ICloudSignIn::SignedIn(ICloudAccess::fixture(OAuthAccountIdentity::Unknown)?)
        );
        Ok(())
    }

    #[test]
    fn icloud_sign_in_before_binding_keeps_the_account_on_renewal() -> anyhow::Result<()> {
        let account = OAuthAccountIdentity::Email("m@icloud.com".to_owned());
        let signed_in = ICloudSignInRequest {
            draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::ICloud)),
            access: ICloudAccess::fixture(account.clone())?,
        }
        .apply();
        assert_eq!(
            ProviderCredentialReadiness::from(signed_in.clone()),
            ProviderCredentialReadiness::Ready
        );
        assert_eq!(
            DraftStorageConnection::from(signed_in.clone()),
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::SharedTarget,
            }
        );
        let share_target = ICloudShareTargetId::fixture()?;
        let bound = ICloudShareBinding {
            draft: signed_in,
            share_target: share_target.clone(),
        }
        .apply()?;
        let fresh = ProviderSecretText::try_from("TEST-ONLY-icloud-fresh".to_owned())?;
        let refreshed = ICloudSignInRequest {
            draft: bound,
            access: ICloudAccess {
                web_auth_token: fresh.clone(),
                account: OAuthAccountIdentity::Unknown,
            },
        }
        .apply();
        let ProviderDraft::OauthFile(OAuthFileDraft::ICloud(icloud)) = refreshed else {
            anyhow::bail!("expected an iCloud draft");
        };
        assert_eq!(icloud.share, ICloudShare::Shared(share_target));
        assert_eq!(
            icloud.sign_in,
            ICloudSignIn::SignedIn(ICloudAccess {
                web_auth_token: fresh,
                account
            })
        );
        Ok(())
    }

    #[test]
    fn a_target_binds_only_to_its_own_preset() -> anyhow::Result<()> {
        for kind in [
            ProviderKind::Local,
            ProviderKind::LocalFolder,
            ProviderKind::Github,
            ProviderKind::S3,
            ProviderKind::OauthFile(OAuthFilePreset::ICloud),
        ] {
            assert_eq!(
                GoogleDriveFolderBinding {
                    draft: ProviderDraft::from(kind),
                    folder_id: GoogleDriveFolderId::parse("folder-1")?,
                }
                .apply(),
                Err(ProviderDraftMismatch)
            );
        }
        assert_eq!(
            ICloudShareBinding {
                draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive)),
                share_target: ICloudShareTargetId::fixture()?,
            }
            .apply(),
            Err(ProviderDraftMismatch)
        );
        assert_eq!(
            ProviderDraftMismatch.to_string(),
            "errors.validation.provider_draft_mismatch"
        );
        Ok(())
    }
}
