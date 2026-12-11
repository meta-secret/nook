//! Check which vaults a passkey opens, read-only.
//!
//! A source is this browser or one addressed provider location. Its identity logs and vault logs
//! are read, the checked key is tried against them in memory, and
//! the result says which vaults it opens by name. Nothing is stored, imported, or
//! written, and the passkey's re-derived app key is dropped afterwards.
use crate::storage::github_events::GitHubRepository;
use crate::storage::icloud::ICloudLocation;
use crate::storage::local_folder::{LocalFolderHandles, LocalFolderLocation};
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::{DriveVaultListing, SourceContents};
use crate::storage::s3::{S3Storage, S3VaultListing};
use crate::{BrowserPasskeyClient, DriveStorageClient, NookDatabase, NookError};
use crate::{TypedInput, TypedOutput};
use nook_core::{
    CheckedVaultEvents, CredentialCheckReport, DeviceIdentity, LocalFolderHandleId,
    PasskeyAccessCheck, PasskeyAccessProfile, PasskeyMemberSigner, PasskeyRecoveryInput,
    PasskeyRecoveryRequest, ProviderIdentityLogEvents, ProviderSecretText, SigningSeedHex, StoreId,
    WebAuthnCredentialId, WebAuthnPrfOutput, WebAuthnUserHandle, WrappedDeviceIdentity,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroize;

/// Where a check reads identity logs and vaults from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "source", rename_all = "camelCase")]
pub enum NookAccessCheckSource {
    /// The identities and vaults stored on this browser.
    ThisBrowser,
    /// One provider location the page names.
    Remote(NookRemoteSource),
}

/// A provider location the page names, read with the credential it carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NookRemoteSource {
    /// An existing repository of the account identified by this token.
    Github {
        token: ProviderSecretText,
        repo: String,
    },
    /// A share previously created or accepted by the signed-in account.
    #[serde(rename = "iCloud")]
    ICloud {
        token: ProviderSecretText,
        share_target: nook_core::ICloudShareTargetId,
    },
    /// A signed-in Google account's Nook root.
    GoogleDrive { access_token: ProviderSecretText },
    /// A local folder the user picked, by its stored handle.
    LocalFolder { handle_id: LocalFolderHandleId },
    /// An S3 location with this device's key: a validated setup draft, or a
    /// saved row's S3 block.
    S3 {
        configuration: nook_core::S3Connection,
    },
}

impl SourceContents {
    /// Ask for one passkey and check what it opens here.
    pub(crate) async fn check_passkey(
        self,
        rp_id: &str,
    ) -> Result<tsify::Ts<CredentialCheckReport>, NookError> {
        let passkey = CheckedPasskey { rp_id }.derive().await?;
        Ok(self.report_for(&passkey)?.encode()?)
    }

    pub(crate) fn report_for(
        self,
        passkey: &DerivedPasskey,
    ) -> Result<CredentialCheckReport, NookError> {
        Ok(PasskeyAccessCheck {
            app_key: &passkey.app_key,
            fingerprint: passkey.fingerprint.clone(),
            identity_logs: self.identity_logs,
            vaults: self.vaults,
        }
        .report()?)
    }
}

impl NookAccessCheckSource {
    pub(crate) async fn contents(&self) -> Result<SourceContents, NookError> {
        match self {
            Self::ThisBrowser => Self::browser_contents().await,
            Self::Remote(source) => source.open().await?.contents().await,
        }
    }
}

