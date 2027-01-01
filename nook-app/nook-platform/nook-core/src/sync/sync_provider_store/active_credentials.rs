#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! The draft the active provider gives the browser.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::{LocalVaultPresence, ProviderDraft, ProviderKind, StorageProvider, StoredProvider};

/// The provider setup the login screen runs, if one runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", content = "providerKind", rename_all = "camelCase")]
pub enum ActiveProviderLoginSetup {
    Inactive,
    Active(ProviderKind),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActiveProviderCredentialsRequest {
    pub local_vault: LocalVaultPresence,
    pub login_setup: ActiveProviderLoginSetup,
    pub sync_providers: Vec<StorageProvider>,
    pub current: ProviderDraft,
}

/// The winning source alone supplies the draft. A running setup cannot
/// read a saved credential, and switching kinds discards the old draft.
enum ActiveCredentials {
    Browser,
    Current(ProviderDraft),
    Start(ProviderKind),
    Saved(StoredProvider),
}

impl From<ActiveProviderCredentialsRequest> for ActiveCredentials {
    fn from(request: ActiveProviderCredentialsRequest) -> Self {
        if let LocalVaultPresence::Present = request.local_vault {
            return Self::Browser;
        }
        match request.login_setup {
            ActiveProviderLoginSetup::Active(kind)
                if kind == ProviderKind::from(&request.current) =>
            {
                Self::Current(request.current)
            }
            ActiveProviderLoginSetup::Active(kind) => Self::Start(kind),
            ActiveProviderLoginSetup::Inactive => match request.sync_providers.into_iter().next() {
                Some(row) => Self::Saved(row.provider),
                None => Self::Current(request.current),
            },
        }
    }
}

impl From<ActiveProviderCredentialsRequest> for ProviderDraft {
    fn from(request: ActiveProviderCredentialsRequest) -> Self {
        match ActiveCredentials::from(request) {
            ActiveCredentials::Browser => Self::Local {},
            ActiveCredentials::Current(draft) => draft,
            ActiveCredentials::Start(kind) => Self::from(kind),
            ActiveCredentials::Saved(provider) => provider.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ActiveProviderCredentialsRequest, ActiveProviderLoginSetup};
    use crate::{
        LocalVaultPresence, OAuthFilePreset, ProviderDraft, ProviderKind, StorageProvider,
        StoredProvider,
    };
    use serde_json::json;

    impl ActiveProviderCredentialsRequest {
        fn fixture(current: ProviderDraft) -> Self {
            Self {
                local_vault: LocalVaultPresence::Absent,
                login_setup: ActiveProviderLoginSetup::Inactive,
                sync_providers: Vec::new(),
                current,
            }
        }
    }

    #[test]
    fn this_browsers_vault_projects_the_local_draft() -> anyhow::Result<()> {
        let mut request = ActiveProviderCredentialsRequest::fixture(ProviderDraft::from(
            StoredProvider::github_fixture()?,
        ));
        request.local_vault = LocalVaultPresence::Present;
        request.login_setup = ActiveProviderLoginSetup::Active(ProviderKind::S3);
        assert_eq!(ProviderDraft::from(request), ProviderDraft::Local {});
        Ok(())
    }

    #[test]
    fn a_running_setup_keeps_its_own_draft_and_begins_another_kind() -> anyhow::Result<()> {
        let github = ProviderDraft::from(StoredProvider::github_fixture()?);
        let mut same = ActiveProviderCredentialsRequest::fixture(github.clone());
        same.login_setup = ActiveProviderLoginSetup::Active(ProviderKind::Github);
        assert_eq!(ProviderDraft::from(same), github);
        let icloud = ProviderKind::OauthFile(OAuthFilePreset::ICloud);
        let mut other = ActiveProviderCredentialsRequest::fixture(github);
        other.login_setup = ActiveProviderLoginSetup::Active(icloud);
        other.sync_providers = vec![StorageProvider::fixture(
            "s3",
            StoredProvider::s3_fixture()?,
        )];
        assert_eq!(ProviderDraft::from(other), ProviderDraft::from(icloud));
        Ok(())
    }

    #[test]
    fn the_first_sync_provider_becomes_the_draft_and_none_keeps_the_current() -> anyhow::Result<()>
    {
        let current = ProviderDraft::from(ProviderKind::Github);
        let mut request = ActiveProviderCredentialsRequest::fixture(current.clone());
        request.sync_providers = vec![
            StorageProvider::fixture("s3", StoredProvider::s3_fixture()?),
            StorageProvider::fixture("drive", StoredProvider::google_drive_fixture()?),
        ];
        assert_eq!(
            ProviderDraft::from(request),
            ProviderDraft::from(StoredProvider::s3_fixture()?)
        );
        assert_eq!(
            ProviderDraft::from(ActiveProviderCredentialsRequest::fixture(current.clone())),
            current
        );
        Ok(())
    }

    #[test]
    fn the_request_reads_named_states_only() -> anyhow::Result<()> {
        let request: ActiveProviderCredentialsRequest = serde_json::from_value(json!({
            "localVault": LocalVaultPresence::Absent as u32,
            "loginSetup": {
                "state": "active",
                "providerKind": { "type": "oauth-file", "preset": "google-drive" },
            },
            "syncProviders": [],
            "current": { "type": "local" },
        }))?;
        assert_eq!(
            ProviderDraft::from(request),
            ProviderDraft::from(ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive))
        );
        assert!(
            serde_json::from_value::<ActiveProviderCredentialsRequest>(json!({
                "localVaultPresent": true,
                "loginSetup": { "state": "inactive" },
                "syncProviders": [],
                "current": { "type": "local" },
            }))
            .is_err()
        );
        Ok(())
    }
}
