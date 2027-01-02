//! Google Drive Nook root helpers. Opening, creating, and sharing the root
//! need only `drive.file`; reading events other authorized accounts created
//! there also needs `drive.readonly`.
//!
//! Every Drive provider syncs under the account's one `Nook` root folder in
//! My Drive, each keyring and vault in its own subfolder. The root's Drive
//! permissions are the provider's authorized accounts: sharing it with an
//! account lets a device signed in as that account join the vault.

use crate::DriveStorageClient;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{
    AnswerDefect, AuthorizedAccountList, DriveFolderPermissions, DriveRequest, GoogleDriveFolderId,
};

use super::drive::wire::{DriveCreatedFolder, DrivePageRequest, PageAfter, PageCompletion};
use super::omittable_list::OmittableList;
use crate::NookError;
use crate::types::NookDriveRootOrigin;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveFolderCreateRequest<'a> {
    name: &'a str,
    mime_type: nook_core::DriveMimeType,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveFolderPermissionRequest<'a> {
    #[serde(rename = "type")]
    permission_type: nook_core::DrivePermissionType,
    role: nook_core::DrivePermissionRole,
    email_address: &'a nook_core::AuthorizedAccountEmail,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveVaultFolderListResponse {
    files: OmittableList<nook_core::DriveVaultFolderObservation>,
    next_page_token: PageCompletion,
}

/// The vault folder Connect & sync bound the provider to.
pub(crate) struct DriveVaultFolderConnection {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Whether the folder existed before this connect, keeping its events,
    /// or was created by it.
    pub(crate) origin: NookDriveRootOrigin,
}

/// Only a completed permissions read can create this handle. It owns the
/// credential-bound client which must publish the next operation.
pub(crate) struct ListedDriveFolder<'a> {
    client: DriveStorageClient<'a>,
    permissions: DriveFolderPermissions,
}

impl DriveStorageClient<'_> {
    /// My Drive root folders this account owns with exactly this name. With
    /// `drive.file` alone Drive reports only folders Nook created.
    fn vault_folder_query(name: &str) -> String {
        let escaped_name = name.replace('\\', "\\\\").replace('\'', "\\'");
        format!(
            "name = '{escaped_name}' and mimeType = '{}' and 'root' in parents and 'me' in owners and trashed = false",
            nook_core::DRIVE_FOLDER_MIME_TYPE
        )
    }
}

impl DriveStorageClient<'_> {
    /// The created root, which must carry a non-blank id and name; nothing
    /// stands in for either.
    fn created_root(created: DriveCreatedFolder) -> Result<DriveCreatedFolder, NookError> {
        if created.id.trim().is_empty() || created.name.trim().is_empty() {
            return Err(DriveRequest::VaultFolderCreate.malformed(AnswerDefect::UnexpectedShape));
        }
        Ok(created)
    }
}

