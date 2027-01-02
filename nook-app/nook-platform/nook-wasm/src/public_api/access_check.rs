//! Check which vaults a passkey opens, read-only.
//!
//! A source is this browser or one addressed provider location. Its keyring logs and vault logs
//! are read, the checked key is tried against them in memory, and
//! the result says which vaults it opens by name. Nothing is stored, imported, or
//! written, and the checked app keys are dropped afterwards.
use crate::passkey_browser::{ReportedCredentialId, ReportedUserHandle};
use crate::storage::github_events::GitHubRepository;
use crate::storage::icloud::ICloudLocation;
use crate::storage::local_folder::{LocalFolderHandles, LocalFolderLocation};
use crate::storage::opened_location::OpenedLocation;
use crate::storage::provider_vault_listing::{DriveVaultListing, SourceContents};
use crate::storage::s3::{S3Storage, S3VaultListing};
use crate::{BrowserPasskeyClient, DriveStorageClient, NookDatabase, NookError};
use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppKey, CheckedVaultEvents, CredentialCheckReport, LocalFolderHandleId, PasskeyAccessCheck,
    PasskeyMemberSigner, PasskeyRecoveryInput, PasskeyRecoveryRequest, ProviderKeyringLogEvents,
    ProviderSecretText, SigningSeedHex, StoreId, WebAuthnCredentialId, WebAuthnPrfOutput,
    WebAuthnUserHandle, WrappedDeviceIdentity,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// Where a check reads keyring logs and vaults from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", content = "source", rename_all = "camelCase")]
pub enum NookAccessCheckSource {
    /// The keyrings and vaults stored on this browser.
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
        let assertion = CheckedPasskey { rp_id }.assertion().await?;
        let store = NookDatabase::load_local_key_store().await?;
        let local_keys = PasskeyRecoveryInput::from(&assertion).local_access_keys(&store)?;
        // The same credential may also own a legacy, deterministic membership.
        // Neither proof needs an event signer or an unlocked session.
        let legacy_key = AppKey::try_from(
            &assertion
                .user_handle
                .derive_identity(&assertion.prf_output)?,
        )?;
        let check = PasskeyAccessCheck {
            app_key: &legacy_key,
            fingerprint: assertion.fingerprint,
            keyring_logs: self.keyring_logs,
            vaults: self.vaults,
        };
        Ok(check.report_with_local_keys(&local_keys)?.encode()?)
    }

    pub(crate) fn access_check(self, passkey: &DerivedPasskey) -> PasskeyAccessCheck<'_> {
        PasskeyAccessCheck {
            app_key: &passkey.app_key,
            fingerprint: passkey.fingerprint.clone(),
            keyring_logs: self.keyring_logs,
            vaults: self.vaults,
        }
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
                share: Cow::Owned(nook_core::ICloudSharedTarget::try_from(share_target)?),
            }),
            Self::GoogleDrive { access_token } => OpenedLocation::GoogleDrive(DriveVaultListing {
                token: access_token,
                root: Cow::Owned(
                    DriveStorageClient::new(access_token)
                        .existing_nook_root()
                        .await?,
                ),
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
        let directory = NookDatabase::load_keyring_directory().await?;
        let mut keyring_logs = Vec::new();
        for record in directory.keyrings() {
            let log = NookDatabase::load_keyring_log(&record.keyring_id).await?;
            keyring_logs.push(ProviderKeyringLogEvents {
                keyring_id: record.keyring_id.clone(),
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
            // A vault no keyring on this browser owns is not one it can check.
            let Some(owner) = directory
                .keyrings()
                .iter()
                .find(|record| record.owns_vault(&store_id))
            else {
                continue;
            };
            vaults.push(CheckedVaultEvents {
                events: NookDatabase::load_local_event_writes(store_id.as_str()).await?,
                filed_under: owner.keyring_id.clone(),
                store_id,
            });
        }
        Ok(SourceContents {
            keyring_logs,
            vaults,
        })
    }
}

/// One passkey the browser lets the user pick, on this relying party.
pub(crate) struct CheckedPasskey<'a> {
    pub(crate) rp_id: &'a str,
}

struct AccessAssertion {
    fingerprint: nook_auth2::CredentialLabel,
    credential_id: WebAuthnCredentialId,
    user_handle: WebAuthnUserHandle,
    prf_output: WebAuthnPrfOutput,
}

impl<'a> From<&'a AccessAssertion> for PasskeyRecoveryInput<'a> {
    fn from(assertion: &'a AccessAssertion) -> Self {
        Self {
            credential_id: &assertion.credential_id,
            user_handle: &assertion.user_handle,
            prf_output: &assertion.prf_output,
        }
    }
}

/// A passkey's re-derived app key and member signer, the record that
/// protects the app key with that passkey, and the fingerprint that names it.
pub(crate) struct DerivedPasskey {
    pub(crate) ceremony_rp: nook_core::CreationRpId,
    pub(crate) fingerprint: nook_auth2::CredentialLabel,
    pub(crate) app_key: AppKey,
    pub(crate) signer: SigningSeedHex,
    pub(crate) record: WrappedDeviceIdentity,
}