impl NookRemoteSource {
    /// Open the location with the credential it carries, without provisioning it.
    pub(crate) async fn open(&self) -> Result<OpenedLocation<'_>, NookError> {
        Ok(match self {
            Self::Github { token, repo } => {
                OpenedLocation::Github(GitHubRepository::existing(token, repo).await?)
            }
            Self::ICloud {
                token,
                share_target,
            } => OpenedLocation::ICloud(ICloudLocation {
                token,
                share: Cow::Owned(share_target.target()?),
            }),
            Self::GoogleDrive { access_token } => OpenedLocation::GoogleDrive(DriveVaultListing {
                token: access_token,
                root: DriveStorageClient::new(access_token)
                    .existing_nook_root()
                    .await?,
            }),
            Self::LocalFolder { handle_id } => OpenedLocation::LocalFolder(LocalFolderLocation {
                folder: LocalFolderHandles::current()
                    .open_folder(handle_id.as_str())
                    .await?,
            }),
            Self::S3 { configuration } => OpenedLocation::S3(S3VaultListing {
                storage: S3Storage {
                    connection: configuration,
                },
            }),
        })
    }
}

/// List the vaults at an explicitly addressed location without connecting or saving it.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn list_remote_vaults(
    source: &tsify::Ts<NookRemoteSource>,
    session_app_id: &str,
) -> Result<tsify::Ts<nook_core::ProviderVaultListing>, crate::NookRejection> {
    let source = source.decode()?;
    Ok(source.open().await?.listing(session_app_id).await?.encode()?)
}

impl NookAccessCheckSource {
    async fn browser_contents() -> Result<SourceContents, NookError> {
        let directory = NookDatabase::load_identity_directory().await?;
        let mut identity_logs = Vec::new();
        for record in directory.identities() {
            let log = NookDatabase::load_identity_log(&record.identity_id).await?;
            identity_logs.push(ProviderIdentityLogEvents {
                identity_id: record.identity_id.clone(),
                events: log
                    .storage_bytes()?
                    .into_iter()
                    .map(|(_, bytes)| bytes)
                    .collect(),
            });
        }
        let mut vaults = Vec::new();
        for entry in NookDatabase::load_vault_registry().await?.vaults {
            let store_id = StoreId::parse(&entry.store_id)?;
            // A vault no identity on this browser owns is not one it can check.
            let Some(owner) = directory
                .identities()
                .iter()
                .find(|record| record.owns_vault(&store_id))
            else {
                continue;
            };
            vaults.push(CheckedVaultEvents {
                events: NookDatabase::load_local_event_writes(store_id.as_str()).await?,
                filed_under: owner.identity_id.clone(),
                store_id,
            });
        }
        Ok(SourceContents {
            identity_logs,
            vaults,
        })
    }
}

/// One passkey the browser lets the user pick, on this relying party.
pub(crate) struct CheckedPasskey<'a> {
    pub(crate) rp_id: &'a str,
}

/// A passkey's re-derived app key and member signer, the record that
/// protects the app key with that passkey, and the fingerprint that names it.
pub(crate) struct DerivedPasskey {
    pub(crate) fingerprint: String,
    pub(crate) app_key: DeviceIdentity,
    pub(crate) signer: SigningSeedHex,
    pub(crate) record: WrappedDeviceIdentity,
}

impl CheckedPasskey<'_> {
    /// Ask for one passkey and re-derive this device's app key and its
    /// member signer from its PRF output, in memory only.
    pub(crate) async fn derive(&self) -> Result<DerivedPasskey, NookError> {
        let request_options = BrowserPasskeyClient::recovery_options(self.rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
        let raw_credential_id = BrowserPasskeyClient::credential_id(&credential)?;
        let fingerprint = PasskeyAccessProfile::credential_identifier(&raw_credential_id);
        let credential_id = WebAuthnCredentialId::try_from(raw_credential_id)?;
        let user_handle = WebAuthnUserHandle::try_from(
            BrowserPasskeyClient::assertion_user_handle(&credential)?,
        )?;
        let mut prf_output = BrowserPasskeyClient::require_prf_output(&credential)?;
        let typed_prf_output = WebAuthnPrfOutput::try_from(prf_output.clone());
        prf_output.zeroize();
        let material = PasskeyRecoveryRequest::deterministic().recover(&PasskeyRecoveryInput {
            credential_id: &credential_id,
            user_handle: &user_handle,
            prf_output: &typed_prf_output?,
        })?;
        let PasskeyMemberSigner::Derived(signer) = material.signer() else {
            return Err(NookError::invariant(
                "A passkey-derived app key must derive its member signer.",
            ));
        };
        Ok(DerivedPasskey {
            fingerprint,
            app_key: DeviceIdentity::from_secret_str(material.identity_secret())?,
            signer: signer.clone(),
            record: material.record().clone(),
        })
    }
}

