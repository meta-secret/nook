#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::NookStorageConnection;
use crate::NookError;
use crate::NookLocalFolderConfig;
use crate::{TypedInput, TypedOutput};
use nook_core::{
    DraftStorageConnection, GithubDraft, GithubPat, GithubPatMask, LocalFolderDraft,
    LocalFolderProvider, ProviderCredentialReadiness, ProviderDraft, ProviderSelection,
    ProviderSetup, S3Draft, S3Location, StagedStorageConnection, StorageConnection,
    StoredGithubRepository, StoredProvider,
};
use nook_i18n::CatalogMessage;
use nook_i18n::keys::ErrorsKey;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookProviderSelectionState {
    Missing,
    Selected,
}

#[wasm_bindgen]
pub struct NookProviderSelection(pub(super) ProviderSelection);

#[wasm_bindgen]
impl NookProviderSelection {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookProviderSelectionState {
        match &self.0 {
            ProviderSelection::Selected(_) => NookProviderSelectionState::Selected,
            ProviderSelection::Unavailable => NookProviderSelectionState::Missing,
        }
    }
    #[wasm_bindgen(getter, js_name = providerId)]
    pub fn provider_id(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            ProviderSelection::Selected(id) => Ok(id.as_str().to_owned()),
            ProviderSelection::Unavailable => {
                Err(NookError::invariant("provider selection is missing").into())
            }
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookStagedStorageArgsState {
    Incomplete,
    Ready,
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookStagedStorageArgs(StagedStorageConnection);

#[wasm_bindgen]
impl NookStagedStorageArgs {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookStagedStorageArgsState {
        match self.0 {
            StagedStorageConnection::Ready(_) => NookStagedStorageArgsState::Ready,
            StagedStorageConnection::Incomplete => NookStagedStorageArgsState::Incomplete,
        }
    }
    #[wasm_bindgen(getter)]
    pub fn args(&self) -> Result<tsify::Ts<NookStorageConnection>, crate::NookRejection> {
        let result = match &self.0 {
            StagedStorageConnection::Ready(args) => Ok(args),
            StagedStorageConnection::Incomplete => {
                Err(NookError::invariant("staged storage is incomplete"))
            }
        }?;
        Ok(result.encode()?)
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookGithubPatHintState {
    Missing,
    Available,
}

#[wasm_bindgen]
pub struct NookGithubPatHint(GithubPatMask);

#[wasm_bindgen]
impl NookGithubPatHint {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookGithubPatHintState {
        match &self.0 {
            GithubPatMask::NoToken => NookGithubPatHintState::Missing,
            GithubPatMask::Hint(_) => NookGithubPatHintState::Available,
        }
    }
    #[wasm_bindgen(getter)]
    pub fn value(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            GithubPatMask::Hint(value) => Ok(value.clone()),
            GithubPatMask::NoToken => {
                Err(NookError::invariant("GitHub PAT hint is unavailable").into())
            }
        }
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn local_vault_storage_args() -> Result<tsify::Ts<NookStorageConnection>, crate::NookRejection>
{
    Ok(StorageConnection::Local.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn authenticated_vault_storage_args(
    provider: &tsify::Ts<nook_core::StorageProvider>,
) -> Result<tsify::Ts<NookStorageConnection>, crate::NookRejection> {
    let provider = provider.decode()?;
    Ok(StorageConnection::from(provider).encode()?)
}

/// Where the manager opens a vault through the draft being set up, or the
/// gap that stops it.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn draft_storage_args(
    draft: &tsify::Ts<ProviderDraft>,
) -> Result<tsify::Ts<DraftStorageConnection>, crate::NookRejection> {
    let draft = draft.decode()?;
    Ok(DraftStorageConnection::from(draft).encode()?)
}

/// The kind of provider the draft sets up.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_draft_kind(
    draft: &tsify::Ts<ProviderDraft>,
) -> Result<tsify::Ts<nook_core::ProviderKind>, crate::NookRejection> {
    let draft = draft.decode()?;
    Ok(nook_core::ProviderKind::from(&draft).encode()?)
}

/// A saved row as the draft of its complete setup.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_row_draft(
    row: &tsify::Ts<nook_core::StorageProvider>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let row = row.decode()?;
    Ok(ProviderDraft::from(row.provider).encode()?)
}

/// The folder the local-folder chooser returned, as the draft it sets up.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn local_folder_provider_draft(
    folder: &NookLocalFolderConfig,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let folder = LocalFolderProvider::try_from(folder)?;
    Ok(ProviderDraft::LocalFolder(LocalFolderDraft::Selected(folder)).encode()?)
}

/// Whether a Google sign-in's token still serves a request, or needs a fresh
/// sign-in first: Rust owns the one-minute margin and the comparison, and the
/// page passes its clock as `now`.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn google_drive_authorization_freshness(
    check: &tsify::Ts<nook_core::GoogleDriveAuthorizationCheck>,
) -> Result<tsify::Ts<nook_core::GoogleDriveAuthorizationFreshness>, crate::NookRejection> {
    Ok(check.decode()?.freshness()?.encode()?)
}

/// The saved rows after the draft's fresh sign-in: every row of its target
/// and account takes it as one unit.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn put_provider_sign_in(
    request: &tsify::Ts<nook_core::ProviderSignInUpdate>,
) -> Result<tsify::Ts<nook_core::AuthProvidersSnapshot>, crate::NookRejection> {
    let request = request.decode()?;
    Ok(request.apply().encode()?)
}

/// The remote connection a staged setup can open, if it is complete.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn staged_storage_args(
    draft: &tsify::Ts<ProviderDraft>,
) -> Result<NookStagedStorageArgs, crate::NookRejection> {
    let draft = draft.decode()?;
    Ok(NookStagedStorageArgs::from(StagedStorageConnection::from(
        draft,
    )))
}

/// The label the setup shows for the draft.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_draft_label(
    draft: &tsify::Ts<ProviderDraft>,
) -> Result<String, crate::NookRejection> {
    let draft = draft.decode()?;
    Ok(draft.label())
}