/// Open the account's one Nook root folder, creating it only when none
/// exists. Requires `drive.file` scope.
impl DriveStorageClient<'_> {
    /// The account's Nook root, looked up without creating it.
    pub(crate) async fn find_vault_folder(
        &self,
    ) -> Result<nook_core::DriveVaultFolderSelection, NookError> {
        let folders = self.list_vault_folders().await?;
        Ok(nook_core::DriveVaultFolderLookup { folders: &folders }.select()?)
    }

    pub(crate) async fn connect_vault_folder(
        &self,
    ) -> Result<DriveVaultFolderConnection, NookError> {
        let folder_name = nook_core::DriveVaultFolderLookup::root_name();
        if let nook_core::DriveVaultFolderSelection::Existing(folder_id) =
            self.find_vault_folder().await?
        {
            return Ok(DriveVaultFolderConnection {
                id: folder_id.into_inner(),
                name: folder_name.to_owned(),
                origin: NookDriveRootOrigin::Existing,
            });
        }
        let created = self.create_vault_folder(folder_name).await?;
        Ok(DriveVaultFolderConnection {
            id: created.id,
            name: created.name,
            origin: NookDriveRootOrigin::Created,
        })
    }

    async fn list_vault_folders(
        &self,
    ) -> Result<Vec<nook_core::DriveVaultFolderObservation>, NookError> {
        let query =
            DriveStorageClient::vault_folder_query(nook_core::DriveVaultFolderLookup::root_name());
        let mut page_token = DrivePageRequest::FirstPage;
        let mut folders = Vec::new();
        loop {
            let mut request = self
                .authorize(self.client.get("https://www.googleapis.com/drive/v3/files"))
                .query(&[
                    ("q", query.as_str()),
                    ("fields", "nextPageToken,files(id,name,mimeType)"),
                    ("pageSize", "100"),
                    ("spaces", "drive"),
                ]);
            if let DrivePageRequest::Continuation(page) = &page_token {
                request = request.query(&[("pageToken", page.as_str())]);
            }
            let parsed: DriveVaultFolderListResponse =
                DriveRequest::VaultFolderList.json(request).await?;

            folders.extend(parsed.files);
            page_token = match PageAfter::from(parsed.next_page_token) {
                PageAfter::Next(next) => next,
                PageAfter::Done => return Ok(folders),
            };
        }
    }

    /// Create the Nook root; Drive's answer must name it, with the id and
    /// name the request asked back.
    async fn create_vault_folder(
        &self,
        folder_name: &str,
    ) -> Result<DriveCreatedFolder, NookError> {
        let created: DriveCreatedFolder = DriveRequest::VaultFolderCreate
            .json(
                self.authorize(
                    self.client
                        .post("https://www.googleapis.com/drive/v3/files"),
                )
                .query(&[("fields", "id,name")])
                .header("Content-Type", "application/json")
                .json(&DriveFolderCreateRequest {
                    name: folder_name,
                    mime_type: nook_core::DriveMimeType::Folder,
                }),
            )
            .await?;

        DriveStorageClient::created_root(created)
    }
}

/// Grant writer access on the vault folder to one more authorized account.
impl ListedDriveFolder<'_> {
    pub(crate) fn accounts(&self) -> &AuthorizedAccountList {
        self.permissions.accounts()
    }

    pub(crate) async fn share_folder_with_email(self, email: &str) -> Result<Self, NookError> {
        let addition = self.permissions.addition(email)?;
        let url = addition
            .folder()
            .permissions_url()
            .map_err(|error| DriveRequest::PermissionCreate.response_error(error))?;
        DriveRequest::PermissionCreate
            .successful(
                self.client
                    .authorize(self.client.client.post(url))
                    .query(&[
                        ("sendNotificationEmail", "true"),
                        ("supportsAllDrives", "true"),
                    ])
                    .header("Content-Type", "application/json")
                    .json(&DriveFolderPermissionRequest {
                        permission_type: nook_core::DrivePermissionType::User,
                        role: nook_core::DrivePermissionRole::Writer,
                        email_address: addition.email(),
                    }),
            )
            .await?;
        self.client
            .read_permissions(addition.folder().clone())
            .await
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DrivePermissionListResponse {
    permissions: OmittableList<nook_core::DrivePermissionObservation>,
    next_page_token: PageCompletion,
}

/// Read and revoke the vault folder's Drive permissions: its authorized
/// accounts. Requires `drive.file` on a folder this app created.
impl<'a> DriveStorageClient<'a> {
    pub(crate) async fn list_folder_permissions(
        self,
        folder_id: &str,
    ) -> Result<ListedDriveFolder<'a>, NookError> {
        self.read_permissions(GoogleDriveFolderId::parse(folder_id)?)
            .await
    }

    async fn read_permissions(
        self,
        folder_id: GoogleDriveFolderId,
    ) -> Result<ListedDriveFolder<'a>, NookError> {
        let url = folder_id
            .permissions_url()
            .map_err(|error| DriveRequest::PermissionList.response_error(error))?;
        let mut page_token = DrivePageRequest::FirstPage;
        let mut permissions = Vec::new();
        loop {
            let mut request = self.authorize(self.client.get(url.clone())).query(&[
                (
                    "fields",
                    "nextPageToken,permissions(id,type,role,emailAddress,deleted)",
                ),
                ("pageSize", "100"),
                ("supportsAllDrives", "true"),
            ]);
            if let DrivePageRequest::Continuation(page) = &page_token {
                request = request.query(&[("pageToken", page.as_str())]);
            }
            let parsed: DrivePermissionListResponse =
                DriveRequest::PermissionList.json(request).await?;

            permissions.extend(parsed.permissions);
            page_token = match PageAfter::from(parsed.next_page_token) {
                PageAfter::Next(next) => next,
                PageAfter::Done => break,
            };
        }
        Ok(ListedDriveFolder {
            client: self,
            permissions: folder_id.permissions(permissions),
        })
    }
}

