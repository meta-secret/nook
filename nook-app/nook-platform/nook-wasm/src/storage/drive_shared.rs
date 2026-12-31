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
use nook_core::{AnswerDefect, DriveRequest, ProtocolViolation};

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
    email_address: &'a str,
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

pub(crate) struct DriveStorageClientShareFolderWithEmail<'a> {
    pub(crate) folder_id: &'a str,
    pub(crate) email: &'a str,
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
        let token = self.as_str();
        let query =
            DriveStorageClient::vault_folder_query(nook_core::DriveVaultFolderLookup::root_name());
        let mut page_token = DrivePageRequest::FirstPage;
        let mut folders = Vec::new();
        loop {
            let mut request = self
                .client
                .get("https://www.googleapis.com/drive/v3/files")
                .query(&[
                    ("q", query.as_str()),
                    ("fields", "nextPageToken,files(id,name,mimeType)"),
                    ("pageSize", "100"),
                    ("spaces", "drive"),
                ])
                .bearer_auth(token);
            if let DrivePageRequest::Continuation(page) = &page_token {
                request = request.query(&[("pageToken", page.as_str())]);
            }
            let parsed: DriveVaultFolderListResponse =
                DriveRequest::VaultFolderList.json(request).await?;

            folders.extend(parsed.files.into_rows());
            page_token = match DrivePageRequest::after(parsed.next_page_token) {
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
        let token = self.as_str();
        let client = &self.client;
        let created: DriveCreatedFolder = DriveRequest::VaultFolderCreate
            .json(
                client
                    .post("https://www.googleapis.com/drive/v3/files")
                    .query(&[("fields", "id,name")])
                    .bearer_auth(token)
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
impl DriveStorageClient<'_> {
    pub(crate) async fn share_folder_with_email(
        &self,
        request: DriveStorageClientShareFolderWithEmail<'_>,
    ) -> Result<(), NookError> {
        let DriveStorageClientShareFolderWithEmail { folder_id, email } = request;
        let token = self.as_str();
        let folder_id = folder_id.trim();
        let email = email.trim();
        if folder_id.is_empty() {
            return Err(DriveRequest::PermissionCreate.protocol(ProtocolViolation::InvalidTarget));
        }
        if email.is_empty() {
            return Err(DriveRequest::PermissionCreate.protocol(ProtocolViolation::InvalidAccount));
        }
        let client = &self.client;
        let url = format!(
            "https://www.googleapis.com/drive/v3/files/{}/permissions",
            urlencoding::encode(folder_id)
        );
        DriveRequest::PermissionCreate
            .successful(
                client
                    .post(&url)
                    .query(&[
                        ("sendNotificationEmail", "true"),
                        ("supportsAllDrives", "true"),
                    ])
                    .bearer_auth(token)
                    .header("Content-Type", "application/json")
                    .json(&DriveFolderPermissionRequest {
                        permission_type: nook_core::DrivePermissionType::User,
                        role: nook_core::DrivePermissionRole::Writer,
                        email_address: email,
                    }),
            )
            .await?;
        Ok(())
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
impl DriveStorageClient<'_> {
    pub(crate) async fn list_folder_permissions(
        &self,
        folder_id: &str,
    ) -> Result<Vec<nook_core::DrivePermissionObservation>, NookError> {
        let token = self.as_str();
        let folder_id = nook_core::GoogleDriveFolderId::parse(folder_id)?;
        let url = format!(
            "https://www.googleapis.com/drive/v3/files/{}/permissions",
            urlencoding::encode(folder_id.as_str())
        );
        let mut page_token = DrivePageRequest::FirstPage;
        let mut permissions = Vec::new();
        loop {
            let mut request = self
                .client
                .get(&url)
                .query(&[
                    (
                        "fields",
                        "nextPageToken,permissions(id,type,role,emailAddress,deleted)",
                    ),
                    ("pageSize", "100"),
                    ("supportsAllDrives", "true"),
                ])
                .bearer_auth(token);
            if let DrivePageRequest::Continuation(page) = &page_token {
                request = request.query(&[("pageToken", page.as_str())]);
            }
            let parsed: DrivePermissionListResponse =
                DriveRequest::PermissionList.json(request).await?;

            permissions.extend(parsed.permissions.into_rows());
            page_token = match DrivePageRequest::after(parsed.next_page_token) {
                PageAfter::Next(next) => next,
                PageAfter::Done => break,
            };
        }
        Ok(permissions)
    }

    pub(crate) async fn delete_folder_permission(
        &self,
        folder_id: &str,
        permission_id: &str,
    ) -> Result<(), NookError> {
        let token = self.as_str();
        let folder_id = nook_core::GoogleDriveFolderId::parse(folder_id)?;
        let permission_id = permission_id.trim();
        if permission_id.is_empty() {
            return Err(
                DriveRequest::PermissionDelete.protocol(ProtocolViolation::InvalidPermission)
            );
        }
        let url = format!(
            "https://www.googleapis.com/drive/v3/files/{}/permissions/{}",
            urlencoding::encode(folder_id.as_str()),
            urlencoding::encode(permission_id)
        );
        DriveRequest::PermissionDelete
            .successful(
                self.client
                    .delete(&url)
                    .query(&[("supportsAllDrives", "true")])
                    .bearer_auth(token),
            )
            .await?;
        Ok(())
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
        assert_eq!(listed.files.into_rows().len(), 1);
        // The last page may omit both; files.list does not promise the array.
        let empty: DriveVaultFolderListResponse = serde_json::from_str("{}")?;
        assert_eq!(empty.next_page_token, PageCompletion::Complete);
        assert!(empty.files.into_rows().is_empty());
        let permissions: DrivePermissionListResponse = serde_json::from_str("{}")?;
        assert!(permissions.permissions.into_rows().is_empty());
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
    use nook_core::ProviderSecretText;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn shared_drive_input_guards_fail_before_network_access() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("ya29.test".to_owned())?;
        assert!(
            DriveStorageClient::new(&token)
                .share_folder_with_email(DriveStorageClientShareFolderWithEmail {
                    folder_id: "",
                    email: "joiner@example.test"
                })
                .await
                .is_err()
        );
        assert!(
            DriveStorageClient::new(&token)
                .share_folder_with_email(DriveStorageClientShareFolderWithEmail {
                    folder_id: "folder-1",
                    email: ""
                })
                .await
                .is_err()
        );
        Ok(())
    }
}