/// Whether the draft holds the credentials its provider needs.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_draft_credential_readiness(
    draft: &tsify::Ts<ProviderDraft>,
) -> Result<tsify::Ts<nook_core::ProviderCredentialReadiness>, crate::NookRejection> {
    let draft = draft.decode()?;
    Ok(ProviderCredentialReadiness::from(draft).encode()?)
}

/// A new setup of `kind`, with every dimension still awaiting.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn begin_provider_draft(
    kind: &tsify::Ts<nook_core::ProviderKind>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(ProviderDraft::from(kind).encode()?)
}

/// The GitHub setup form as its draft: trimmed once, a blank token not
/// entered yet and a blank repository the default one.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn github_provider_draft(
    form: &tsify::Ts<nook_core::GithubDraftForm>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let form = form.decode()?;
    Ok(ProviderDraft::Github(GithubDraft::from(form)).encode()?)
}

/// A validated S3 connection as a ready S3 draft.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn s3_provider_draft(
    connection: &tsify::Ts<nook_core::S3Connection>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let connection = connection.decode()?;
    Ok(ProviderDraft::S3(S3Draft::Ready(connection)).encode()?)
}

/// A key typed for the S3 location an invite named, validated field by
/// field: a valid key yields the connection the joiner's row is saved with.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn s3_draft_with_key(
    draft: &tsify::Ts<ProviderDraft>,
    key: &tsify::Ts<nook_core::S3KeyDraft>,
) -> Result<tsify::Ts<nook_core::S3DraftValidation>, crate::NookRejection> {
    let draft = draft.decode()?;
    let key = key.decode()?;
    let invitation = ProviderSetup::<S3Location>::try_from(draft)?;
    Ok(invitation.with_s3_key(&key).encode()?)
}

/// A GitHub draft an invite left awaiting its token, with the token typed
/// for it. A blank token rejects with its validation key.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn github_draft_with_token(
    draft: &tsify::Ts<ProviderDraft>,
    token: &str,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let draft = draft.decode()?;
    let invitation = ProviderSetup::<StoredGithubRepository>::try_from(draft)?;
    let github = invitation.with_github_token(GithubPat::try_from(token)?)?;
    Ok(ProviderDraft::from(StoredProvider::Github(github)).encode()?)
}

/// The message a connect or save that the gap stops reports.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_draft_gap_translation_key(
    gap: &tsify::Ts<nook_core::ProviderDraftGap>,
) -> Result<tsify::Ts<CatalogMessage>, crate::NookRejection> {
    let gap = gap.decode()?;
    Ok(CatalogMessage::from(ErrorsKey::from(gap)).encode()?)
}