impl ListedDriveFolder<'_> {
    pub(crate) async fn delete_folder_permission(self, email: &str) -> Result<Self, NookError> {
        let removal = self.permissions.removal(email)?;
        let url = removal
            .permission_url()
            .map_err(|error| DriveRequest::PermissionDelete.response_error(error))?;
        DriveRequest::PermissionDelete
            .successful(
                self.client
                    .authorize(self.client.client.delete(url))
                    .query(&[("supportsAllDrives", "true")]),
            )
            .await?;
        self.client.read_permissions(removal.folder().clone()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn drive_folder_answers_decode_documented_absence_and_require_the_rest() -> anyhow::Result<()> {
        let listed: DriveVaultFolderListResponse = serde_json::from_str(
            r#"{"files":[{"id":"folder-1","name":"nook-events","mimeType":"application/vnd.google-apps.folder"}],"nextPageToken":"next"}"#,
        )?;
        assert_eq!(
            listed.next_page_token,
            PageCompletion::Continue("next".to_owned())
        );
        assert_eq!(listed.files.into_iter().len(), 1);
        // The last page may omit both; files.list does not promise the array.
        let empty: DriveVaultFolderListResponse = serde_json::from_str("{}")?;
        assert_eq!(empty.next_page_token, PageCompletion::Complete);
        assert_eq!(empty.files.into_iter().len(), 0);
        let permissions: DrivePermissionListResponse = serde_json::from_str("{}")?;
        assert_eq!(permissions.permissions.into_iter().len(), 0);
        // A created root needs a non-blank id and name; nothing stands in.
        let created = DriveStorageClient::created_root(serde_json::from_str(
            r#"{"id":"folder-1","name":"Shared"}"#,
        )?)?;
        assert_eq!(
            (created.id.as_str(), created.name.as_str()),
            ("folder-1", "Shared")
        );
        for blank in [
            r#"{"id":"  ","name":"Shared"}"#,
            r#"{"id":"folder-1","name":" "}"#,
        ] {
            assert!(DriveStorageClient::created_root(serde_json::from_str(blank)?).is_err());
        }
        assert!(serde_json::from_str::<DriveCreatedFolder>(r#"{"id":"folder-1"}"#).is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn vault_folder_lookup_scopes_to_owned_root_folders_and_escapes_the_name() {
        assert_eq!(
            DriveStorageClient::vault_folder_query("Bob's \\ vault"),
            "name = 'Bob\\'s \\\\ vault' and mimeType = 'application/vnd.google-apps.folder' and 'root' in parents and 'me' in owners and trashed = false"
        );
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::{AuthorizedAccountRole, ProviderSecretText, ValidationError};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    struct FolderPermissions;

    impl FolderPermissions {
        const LIST: &str = "https://www.googleapis.com/drive/v3/files/folder-1/permissions?fields=nextPageToken%2Cpermissions%28id%2Ctype%2Crole%2CemailAddress%2Cdeleted%29&pageSize=100&supportsAllDrives=true";
        const GRANT: &str = "https://www.googleapis.com/drive/v3/files/folder-1/permissions?sendNotificationEmail=true&supportsAllDrives=true";
        const REVOKE: &str = "https://www.googleapis.com/drive/v3/files/folder-1/permissions/writer-42?supportsAllDrives=true";
        const WRITER: &str = r#"{"permissions":[{"id":"writer-42","type":"user","role":"writer","emailAddress":"guest@example.org"}]}"#;
    }

    #[wasm_bindgen_test]
    async fn shared_drive_input_guards_fail_before_network_access() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("ya29.test".to_owned())?;
        let stub = FetchStub::install(vec![FetchRoute::ok("GET", FolderPermissions::LIST, "{}")])?;
        assert!(matches!(
            DriveStorageClient::new(&token)
                .list_folder_permissions("")
                .await,
            Err(NookError::Validation(
                ValidationError::SharedStorageTargetRequired
            ))
        ));
        assert!(stub.calls().is_empty());

        let listed = DriveStorageClient::new(&token)
            .list_folder_permissions("folder-1")
            .await?;
        assert!(matches!(
            listed.share_folder_with_email("").await,
            Err(NookError::Validation(
                ValidationError::SharedJoinerIdentityRequired
            ))
        ));
        assert_eq!(stub.calls(), [format!("GET {}", FolderPermissions::LIST)]);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn granting_access_returns_the_writer_from_the_refreshed_folder() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("ya29.test".to_owned())?;
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", FolderPermissions::LIST, "{}"),
            FetchRoute::ok("POST", FolderPermissions::GRANT, "{}"),
            FetchRoute::ok("GET", FolderPermissions::LIST, FolderPermissions::WRITER),
        ])?;
        let listed = DriveStorageClient::new(&token)
            .list_folder_permissions("folder-1")
            .await?;
        let refreshed = listed.share_folder_with_email("guest@example.org").await?;
        let [writer] = refreshed.accounts().accounts.as_slice() else {
            anyhow::bail!("expected the granted writer after refresh");
        };
        assert_eq!(writer.access_id, "writer-42");
        assert_eq!(writer.role, AuthorizedAccountRole::Writer);
        assert!(writer.email.matches("guest@example.org"));
        assert_eq!(
            stub.calls(),
            [
                format!("GET {}", FolderPermissions::LIST),
                format!("POST {}", FolderPermissions::GRANT),
                format!("GET {}", FolderPermissions::LIST),
            ]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn revoking_access_uses_the_listed_permission_and_refreshes_the_folder()
    -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("ya29.test".to_owned())?;
        let next = format!("{}&pageToken=next", FolderPermissions::LIST);
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                FolderPermissions::LIST,
                r#"{"permissions":[{"id":"owner","type":"user","role":"owner","emailAddress":"owner@example.org"}],"nextPageToken":"next"}"#,
            ),
            FetchRoute::ok("GET", &next, FolderPermissions::WRITER),
            FetchRoute::ok("DELETE", FolderPermissions::REVOKE, ""),
            FetchRoute::ok(
                "GET",
                FolderPermissions::LIST,
                r#"{"permissions":[{"id":"owner","type":"user","role":"owner","emailAddress":"owner@example.org"}]}"#,
            ),
        ])?;
        let listed = DriveStorageClient::new(&token)
            .list_folder_permissions("folder-1")
            .await?;
        let refreshed = listed.delete_folder_permission("GUEST@example.org").await?;
        let [owner] = refreshed.accounts().accounts.as_slice() else {
            anyhow::bail!("only the owner remains after revocation");
        };
        assert_eq!(owner.role, AuthorizedAccountRole::Owner);
        assert!(owner.email.matches("owner@example.org"));
        assert_eq!(
            stub.calls(),
            [
                format!("GET {}", FolderPermissions::LIST),
                format!("GET {next}"),
                format!("DELETE {}", FolderPermissions::REVOKE),
                format!("GET {}", FolderPermissions::LIST),
            ]
        );
        Ok(())
    }
}
