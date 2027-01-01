#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! A fresh OAuth sign-in reaching the saved rows it belongs to outside a
//! save: a token refresh, or the wider grant a Drive sync asks for.
//!
//! A row is found by its shared target, not by its duplicate key: the key of
//! a row whose sign-in named no account holds the old token, which a refresh
//! has just replaced.

use super::draft::SignInProjection;
use serde::Deserialize;
use tsify::Tsify;

use crate::{
    AuthProvidersSnapshot, OAuthAccountIdentity, OAuthFileProvider, ProviderDraft, StoredProvider,
};

/// A draft holding a fresh sign-in, and the saved rows it may belong to.
#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSignInUpdate {
    pub snapshot: AuthProvidersSnapshot,
    pub draft: ProviderDraft,
}

/// A refresh can name several rows, including one without an account.
enum SignInMatch {
    Same,
    AnotherTarget,
    AnotherAccount,
}

impl OAuthFileProvider {
    fn sign_in_match(&self, fresh: &Self) -> SignInMatch {
        match (self, fresh) {
            (Self::GoogleDrive(saved), Self::GoogleDrive(new))
                if saved.folder_id == new.folder_id => {}
            (Self::ICloud(saved), Self::ICloud(new)) if saved.share_target == new.share_target => {}
            (Self::GoogleDrive(_) | Self::ICloud(_), Self::GoogleDrive(_) | Self::ICloud(_)) => {
                return SignInMatch::AnotherTarget;
            }
        }
        match (self.account(), fresh.account()) {
            (OAuthAccountIdentity::Email(saved), OAuthAccountIdentity::Email(new))
                if saved.trim() != new.trim() =>
            {
                SignInMatch::AnotherAccount
            }
            (
                OAuthAccountIdentity::Email(_) | OAuthAccountIdentity::Unknown,
                OAuthAccountIdentity::Email(_) | OAuthAccountIdentity::Unknown,
            ) => SignInMatch::Same,
        }
    }
}

impl ProviderSignInUpdate {
    /// Each row of this target and account gets the complete authorization.
    /// Keep any account the row already knows. Only additional matches need
    /// a second copy of the credential.
    #[must_use]
    pub fn apply(self) -> AuthProvidersSnapshot {
        let Self {
            mut snapshot,
            draft,
        } = self;
        let SignInProjection::Bound(fresh) = SignInProjection::from(draft) else {
            return snapshot;
        };
        let mut matching = snapshot.providers.iter_mut().filter_map(|row| {
            let StoredProvider::OauthFile(saved) = &mut row.provider else {
                return None;
            };
            match saved.sign_in_match(&fresh) {
                SignInMatch::Same => Some(saved),
                SignInMatch::AnotherTarget | SignInMatch::AnotherAccount => None,
            }
        });
        let Some(first) = matching.next() else {
            return snapshot;
        };
        for saved in matching {
            *saved = fresh.clone().merged_into(saved);
        }
        *first = fresh.merged_into(first);
        snapshot
    }
}

#[cfg(test)]
mod tests {
    use super::ProviderSignInUpdate;
    use crate::{
        ActiveVaultScope, AuthProvidersSnapshot, GoogleDriveAccess, GoogleDriveAuthorization,
        GoogleDriveFolderBinding, GoogleDriveFolderId, GoogleDriveSignInRequest, ICloudAccess,
        ICloudShareBinding, ICloudShareTargetId, ICloudSignInRequest, OAuthAccountIdentity,
        OAuthFilePreset, OAuthFileProvider, ProviderDraft, ProviderKind, ProviderSecretText,
        StorageProvider, StoredProvider,
    };

    fn email(address: &str) -> OAuthAccountIdentity {
        OAuthAccountIdentity::Email(address.to_owned())
    }

    fn drive_row(
        id: &str,
        folder_id: &str,
        account: OAuthAccountIdentity,
    ) -> anyhow::Result<StorageProvider> {
        Ok(StorageProvider::fixture(
            id,
            StoredProvider::OauthFile(OAuthFileProvider::google_drive_fixture(folder_id, account)?),
        ))
    }

    fn icloud_row(id: &str, account: OAuthAccountIdentity) -> anyhow::Result<StorageProvider> {
        Ok(StorageProvider::fixture(
            id,
            StoredProvider::OauthFile(OAuthFileProvider::icloud_fixture(account)?),
        ))
    }

    fn snapshot(providers: Vec<StorageProvider>) -> AuthProvidersSnapshot {
        AuthProvidersSnapshot {
            providers,
            active_vault_store_id: ActiveVaultScope::StoreId("store-1".to_owned()),
        }
    }

    impl GoogleDriveAccess {
        fn refresh_fixture(account: OAuthAccountIdentity) -> anyhow::Result<Self> {
            Ok(Self {
                authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-fresh-drive")?,
                account,
            })
        }
    }

    impl GoogleDriveFolderId {
        fn signed_in_fixture(self, access: GoogleDriveAccess) -> anyhow::Result<ProviderDraft> {
            Ok(GoogleDriveSignInRequest {
                draft: GoogleDriveFolderBinding {
                    draft: ProviderDraft::from(ProviderKind::OauthFile(
                        OAuthFilePreset::GoogleDrive,
                    )),
                    folder_id: self,
                }
                .apply()?,
                access,
            }
            .apply())
        }
    }