/// Return a masked GitHub PAT hint without exposing the full credential.
#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn mask_github_pat_hint(token: &str) -> NookGithubPatHint {
    NookGithubPatHint(GithubPatMask::from(token))
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use nook_core::ProviderSecretText;
    use nook_core::{
        ActiveVaultScope, AuthProvidersSnapshot, GithubDraftForm, GoogleDriveAccess,
        GoogleDriveAuthorization, GoogleDriveFolderId, GoogleDriveProvider,
        GoogleDriveSignInRequest, IsoTimestamp, LocalFolderProvider, OAuthAccountIdentity,
        OAuthFilePreset, OAuthFileProvider, ProviderCredentialReadiness, ProviderDraftGap,
        ProviderKind, ProviderSignInUpdate, ProviderVaultScope, StorageProvider,
    };
    use serde::Serialize;
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    /// A request as the host sends it, for the request types that only decode.
    fn wire<T: Tsify>(value: &serde_json::Value) -> Result<tsify::Ts<T>, NookError> {
        let value = value
            .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|_| NookError::invariant("fixture"))?;
        Ok(tsify::Ts::new_unchecked(value))
    }

    fn github_form(token: &str, repository: &str) -> Result<tsify::Ts<GithubDraftForm>, NookError> {
        wire(&serde_json::json!({ "token": token, "repository": repository }))
    }

    #[wasm_bindgen_test]
    fn draft_exports_project_connections_labels_and_readiness() -> Result<(), crate::NookRejection>
    {
        let github = github_provider_draft(&github_form(" github_pat_TEST-ONLY ", " team ")?)?;
        assert_eq!(provider_draft_label(&github)?, "GitHub · team");
        assert!(matches!(
            draft_storage_args(&github)?.to_rust()?,
            DraftStorageConnection::Ready {
                connection: StorageConnection::Github { .. }
            }
        ));
        assert_eq!(
            staged_storage_args(&github)?.state(),
            NookStagedStorageArgsState::Ready
        );
        assert_eq!(
            provider_draft_credential_readiness(&github)?.to_rust()?,
            ProviderCredentialReadiness::Ready
        );
        let drive =
            begin_provider_draft(&ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive).encode()?)?;
        assert_eq!(provider_draft_label(&drive)?, "Google Drive");
        assert_eq!(
            draft_storage_args(&drive)?.to_rust()?,
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::OAuthSignIn
            }
        );
        assert_eq!(
            staged_storage_args(&drive)?.state(),
            NookStagedStorageArgsState::Incomplete
        );
        let folder = begin_provider_draft(&ProviderKind::LocalFolder.encode()?)?;
        assert_eq!(
            draft_storage_args(&folder)?.to_rust()?,
            DraftStorageConnection::Ready {
                connection: StorageConnection::Local
            }
        );
        let s3 = s3_provider_draft(&WasmFixture::s3_connection()?.encode()?)?;
        assert_eq!(provider_draft_label(&s3)?, "S3 · nook-dev/e2e");
        let gap = ProviderDraftGap::GithubToken.encode()?;
        assert_eq!(
            provider_draft_gap_translation_key(&gap)?.decode()?,
            CatalogMessage::from(ErrorsKey::ValidationGithubPatEmpty)
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn a_row_a_chosen_folder_and_a_fresh_sign_in_become_drafts_and_rows()
    -> Result<(), crate::NookRejection> {
        let row = WasmFixture::github_row("github", "github_pat_TEST-ONLY", "team")?;
        let draft = provider_row_draft(&row.encode()?)?;
        assert_eq!(
            provider_draft_kind(&draft)?.to_rust()?,
            ProviderKind::Github
        );
        assert_eq!(draft.to_rust()?, ProviderDraft::from(row.provider));

        let folder =
            local_folder_provider_draft(&NookLocalFolderConfig::fixture("backups", "folder_1"))?;
        assert_eq!(
            folder.to_rust()?,
            ProviderDraft::LocalFolder(LocalFolderDraft::Selected(LocalFolderProvider {
                directory_name: "backups".to_owned().into(),
                handle_id: "folder_1".to_owned().try_into()?,
            }))
        );
        assert!(
            local_folder_provider_draft(&NookLocalFolderConfig::fixture("backups", " ")).is_err()
        );

        let authorization =
            |token: &str| -> Result<GoogleDriveAuthorization, crate::NookRejection> {
                Ok(GoogleDriveAuthorization {
                    access_token: ProviderSecretText::try_from(token.to_owned())?,
                    expires_at: IsoTimestamp::parse("2030-01-01T00:00:00Z")?,
                })
            };
        let saved =
            StoredProvider::OauthFile(OAuthFileProvider::GoogleDrive(GoogleDriveProvider {
                authorization: authorization("TEST-ONLY-old")?,
                account: OAuthAccountIdentity::Unknown,
                folder_id: GoogleDriveFolderId::parse("folder-1")?,
            }));
        let fresh = GoogleDriveSignInRequest {
            draft: ProviderDraft::from(saved.clone()),
            access: GoogleDriveAccess {
                authorization: authorization("TEST-ONLY-fresh")?,
                account: OAuthAccountIdentity::Unknown,
            },
        }
        .apply();
        let snapshot = AuthProvidersSnapshot {
            providers: vec![StorageProvider::never_synced(
                "drive".to_owned(),
                ProviderVaultScope::Unscoped,
                "2026-01-01T00:00:00Z".to_owned(),
                saved,
            )],
            active_vault_store_id: ActiveVaultScope::Unselected,
        };
        let request = wire::<ProviderSignInUpdate>(&serde_json::json!({
            "snapshot": serde_json::to_value(&snapshot)?,
            "draft": serde_json::to_value(&fresh)?,
        }))?;
        let updated = put_provider_sign_in(&request)?.to_rust()?;
        let [row] = updated.providers.as_slice() else {
            return Err(NookError::invariant("the row stays").into());
        };
        assert_eq!(
            row.provider.secrets(),
            vec![&ProviderSecretText::try_from("TEST-ONLY-fresh".to_owned())?]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn the_pat_hint_never_shows_the_token() -> Result<(), crate::NookRejection> {
        let hint = mask_github_pat_hint("github_pat_11AAAAAAAAAAAAAA");
        assert_eq!(hint.state(), NookGithubPatHintState::Available);
        assert_eq!(hint.value()?, "github_pat_11A…");
        assert_eq!(
            mask_github_pat_hint(" ").state(),
            NookGithubPatHintState::Missing
        );
        assert!(mask_github_pat_hint(" ").value().is_err());
        assert_eq!(
            local_vault_storage_args()?.to_rust()?,
            StorageConnection::Local
        );
        Ok(())
    }
}