/// Ask for one passkey and report which of the source's vaults it opens,
/// each proven by decrypting its key and name.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn check_passkey_access(
    source: &tsify::Ts<NookAccessCheckSource>,
    rp_id: &str,
) -> Result<tsify::Ts<CredentialCheckReport>, crate::NookRejection> {
    let source = source.decode()?;
    source.contents().await?.check_passkey(rp_id).await.map_err(Into::into)
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::NookVaultManager;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use nook_core::IdentityId;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn js<T>(result: Result<T, NookError>) -> anyhow::Result<T> {
        result.map_err(|error| anyhow::anyhow!("{error:?}"))
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn addressed_inventory_existing_drive_binding_never_creates_a_replacement_folder()
    -> anyhow::Result<()> {
        use crate::public_api::existing_google_drive_vault_folder_id;
        const READ: &str = "drive/v3/files?";
        let folder = serde_json::json!({
            "name": nook_core::DriveVaultFolderLookup::root_name(),
            "mimeType": "application/vnd.google-apps.folder",
            "id": "selected-folder",
        });
        for (files, expected) in [
            (vec![], None),
            (vec![folder.clone()], Some("selected-folder")),
            (vec![folder.clone(), folder], None),
        ] {
            let response = serde_json::json!({ "files": files }).to_string();
            let stub = FetchStub::install(vec![FetchRoute::ok("GET", READ, &response)])?;
            let result = existing_google_drive_vault_folder_id("test-token").await;
            assert_eq!(result.ok().as_deref(), expected);
            assert_eq!(stub.calls().len(), 1);
            assert!(stub.calls().iter().all(|call| call.starts_with("GET ")));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn addressed_inventory_checks_the_selected_repository_without_creating_it()
    -> anyhow::Result<()> {
        const USER: &str = "api.github.com/user";
        const REPO: &str = "api.github.com/repos/owner/chosen";
        const TREE: &str = "chosen/git/trees/main?recursive=1";
        let user = || FetchRoute::ok("GET", USER, r#"{"login":"owner","node_id":"MDQ6VXNlcjE="}"#);
        let repo = || FetchRoute::ok("GET", REPO, r#"{"default_branch":"main"}"#);
        let source = NookRemoteSource::Github {
            token: WasmFixture::secret("test-token")?,
            repo: "chosen".to_owned(),
        }
        .encode()?;
        use nook_core::ProviderFailureCode;
        use wasm_bindgen::JsCast;
        for (failure, expected) in [
            (
                vec![FetchRoute::failing("GET", REPO, 404)],
                ProviderFailureCode::GitHubRepositoryNotFound,
            ),
            (
                vec![FetchRoute::failing("GET", REPO, 403)],
                ProviderFailureCode::Unclassified,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 404), repo(), repo()],
                ProviderFailureCode::Unclassified,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 403), repo(), repo()],
                ProviderFailureCode::Unclassified,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 409), repo(), repo()],
                ProviderFailureCode::Unclassified,
            ),
        ] {
            let stub = FetchStub::install(std::iter::once(user()).chain(failure).collect())?;
            let Err(error) = list_remote_vaults(&source, "").await else {
                anyhow::bail!("an unreadable repository or tree cannot be reported empty");
            };
            let message = js_sys::Error::unchecked_from_js(error.into()).message();
            assert_eq!(
                ProviderFailureCode::classify(&String::from(message)),
                expected
            );
            assert!(stub.calls().iter().all(|call| call.starts_with("GET ")));
        }
        let mut routes = vec![user()];
        // Each traversal reads the selected repository's tree.
        for _ in 0..3 {
            routes.push(FetchRoute::ok(
                "GET",
                TREE,
                r#"{"tree":[],"truncated":false}"#,
            ));
        }
        for _ in 0..3 {
            routes.push(repo());
        }
        let stub = FetchStub::install(routes)?;
        let listing = js(list_remote_vaults(&source, "").await)?.decode()?;
        assert!(listing.vaults.is_empty() && listing.identities.is_empty());
        assert!(stub.calls().iter().all(|call| call.starts_with("GET ")));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn addressed_inventory_explicit_repository_creation_requires_created_status()
    -> anyhow::Result<()> {
        use crate::public_api::create_github_backup_repository;
        for status in [201, 200, 202, 403, 409, 422] {
            let stub = FetchStub::install(vec![FetchRoute {
                method: "POST",
                url_contains: "api.github.com/user/repos".to_owned(),
                status,
                body: "{}".to_owned(),
            }])?;
            let result = create_github_backup_repository("test-token", "chosen").await;
            assert_eq!(result.is_ok(), status == 201);
            assert_eq!(stub.calls(), ["POST https://api.github.com/user/repos"]);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn addressed_inventory_queries_only_the_selected_icloud_share() -> anyhow::Result<()> {
        let target = nook_core::ICloudSharedTarget::new(
            nook_core::ICloudShareRole::Participant,
            "zone",
            "owner",
            "root",
            "guid",
        )?;
        let source = NookRemoteSource::ICloud {
            token: WasmFixture::secret("test-token")?,
            share_target: target.to_storage_id()?.try_into()?,
        }
        .encode()?;
        const QUERY: &str = "/shared/records/query";
        let stub = FetchStub::install(
            (0..3)
                .map(|_| FetchRoute::ok("POST", QUERY, r#"{"records":[]}"#))
                .collect(),
        )?;
        let listing = js(list_remote_vaults(&source, "").await)?.decode()?;
        assert!(listing.vaults.is_empty() && listing.identities.is_empty());
        assert!(!stub.calls().is_empty());
        assert!(
            stub.calls()
                .iter()
                .all(|call| call.starts_with("POST ") && call.contains(QUERY))
        );
        drop(stub);
        let refused = FetchStub::install(vec![FetchRoute::failing("POST", QUERY, 403)])?;
        assert!(list_remote_vaults(&source, "").await.is_err());
        drop(refused);
        let _stub = FetchStub::install(
            (0..3)
                .map(|_| FetchRoute::ok("POST", QUERY, r#"{"serverErrorCode":"ACCESS_DENIED"}"#))
                .collect(),
        )?;
        assert!(list_remote_vaults(&source, "").await.is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn a_source_that_keeps_only_an_identity_log_holds_no_vault() -> anyhow::Result<()> {
        let folder = format!("check-{}", IdentityId::generate()?.as_str());
        let mut manager = NookVaultManager::new();
        js(manager.delete_local_browser_data().await)?;
        js(manager
            .finish_pin_device_protection("access check pin".to_owned())
            .await)?;
        js(manager.ensure_identity_control_log().await)?;
        let identity_id = NookDatabase::load_identity_directory()
            .await?
            .selected()?
            .identity_id
            .clone();
        let events = NookDatabase::load_identity_log(&identity_id)
            .await?
            .storage_bytes()?;
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&folder).await?;
        handles
            .write_identity_log(&folder, &identity_id, &events)
            .await?;

        // This browser and the folder both keep the identity's log and no
        // vault.
        for source in [
            NookAccessCheckSource::ThisBrowser,
            NookAccessCheckSource::Remote(NookRemoteSource::LocalFolder {
                handle_id: LocalFolderHandleId::try_from(folder.clone())?,
            }),
        ] {
            let contents = source.contents().await?;
            assert!(contents.vaults.is_empty());
            assert!(
                contents
                    .identity_logs
                    .iter()
                    .any(|log| log.identity_id == identity_id)
            );
        }
        js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