    #[test]
    fn a_fresh_drive_sign_in_reaches_every_row_of_its_folder_and_account() -> anyhow::Result<()> {
        let github = StorageProvider::fixture("github", StoredProvider::github_fixture()?);
        let icloud = icloud_row("icloud", OAuthAccountIdentity::Unknown)?;
        let other_account = drive_row("other-account", "folder-1", email("z@b.c"))?;
        let other_folder = drive_row("other-folder", "folder-2", OAuthAccountIdentity::Unknown)?;
        let updated = ProviderSignInUpdate {
            snapshot: snapshot(vec![
                drive_row("unnamed", "folder-1", OAuthAccountIdentity::Unknown)?,
                drive_row("named", "folder-1", email("a@b.c"))?,
                other_account.clone(),
                other_folder.clone(),
                icloud.clone(),
                github.clone(),
            ]),
            draft: GoogleDriveFolderId::parse("folder-1")?
                .signed_in_fixture(GoogleDriveAccess::refresh_fixture(email("a@b.c"))?)?,
        }
        .apply();

        let [unnamed, named, kept @ ..] = updated.providers.as_slice() else {
            anyhow::bail!("every row stays");
        };
        let fresh = GoogleDriveAuthorization::fixture("TEST-ONLY-fresh-drive")?;
        for row in [unnamed, named] {
            // The authorization moves as one unit, and the row learns the
            // account the sign-in named.
            let StoredProvider::OauthFile(OAuthFileProvider::GoogleDrive(drive)) = &row.provider
            else {
                anyhow::bail!("{} should be a Drive row", row.id);
            };
            assert_eq!(drive.authorization, fresh);
            assert_eq!(drive.account, email("a@b.c"));
            assert_eq!(drive.folder_id, GoogleDriveFolderId::parse("folder-1")?);
        }
        assert_eq!(kept, [other_account, other_folder, icloud, github]);
        assert_eq!(
            updated.active_vault_store_id,
            ActiveVaultScope::StoreId("store-1".to_owned())
        );
        Ok(())
    }

    #[test]
    fn a_sign_in_naming_no_account_keeps_each_rows_known_account() -> anyhow::Result<()> {
        let updated = ProviderSignInUpdate {
            snapshot: snapshot(vec![drive_row("named", "folder-1", email("a@b.c"))?]),
            draft: GoogleDriveFolderId::parse("folder-1")?.signed_in_fixture(
                GoogleDriveAccess::refresh_fixture(OAuthAccountIdentity::Unknown)?,
            )?,
        }
        .apply();
        let [row] = updated.providers.as_slice() else {
            anyhow::bail!("the row stays");
        };
        let StoredProvider::OauthFile(OAuthFileProvider::GoogleDrive(drive)) = &row.provider else {
            anyhow::bail!("the saved row remains a Drive row");
        };
        assert_eq!(
            drive.authorization,
            GoogleDriveAuthorization::fixture("TEST-ONLY-fresh-drive")?
        );
        assert_eq!(drive.account, email("a@b.c"));
        Ok(())
    }

    #[test]
    fn a_fresh_icloud_sign_in_reaches_the_rows_of_its_share() -> anyhow::Result<()> {
        let drive = drive_row("drive", "folder-1", OAuthAccountIdentity::Unknown)?;
        let draft = ICloudSignInRequest {
            draft: ICloudShareBinding {
                draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::ICloud)),
                share_target: ICloudShareTargetId::fixture()?,
            }
            .apply()?,
            access: ICloudAccess {
                web_auth_token: ProviderSecretText::try_from("TEST-ONLY-fresh-icloud".to_owned())?,
                account: email("m@icloud.com"),
            },
        }
        .apply();
        let updated = ProviderSignInUpdate {
            snapshot: snapshot(vec![
                icloud_row("icloud", OAuthAccountIdentity::Unknown)?,
                drive.clone(),
            ]),
            draft,
        }
        .apply();
        let [icloud, kept] = updated.providers.as_slice() else {
            anyhow::bail!("both rows stay");
        };
        let StoredProvider::OauthFile(OAuthFileProvider::ICloud(icloud)) = &icloud.provider else {
            anyhow::bail!("the first row should be an iCloud row");
        };
        assert_eq!(
            icloud.web_auth_token,
            ProviderSecretText::try_from("TEST-ONLY-fresh-icloud".to_owned())?
        );
        assert_eq!(icloud.account, email("m@icloud.com"));
        assert_eq!(icloud.share_target, ICloudShareTargetId::fixture()?);
        assert_eq!(kept, &drive);
        Ok(())
    }

    #[test]
    fn a_draft_without_a_sign_in_or_a_target_changes_nothing() -> anyhow::Result<()> {
        let rows = snapshot(vec![
            drive_row("drive", "folder-1", OAuthAccountIdentity::Unknown)?,
            icloud_row("icloud", OAuthAccountIdentity::Unknown)?,
        ]);
        let drive = ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive);
        for draft in [
            // Bound to the folder, not signed in.
            GoogleDriveFolderBinding {
                draft: ProviderDraft::from(drive),
                folder_id: GoogleDriveFolderId::parse("folder-1")?,
            }
            .apply()?,
            // Signed in, with no folder yet.
            GoogleDriveSignInRequest {
                draft: ProviderDraft::from(drive),
                access: GoogleDriveAccess::refresh_fixture(email("a@b.c"))?,
            }
            .apply(),
            ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::ICloud)),
            ProviderDraft::from(StoredProvider::github_fixture()?),
            ProviderDraft::from(ProviderKind::Local),
        ] {
            let kind = ProviderKind::from(&draft);
            assert_eq!(
                ProviderSignInUpdate {
                    snapshot: rows.clone(),
                    draft,
                }
                .apply(),
                rows,
                "{kind:?}"
            );
        }
        Ok(())
    }
}