impl CheckedPasskey<'_> {
    async fn assertion(&self) -> Result<AccessAssertion, NookError> {
        let request_options = BrowserPasskeyClient::recovery_options(self.rp_id)?;
        let credential = BrowserPasskeyClient::get_credential(&request_options).await?;
        let raw_credential_id = ReportedCredentialId::try_from(&credential)?;
        let credential_id = WebAuthnCredentialId::try_from(raw_credential_id)?;
        let fingerprint = nook_auth2::CredentialFingerprint::from(&credential_id).into();
        let user_handle = WebAuthnUserHandle::try_from(ReportedUserHandle::try_from(&credential)?)?;
        Ok(AccessAssertion {
            fingerprint,
            credential_id,
            user_handle,
            prf_output: WebAuthnPrfOutput::try_from(&credential)?,
        })
    }

    /// Only a recoverable membership can supply a signer for the keyring picker.
    pub(crate) async fn derive(&self) -> Result<DerivedPasskey, NookError> {
        let assertion = self.assertion().await?;
        let material = PasskeyRecoveryRequest::deterministic()
            .recover(&PasskeyRecoveryInput::from(&assertion))?;
        let PasskeyMemberSigner::Derived(signer) = material.signer() else {
            return Err(NookError::invariant(
                "A passkey-derived app key must derive its member signer.",
            ));
        };
        Ok(DerivedPasskey {
            ceremony_rp: BrowserPasskeyClient::ceremony_rp(self.rp_id),
            fingerprint: assertion.fingerprint,
            app_key: AppKey::try_from(material.identity_secret())?,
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
    use nook_core::KeyringId;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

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
        use nook_core::{
            DriveRequest, NookFailure, ProtocolViolation, ProviderFailure, ProviderFailureCause,
            ProviderRequest, ValidationKind,
        };
        const READ: &str = "drive/v3/files?";
        let folder = serde_json::json!({
            "name": nook_core::DriveVaultFolderLookup::root_name(),
            "mimeType": "application/vnd.google-apps.folder",
            "id": "selected-folder",
        });
        for (files, expected) in [
            (
                vec![],
                Err(NookFailure::Provider(ProviderFailure {
                    request: ProviderRequest::GoogleDrive(DriveRequest::VaultFolderList),
                    cause: ProviderFailureCause::Protocol(ProtocolViolation::MissingNamespace),
                })),
            ),
            (vec![folder.clone()], Ok("selected-folder".to_owned())),
            (
                vec![folder.clone(), folder],
                Err(NookFailure::Validation(
                    ValidationKind::GoogleDriveVaultFolderAmbiguous,
                )),
            ),
        ] {
            let response = serde_json::json!({ "files": files }).to_string();
            let stub = FetchStub::install(vec![FetchRoute::ok("GET", READ, &response)])?;
            let result = existing_google_drive_vault_folder_id("test-token").await;
            assert_eq!(
                result.map_err(|rejection| NookFailure::from(&rejection)),
                expected
            );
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
            token: ProviderSecretText::try_from("test-token".to_owned())?,
            repo: "chosen".to_owned(),
        }
        .encode()?;
        use nook_core::{GitHubRepositoryOutcome, NookFailure};
        for (failure, expected) in [
            (
                vec![FetchRoute::failing("GET", REPO, 404)],
                GitHubRepositoryOutcome::NotFound,
            ),
            (
                vec![FetchRoute::failing("GET", REPO, 403)],
                GitHubRepositoryOutcome::Other,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 404), repo(), repo()],
                GitHubRepositoryOutcome::Other,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 403), repo(), repo()],
                GitHubRepositoryOutcome::Other,
            ),
            (
                vec![FetchRoute::failing("GET", TREE, 409), repo(), repo()],
                GitHubRepositoryOutcome::Other,
            ),
        ] {
            let stub = FetchStub::install(std::iter::once(user()).chain(failure).collect())?;
            let Err(error) = list_remote_vaults(&source, "").await else {
                anyhow::bail!("an unreadable repository or tree cannot be reported empty");
            };
            assert_eq!(
                GitHubRepositoryOutcome::from(&NookFailure::from(&error)),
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
        let listing = WasmFixture::js(list_remote_vaults(&source, "").await)?.decode()?;
        assert!(listing.vaults.is_empty() && listing.keyrings.is_empty());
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
            token: ProviderSecretText::try_from("test-token".to_owned())?,
            share_target: (&target).try_into()?,
        }
        .encode()?;
        const QUERY: &str = "/shared/records/query";
        let stub = FetchStub::install(
            (0..3)
                .map(|_| FetchRoute::ok("POST", QUERY, r#"{"records":[]}"#))
                .collect(),
        )?;
        let listing = WasmFixture::js(list_remote_vaults(&source, "").await)?.decode()?;
        assert!(listing.vaults.is_empty() && listing.keyrings.is_empty());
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
    async fn a_source_that_keeps_only_a_keyring_log_holds_no_vault() -> anyhow::Result<()> {
        let folder = format!("check-{}", KeyringId::generate()?.as_str());
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let keyring_id = NookDatabase::load_keyring_directory()
            .await?
            .selected()?
            .keyring_id
            .clone();
        let events = NookDatabase::load_keyring_log(&keyring_id)
            .await?
            .storage_bytes()?;
        let handles = LocalFolderHandles::current();
        handles.register_private_folder(&folder).await?;
        handles
            .write_keyring_log(&folder, &keyring_id, &events)
            .await?;

        // This browser and the folder both keep the keyring's log and no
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
                    .keyring_logs
                    .iter()
                    .any(|log| log.keyring_id == keyring_id)
            );
        }
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
