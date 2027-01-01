#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! Saving the provider being set up into the snapshot.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::draft::{Mount, Setup, SignInProjection};
use super::scope::VaultRow;
use crate::{
    ActiveVaultScope, AuthProvidersSnapshot, LocalProviderRowRequest, OAuthFileProvider,
    ProviderDraft, ProviderDraftGap, ProviderTargetKey, ProviderVaultScope, StorageProvider,
    StoredProvider,
};

/// Whether the save adds a provider or saves the one already chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ProviderSaveSetup {
    Existing,
    New,
}

/// What a new provider that is already saved does to the save.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateProviderHandling {
    /// The person added it on purpose: report the duplicate.
    Reject,
    /// A setup reached it again: keep the saved row.
    KeepExisting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSaveRequest {
    pub snapshot: AuthProvidersSnapshot,
    pub provider_store_id: ProviderVaultScope,
    pub setup: ProviderSaveSetup,
    pub duplicates: DuplicateProviderHandling,
    pub draft: ProviderDraft,
    pub new_provider_id: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProviderSaveOutcome {
    /// The snapshot to persist and the draft the setup continues with.
    Saved {
        snapshot: AuthProvidersSnapshot,
        draft: Box<ProviderDraft>,
    },
    Duplicate,
    /// A new provider was requested from a draft that cannot be saved yet.
    Incomplete {
        gap: ProviderDraftGap,
    },
}

/// Neither adding the browser nor saving the current setup consults a
/// duplicate policy. The current setup may still be incomplete.
enum BrowserSave {
    Add,
    Existing(SignInProjection),
}

/// The row metadata is copied verbatim from the save wire request into
/// the new snapshot row. Only a new mount needs it during duplicate handling.
struct MountRegistration {
    new_provider_id: String,
    created_at: String,
}

/// A duplicate can only be considered after admitting a complete mount.
struct MountSave {
    snapshot: AuthProvidersSnapshot,
    mount: Mount,
    duplicates: DuplicateProviderHandling,
}

impl ProviderSaveRequest {
    #[must_use]
    pub fn apply(self) -> ProviderSaveOutcome {
        let Self {
            mut snapshot,
            provider_store_id,
            setup,
            duplicates,
            draft,
            new_provider_id,
            created_at,
        } = self;
        let browser = match setup {
            ProviderSaveSetup::Existing => BrowserSave::Existing(SignInProjection::from(draft)),
            ProviderSaveSetup::New => match Setup::from(draft) {
                Setup::Pending(pending) => {
                    return ProviderSaveOutcome::Incomplete {
                        gap: pending.into(),
                    };
                }
                Setup::Browser => BrowserSave::Add,
                Setup::Mount(mount) => {
                    return MountSave {
                        snapshot,
                        mount,
                        duplicates,
                    }
                    .save(MountRegistration {
                        new_provider_id,
                        created_at,
                    });
                }
            },
        };
        match snapshot.providers.iter_mut().find(|row| {
            matches!(
                row.in_vault(&snapshot.active_vault_store_id),
                VaultRow::Browser
            )
        }) {
            Some(selected) => selected.store_id = provider_store_id,
            None if matches!(browser, BrowserSave::Add) => {
                snapshot.providers.push(StorageProvider::never_synced(
                    new_provider_id,
                    provider_store_id,
                    created_at,
                    StoredProvider::Local {},
                ));
            }
            None => {
                if let ProviderVaultScope::StoreId(store_id) = provider_store_id {
                    snapshot = snapshot
                        .ensure_local_row(LocalProviderRowRequest {
                            active_store_id: &ActiveVaultScope::StoreId(store_id),
                            new_id: &new_provider_id,
                            created_at: &created_at,
                        })
                        .snapshot;
                }
            }
        }
        match browser {
            BrowserSave::Add => snapshot.saved(ProviderDraft::Local {}),
            BrowserSave::Existing(SignInProjection::Unchanged(draft)) => snapshot.saved(draft),
            BrowserSave::Existing(SignInProjection::Bound(fresh)) => snapshot.refresh_saved(fresh),
        }
    }
}

impl MountSave {
    fn save(self, registration: MountRegistration) -> ProviderSaveOutcome {
        let Self {
            mut snapshot,
            mount,
            duplicates,
        } = self;
        let provider = StoredProvider::from(mount);
        let key = ProviderTargetKey::from(&provider);
        // All mounts are active across vaults. The browser has its own key.
        let Some(row) = snapshot
            .providers
            .iter_mut()
            .find(|row| ProviderTargetKey::from(&**row) == key)
        else {
            // The snapshot and continuing setup each own a value.
            let draft = ProviderDraft::from(provider.clone());
            snapshot.providers.push(StorageProvider::never_synced(
                registration.new_provider_id,
                ProviderVaultScope::Unscoped,
                registration.created_at,
                provider,
            ));
            return snapshot.saved(draft);
        };
        if let DuplicateProviderHandling::Reject = duplicates {
            return ProviderSaveOutcome::Duplicate;
        }
        let draft = match (&mut row.provider, provider) {
            (StoredProvider::OauthFile(saved), StoredProvider::OauthFile(fresh)) => {
                let merged = fresh.merged_into(saved);
                *saved = merged.clone();
                ProviderDraft::from(StoredProvider::OauthFile(merged))
            }
            (_, kept) => ProviderDraft::from(kept),
        };
        snapshot.saved(draft)
    }
}

impl AuthProvidersSnapshot {
    fn refresh_saved(mut self, fresh: OAuthFileProvider) -> ProviderSaveOutcome {
        // Unlike a sign-in update, a save uses the duplicate key including
        // the token fallback when the sign-in named no account.
        let key = ProviderTargetKey::from(&fresh);
        let updated = match self
            .providers
            .iter_mut()
            .find(|row| ProviderTargetKey::from(&**row) == key)
        {
            Some(StorageProvider {
                provider: StoredProvider::OauthFile(saved),
                ..
            }) => {
                let merged = fresh.merged_into(saved);
                *saved = merged.clone();
                merged
            }
            Some(_) | None => fresh,
        };
        self.saved(ProviderDraft::from(StoredProvider::OauthFile(updated)))
    }

    fn saved(self, draft: ProviderDraft) -> ProviderSaveOutcome {
        ProviderSaveOutcome::Saved {
            snapshot: self,
            draft: Box::new(draft),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DuplicateProviderHandling, ProviderSaveOutcome, ProviderSaveRequest, ProviderSaveSetup,
    };
    use crate::{
        ActiveVaultScope, AuthProvidersSnapshot, GoogleDriveAccess, GoogleDriveAuthorization,
        GoogleDriveFolderId, OAuthAccountIdentity, OAuthFilePreset, ProviderDraft,
        ProviderDraftGap, ProviderKind, ProviderVaultScope, S3Connection, StorageProvider,
        StoredProvider,
    };

    impl ProviderSaveRequest {
        fn fixture(draft: ProviderDraft) -> Self {
            Self {
                snapshot: AuthProvidersSnapshot {
                    providers: Vec::new(),
                    active_vault_store_id: ActiveVaultScope::StoreId("store-a".to_owned()),
                },
                provider_store_id: ProviderVaultScope::StoreId("store-a".to_owned()),
                setup: ProviderSaveSetup::New,
                duplicates: DuplicateProviderHandling::Reject,
                draft,
                new_provider_id: "new-row".to_owned(),
                created_at: "2026-06-24T00:00:00.000Z".to_owned(),
            }
        }
    }

    fn saved(
        outcome: ProviderSaveOutcome,
    ) -> anyhow::Result<(AuthProvidersSnapshot, ProviderDraft)> {
        match outcome {
            ProviderSaveOutcome::Saved { snapshot, draft } => Ok((snapshot, *draft)),
            other => anyhow::bail!("expected a save, got {other:?}"),
        }
    }

    impl GoogleDriveAccess {
        fn bound_fixture(self, folder_id: GoogleDriveFolderId) -> anyhow::Result<ProviderDraft> {
            use crate::{GoogleDriveFolderBinding, GoogleDriveSignInRequest};
            Ok(GoogleDriveFolderBinding {
                draft: GoogleDriveSignInRequest {
                    draft: ProviderDraft::from(ProviderKind::OauthFile(
                        OAuthFilePreset::GoogleDrive,
                    )),
                    access: self,
                }
                .apply(),
                folder_id,
            }
            .apply()?)
        }
    }

    #[test]
    fn a_new_provider_of_each_kind_is_an_unscoped_keyring_mount() -> anyhow::Result<()> {
        for provider in StoredProvider::every_fixture()? {
            if matches!(provider, StoredProvider::Local {}) {
                continue;
            }
            let draft = ProviderDraft::from(provider.clone());
            let (snapshot, returned) = saved(ProviderSaveRequest::fixture(draft.clone()).apply())?;
            let [row] = snapshot.providers.as_slice() else {
                anyhow::bail!("one row is added");
            };
            assert_eq!(row.provider, provider);
            assert_eq!(row.label, provider.label());
            assert_eq!(row.store_id, ProviderVaultScope::Unscoped);
            assert_eq!(returned, draft);
        }
        Ok(())
    }

    #[test]
    fn a_signed_in_draft_can_continue_but_cannot_be_added_until_bound() -> anyhow::Result<()> {
        let draft = crate::GoogleDriveSignInRequest {
            draft: ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive)),
            access: GoogleDriveAccess {
                authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-sign-in")?,
                account: OAuthAccountIdentity::Unknown,
            },
        }
        .apply();
        let mut request = ProviderSaveRequest::fixture(draft.clone());
        assert_eq!(
            request.clone().apply(),
            ProviderSaveOutcome::Incomplete {
                gap: ProviderDraftGap::SharedTarget
            }
        );
        request.setup = ProviderSaveSetup::Existing;
        request.provider_store_id = ProviderVaultScope::Unscoped;
        let (snapshot, returned) = saved(request.apply())?;
        assert!(snapshot.providers.is_empty());
        assert_eq!(returned, draft);
        Ok(())
    }

    #[test]
    fn a_duplicate_is_rejected_or_kept_as_the_setup_asks() -> anyhow::Result<()> {
        let existing = StorageProvider::fixture("s3-a", StoredProvider::s3_fixture()?);
        let mut request = ProviderSaveRequest::fixture(ProviderDraft::from(StoredProvider::S3(
            S3Connection::fixture()?,
        )));
        request.snapshot.providers = vec![existing.clone()];
        assert_eq!(request.clone().apply(), ProviderSaveOutcome::Duplicate);
        request.duplicates = DuplicateProviderHandling::KeepExisting;
        let (snapshot, _) = saved(request.apply())?;
        assert_eq!(snapshot.providers, vec![existing]);
        Ok(())
    }

    #[test]
    fn this_browsers_row_is_seeded_once_and_scoped_to_the_vault() -> anyhow::Result<()> {
        let (snapshot, _) = saved(ProviderSaveRequest::fixture(ProviderDraft::Local {}).apply())?;
        let [local] = snapshot.providers.as_slice() else {
            anyhow::bail!("this browser's row is seeded");
        };
        assert_eq!(local.provider, StoredProvider::Local {});
        assert_eq!(
            local.store_id,
            ProviderVaultScope::StoreId("store-a".to_owned())
        );
        // Saving the chosen provider scopes the vault's row instead.
        let mut existing = ProviderSaveRequest::fixture(ProviderDraft::Local {});
        existing.setup = ProviderSaveSetup::Existing;
        let mut outside = local.clone();
        outside.store_id = ProviderVaultScope::StoreId("store-b".to_owned());
        let remote = StorageProvider::fixture("new-row", StoredProvider::github_fixture()?);
        existing.snapshot.providers = vec![outside.clone(), remote.clone(), local.clone()];
        existing.provider_store_id = ProviderVaultScope::StoreId("store-c".to_owned());
        let mut expected = local.clone();
        expected.store_id = existing.provider_store_id.clone();
        let (scoped, _) = saved(existing.apply())?;
        assert_eq!(scoped.providers, vec![outside, remote, expected]);
        // An existing save for a known vault seeds its row.
        let mut known = ProviderSaveRequest::fixture(ProviderDraft::Local {});
        known.setup = ProviderSaveSetup::Existing;
        known.snapshot.active_vault_store_id = ActiveVaultScope::Unselected;
        known.provider_store_id = ProviderVaultScope::StoreId("store-b".to_owned());
        let (seeded, _) = saved(known.apply())?;
        assert_eq!(
            seeded.providers.first().map(|row| &row.store_id),
            Some(&ProviderVaultScope::StoreId("store-b".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn a_new_mount_does_not_reauthorize_another_target_with_the_same_row_id() -> anyhow::Result<()>
    {
        let drive = StoredProvider::google_drive_fixture()?;
        for other in [
            StoredProvider::icloud_fixture()?,
            StoredProvider::OauthFile(crate::OAuthFileProvider::google_drive_fixture(
                "other",
                OAuthAccountIdentity::Email("owner@example.com".to_owned()),
            )?),
            StoredProvider::OauthFile(crate::OAuthFileProvider::google_drive_fixture(
                "folder-1",
                OAuthAccountIdentity::Email("other@example.com".to_owned()),
            )?),
        ] {
            let unrelated = StorageProvider::fixture("new-row", other);
            let mut request = ProviderSaveRequest::fixture(ProviderDraft::from(drive.clone()));
            request.snapshot.providers.push(unrelated.clone());
            let (snapshot, _) = saved(request.apply())?;
            let [kept, added] = snapshot.providers.as_slice() else {
                anyhow::bail!("both mounts must remain");
            };
            assert_eq!(kept, &unrelated);
            assert_eq!(added.provider, drive);
        }
        Ok(())
    }

    #[test]
    fn a_save_refreshes_only_the_selected_oauth_target_even_when_ids_collide() -> anyhow::Result<()>
    {
        use crate::OAuthFileProvider;
        let owner = OAuthAccountIdentity::Email("owner@example.com".to_owned());
        let other = OAuthAccountIdentity::Email("other@example.com".to_owned());
        let another_folder = StorageProvider::fixture(
            "new-row",
            StoredProvider::OauthFile(OAuthFileProvider::google_drive_fixture(
                "other",
                owner.clone(),
            )?),
        );
        let another_account = StorageProvider::fixture(
            "new-row",
            StoredProvider::OauthFile(OAuthFileProvider::google_drive_fixture("folder-1", other)?),
        );
        // Saving treats an unnamed account as a separate token key.
        // A sign-in refresh for this folder would reach it, too.
        let unnamed = StorageProvider::fixture(
            "new-row",
            StoredProvider::OauthFile(OAuthFileProvider::google_drive_fixture(
                "folder-1",
                OAuthAccountIdentity::Unknown,
            )?),
        );
        let inserted = AuthProvidersSnapshot {
            providers: vec![
                another_folder.clone(),
                another_account.clone(),
                unnamed.clone(),
                StorageProvider::fixture("new-row", StoredProvider::google_drive_fixture()?),
            ],
            active_vault_store_id: ActiveVaultScope::Unselected,
        };
        let fresh = GoogleDriveAccess {
            authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-fresh")?,
            account: owner,
        }
        .bound_fixture(GoogleDriveFolderId::parse("folder-1")?)?;
        for setup in [ProviderSaveSetup::Existing, ProviderSaveSetup::New] {
            let mut update = ProviderSaveRequest::fixture(fresh.clone());
            update.snapshot = inserted.clone();
            update.setup = setup;
            update.duplicates = DuplicateProviderHandling::KeepExisting;
            update.provider_store_id = ProviderVaultScope::Unscoped;
            let (updated, draft) = saved(update.apply())?;
            let [folder, account, unknown, selected] = updated.providers.as_slice() else {
                anyhow::bail!("exactly the original mounts");
            };
            assert_eq!(folder, &another_folder);
            assert_eq!(account, &another_account);
            assert_eq!(unknown, &unnamed);
            assert_eq!(draft, fresh);
            assert_eq!(ProviderDraft::from(selected.provider.clone()), draft);
        }
        Ok(())
    }

    #[test]
    fn a_guided_invite_requires_one_cloud_destination_for_the_selected_id() -> anyhow::Result<()> {
        use crate::EnginePrecondition;

        let cloud = StorageProvider::fixture("new-row", StoredProvider::google_drive_fixture()?);
        let folder = StorageProvider::fixture("new-row", StoredProvider::local_folder_fixture()?);
        let browser = StorageProvider::fixture("new-row", StoredProvider::Local {});
        let other = StorageProvider::fixture("new-row", StoredProvider::icloud_fixture()?);
        let sibling = StorageProvider::fixture("sibling", StoredProvider::icloud_fixture()?);
        let duplicate = StorageProvider::fixture("first", cloud.provider.clone());
        let mut request = ProviderSaveRequest::fixture(ProviderDraft::from(cloud.provider.clone()));
        request.duplicates = DuplicateProviderHandling::KeepExisting;
        // A local browser row does not compete with a newly added mount.
        request.snapshot.providers = vec![sibling.clone(), browser];
        let Ok(added) = request.clone().apply().into_invite() else {
            anyhow::bail!("a single cloud mount has a unique destination");
        };
        assert_eq!(added.mount_id, "new-row");
        assert_eq!(added.snapshot.providers.len(), 3);

        // Select the first duplicate, even with an unrelated sibling first
        // and a second matching target under another ID.
        request.snapshot.providers = vec![sibling, duplicate, cloud.clone()];
        let Ok(kept) = request.clone().apply().into_invite() else {
            anyhow::bail!("a duplicate keeps the original row");
        };
        assert_eq!(kept.mount_id, "first");
        assert_eq!(kept.snapshot, request.snapshot);

        for rows in [
            vec![other.clone()],
            vec![other, cloud.clone()],
            vec![folder.clone(), cloud],
        ] {
            request.snapshot.providers = rows;
            let saved = request.clone().apply();
            assert!(matches!(saved, ProviderSaveOutcome::Saved { .. }));
            assert_eq!(
                saved.into_invite(),
                Err(EnginePrecondition::ProviderRequired)
            );
        }
        let local = ProviderSaveRequest::fixture(ProviderDraft::from(folder.provider)).apply();
        assert_eq!(
            local.into_invite(),
            Err(EnginePrecondition::ProviderRequired)
        );
        request.snapshot.providers.clear();
        request.new_provider_id = " \t".to_owned();
        assert_eq!(
            request.clone().apply().into_invite(),
            Err(EnginePrecondition::ProviderRequired)
        );
        request.setup = ProviderSaveSetup::Existing;
        request.provider_store_id = ProviderVaultScope::Unscoped;
        assert_eq!(
            request.apply().into_invite(),
            Err(EnginePrecondition::ProviderRequired)
        );
        Ok(())
    }

    #[test]
    fn an_oauth_sign_in_refreshes_the_saved_row_it_reaches() -> anyhow::Result<()> {
        let account = OAuthAccountIdentity::Email("owner@example.com".to_owned());
        let (first, _) = saved(
            ProviderSaveRequest::fixture(
                GoogleDriveAccess {
                    authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-old")?,
                    account: account.clone(),
                }
                .bound_fixture(GoogleDriveFolderId::parse("folder-1")?)?,
            )
            .apply(),
        )?;
        // The same folder and account reached again with a fresh token.
        let mut again = ProviderSaveRequest::fixture(
            GoogleDriveAccess {
                authorization: GoogleDriveAuthorization::fixture("TEST-ONLY-new")?,
                account,
            }
            .bound_fixture(GoogleDriveFolderId::parse("folder-1")?)?,
        );
        again.setup = ProviderSaveSetup::Existing;
        again.snapshot = first.clone();
        let (merged, draft) = saved(again.apply())?;
        // The existing save also seeds this browser's row for the vault.
        let drive_rows = merged
            .providers
            .iter()
            .filter(|row| matches!(row.provider, StoredProvider::OauthFile(_)))
            .collect::<Vec<_>>();
        let [row] = drive_rows.as_slice() else {
            anyhow::bail!("the saved row is refreshed, not duplicated");
        };
        let StoredProvider::OauthFile(oauth) = &row.provider else {
            anyhow::bail!("the row stays a Drive row");
        };
        assert_eq!(
            oauth.token(),
            &crate::ProviderSecretText::try_from("TEST-ONLY-new".to_owned())?
        );
        assert_eq!(draft, ProviderDraft::from(row.provider.clone()));
        // A draft that is not signed in merges nothing and comes back as sent.
        let unsigned = ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive));
        let mut pending = ProviderSaveRequest::fixture(unsigned.clone());
        pending.setup = ProviderSaveSetup::Existing;
        pending.snapshot = first;
        let (kept, returned) = saved(pending.apply())?;
        assert_eq!(returned, unsigned);
        assert_eq!(
            kept.providers
                .iter()
                .filter(|row| matches!(row.provider, StoredProvider::OauthFile(_)))
                .count(),
            1
        );
        Ok(())
    }
}
