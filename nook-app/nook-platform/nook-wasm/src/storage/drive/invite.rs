//! A single private, app-created invitation in My Drive. Never use a mounted
//! keyring folder here, because it can carry inherited sharing permissions.
use super::DriveStorageClient;
use super::wire::PageCompletion;
use crate::NookError;
use crate::storage::provider_request::{ProviderRequestExt, ResponseError};
use futures_util::TryStreamExt;
use nook_core::{AuthorizedAccountEmail, DriveRequest, ProtocolViolation};
use serde::{Deserialize, Serialize};
use std::fmt;

const NAME: &str = "nook-device-invite.txt";
const FIELDS: &str = "id,ownedByMe,shared,trashed";
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
#[cfg_attr(
    all(test, target_arch = "wasm32", feature = "browser-wasm-tests"),
    derive(Serialize)
)]
struct About {
    user: Account,
}

#[derive(Deserialize)]
#[cfg_attr(
    all(test, target_arch = "wasm32", feature = "browser-wasm-tests"),
    derive(Serialize)
)]
#[serde(rename_all = "camelCase")]
struct Account {
    email_address: String,
}

#[derive(Deserialize)]
#[cfg_attr(
    all(test, target_arch = "wasm32", feature = "browser-wasm-tests"),
    derive(Serialize)
)]
#[serde(rename_all = "camelCase")]
struct Listing {
    #[serde(default)]
    files: Vec<Candidate>,
    #[serde(skip_serializing)]
    next_page_token: PageCompletion,
    incomplete_search: bool,
}

#[derive(Deserialize)]
#[cfg_attr(
    all(test, target_arch = "wasm32", feature = "browser-wasm-tests"),
    derive(Serialize)
)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    id: String,
    owned_by_me: bool,
    shared: bool,
    trashed: bool,
}

pub(crate) enum InviteSlot {
    Vacant,
    Occupied(PrivateFile),
}

pub(crate) struct PrivateFile(String);

pub(crate) enum InviteCleanup {
    Complete,
    PreviousFileRetained(NookError),
}

impl fmt::Debug for InviteCleanup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Complete => f.write_str("Complete"),
            Self::PreviousFileRetained(error) => f
                .debug_tuple("PreviousFileRetained")
                .field(&nook_core::NookFailure::from(error))
                .finish(),
        }
    }
}

impl Candidate {
    fn private(self, operation: DriveRequest) -> Result<PrivateFile, NookError> {
        if !self.owned_by_me || self.shared || self.trashed {
            return Err(operation.protocol(ProtocolViolation::InvalidPermission));
        }
        if self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(operation.protocol(ProtocolViolation::InvalidTarget));
        }
        Ok(PrivateFile(self.id))
    }
}

impl TryFrom<Listing> for InviteSlot {
    type Error = NookError;

    fn try_from(mut listing: Listing) -> Result<Self, Self::Error> {
        if listing.incomplete_search
            || (listing.files.is_empty() && listing.next_page_token != PageCompletion::Complete)
        {
            return Err(DriveRequest::EventList.protocol(ProtocolViolation::IncompleteListing));
        }
        if listing.files.len() > 1 {
            return Err(DriveRequest::EventList.protocol(ProtocolViolation::AmbiguousNamespace));
        }
        match listing.files.pop() {
            None => Ok(InviteSlot::Vacant),
            Some(file) if file.trashed => Ok(InviteSlot::Vacant),
            Some(file) => Ok(InviteSlot::Occupied(file.private(DriveRequest::EventList)?)),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    name: &'static str,
    parents: [&'static str; 1],
    app_properties: Marker,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    nook_device_invite: &'static str,
}

#[derive(Serialize)]
struct Trash {
    trashed: bool,
}

impl DriveStorageClient<'_> {
    pub(crate) async fn invite_account(&self) -> Result<AuthorizedAccountEmail, NookError> {
        let about: About = DriveRequest::About
            .json(Self::fresh(
                self.client
                    .get("https://www.googleapis.com/drive/v3/about")
                    .query(&[("fields", "user(emailAddress)")])
                    .bearer_auth(self.as_str()),
            ))
            .await?;
        AuthorizedAccountEmail::try_from(about.user.email_address)
            .map_err(|source| DriveRequest::About.response_error(ResponseError::Account(source)))
    }

    pub(crate) async fn invite_slot(&self) -> Result<InviteSlot, NookError> {
        let query = format!(
            "'root' in parents and 'me' in owners and name = '{NAME}' and appProperties has {{ key='nookDeviceInvite' and value='1' }}"
        );
        let fields = format!("incompleteSearch,nextPageToken,files({FIELDS})");
        let listing: Listing = DriveRequest::EventList
            .json(Self::fresh(
                self.client
                    .get("https://www.googleapis.com/drive/v3/files")
                    .query(&[
                        ("q", query.as_str()),
                        ("fields", fields.as_str()),
                        ("spaces", "drive"),
                        ("orderBy", "createdTime desc"),
                        ("pageSize", "1"),
                    ])
                    .bearer_auth(self.as_str()),
            ))
            .await?;
        listing.try_into()
    }

    pub(crate) async fn publish_invite(
        &self,
        slot: InviteSlot,
        code: &str,
    ) -> Result<InviteCleanup, NookError> {
        let op = DriveRequest::EventCreate;
        if code.len() > MAX_BYTES {
            return Err(op.protocol(ProtocolViolation::TransferBudgetExceeded));
        }
        let metadata = serde_json::to_string(&Metadata {
            name: NAME,
            parents: ["root"],
            app_properties: Marker {
                nook_device_invite: "1",
            },
        })
        .map_err(|source| op.response_error(ResponseError::Invitation(source)))?;
        let body = format!(
            "--nook_invite\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--nook_invite\r\nContent-Type: text/plain\r\n\r\n{code}\r\n--nook_invite--"
        );
        let request = self
            .client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
            .header("Content-Type", "multipart/related; boundary=nook_invite")
            .body(body);
        let created: Candidate = op
            .json(
                request
                    .query(&[("fields", FIELDS)])
                    .bearer_auth(self.as_str()),
            )
            .await?;
        created.private(op)?;
        // Never reuse an ID: an earlier recipient may still be cleaning up.
        // The new invitation is already published. Never lose its only
        // passphrase because cleanup of an older invitation failed.
        if let InviteSlot::Occupied(previous) = slot
            && let Err(error) = previous.trash(self).await
        {
            return Ok(InviteCleanup::PreviousFileRetained(error));
        }
        Ok(InviteCleanup::Complete)
    }
}

impl PrivateFile {
    pub(crate) async fn read(&self, drive: &DriveStorageClient<'_>) -> Result<String, NookError> {
        let op = DriveRequest::EventRead;
        let response = op
            .successful(DriveStorageClient::fresh(
                drive
                    .client
                    .get(format!(
                        "https://www.googleapis.com/drive/v3/files/{}?alt=media",
                        self.0
                    ))
                    .bearer_auth(drive.as_str()),
            ))
            .await?;
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream
            .try_next()
            .await
            .map_err(|error| op.response_error(error))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_BYTES {
                return Err(op.protocol(ProtocolViolation::TransferBudgetExceeded));
            }
            bytes.extend_from_slice(&chunk);
        }
        String::from_utf8(bytes).map_err(|error| op.response_error(error.utf8_error()))
    }

    pub(crate) async fn trash_matching(
        self,
        drive: &DriveStorageClient<'_>,
        code: &str,
    ) -> Result<(), NookError> {
        if self.read(drive).await? == code {
            self.trash(drive).await?;
        }
        Ok(())
    }

    async fn trash(self, drive: &DriveStorageClient<'_>) -> Result<(), NookError> {
        DriveRequest::NamespaceDelete
            .successful(
                drive
                    .client
                    .patch(format!(
                        "https://www.googleapis.com/drive/v3/files/{}",
                        self.0
                    ))
                    .bearer_auth(drive.as_str())
                    .json(&Trash { trashed: true }),
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Candidate {
        fn owner_file() -> Self {
            Self {
                id: "private_1".to_owned(),
                owned_by_me: true,
                shared: false,
                trashed: false,
            }
        }
    }

    #[test]
    fn only_a_private_owner_file_can_be_read_or_removed() {
        for invalid in [
            Candidate {
                shared: true,
                ..Candidate::owner_file()
            },
            Candidate {
                owned_by_me: false,
                ..Candidate::owner_file()
            },
            Candidate {
                id: "../outside".to_owned(),
                ..Candidate::owner_file()
            },
        ] {
            assert!(
                InviteSlot::try_from(Listing {
                    files: vec![invalid],
                    next_page_token: PageCompletion::Complete,
                    incomplete_search: false
                })
                .is_err()
            );
        }
        assert!(
            InviteSlot::try_from(Listing {
                files: vec![],
                next_page_token: PageCompletion::Complete,
                incomplete_search: true
            })
            .is_err()
        );
        assert!(
            InviteSlot::try_from(Listing {
                files: vec![Candidate::owner_file(), Candidate::owner_file()],
                next_page_token: PageCompletion::Complete,
                incomplete_search: false
            })
            .is_err()
        );
    }

    #[test]
    fn an_empty_intermediate_page_cannot_prove_absence() {
        assert!(
            InviteSlot::try_from(Listing {
                files: vec![],
                next_page_token: PageCompletion::Continue("next".to_owned()),
                incomplete_search: false,
            })
            .is_err()
        );
    }

    #[test]
    fn no_file_or_a_trashed_latest_file_stops_discovery() {
        for files in [
            vec![],
            vec![Candidate {
                trashed: true,
                ..Candidate::owner_file()
            }],
        ] {
            assert!(matches!(
                InviteSlot::try_from(Listing {
                    files,
                    next_page_token: PageCompletion::Complete,
                    incomplete_search: false
                }),
                Ok(InviteSlot::Vacant)
            ));
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    mod browser {
        use super::*;
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::test_fixtures::WasmFixture;
        use nook_core::ProviderSecretText;
        use wasm_bindgen_test::wasm_bindgen_test;

        #[wasm_bindgen_test]
        async fn abandoning_a_prepared_invitation_never_replaces_the_previous_file()
        -> anyhow::Result<()> {
            use crate::{
                NookEnrollmentIssueInput, NookEnrollmentProvider, NookVaultManager, TypedInput,
                TypedOutput,
            };
            use nook_core::StorageConnection;
            let mut manager = NookVaultManager::new();
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            WasmFixture::js(manager.protect_passkey_fixture().await)?;
            WasmFixture::js(
                manager
                    .connect_fresh(&StorageConnection::Local.encode()?)
                    .await,
            )?;
            let _created = WasmFixture::js(manager.ensure_keyring_control_log().await)?;
            WasmFixture::js(manager.reconcile_open_vault_with_keyring_log().await)?;
            let owner = "owner@example.test";
            let about = About {
                user: Account {
                    email_address: owner.to_owned(),
                },
            };
            let stub = FetchStub::install(vec![FetchRoute::ok(
                "GET",
                "/about?fields=user",
                &serde_json::to_string(&about)?,
            )])?;
            let providers = nook_core::AuthProvidersSnapshot {
                providers: vec![],
                active_vault_store_id: nook_core::ActiveVaultScope::Unselected,
            }
            .encode()?;
            let snapshot =
                WasmFixture::js(manager.keyring_control_snapshot(&providers).await)?.decode()?;
            let input = WasmFixture::js(NookEnrollmentIssueInput::for_keyring(
                vec![NookEnrollmentProvider::shared_provider_grant(
                    owner.to_owned(),
                    "private-folder".to_owned(),
                )],
                snapshot.keyring_id,
                "Work".to_owned(),
                "entry-1".to_owned(),
                "2026-10-13T00:00:00Z".to_owned(),
            ))?;
            let prepared = WasmFixture::js(
                manager
                    .issue_drive_invite(&input, "fixture".to_owned())
                    .await,
            )?;
            drop(prepared);
            assert_eq!(stub.calls().len(), 1);
            WasmFixture::js(manager.delete_local_browser_data().await)?;
            Ok(())
        }

        #[wasm_bindgen_test]
        async fn publish_creates_a_new_id_before_retiring_the_old_one() -> anyhow::Result<()> {
            let about = About {
                user: Account {
                    email_address: "owner@example.test".to_owned(),
                },
            };
            let listing = Listing {
                files: vec![Candidate::owner_file()],
                next_page_token: PageCompletion::Complete,
                incomplete_search: false,
            };
            let new = Candidate {
                id: "private_2".to_owned(),
                ..Candidate::owner_file()
            };
            let stub = FetchStub::install(vec![
                FetchRoute::ok("GET", "/about?fields=user", &serde_json::to_string(&about)?),
                FetchRoute::ok("GET", "/files?q=", &serde_json::to_string(&listing)?),
                FetchRoute::ok(
                    "POST",
                    "/upload/drive/v3/files?uploadType=multipart",
                    &serde_json::to_string(&new)?,
                ),
                FetchRoute::ok("PATCH", "/files/private_1", ""),
            ])?;
            let token = ProviderSecretText::try_from("fixture".to_owned())?;
            let drive = DriveStorageClient::new(&token);
            assert!(drive.invite_account().await?.matches("owner@example.test"));
            drive
                .publish_invite(drive.invite_slot().await?, "sealed-code")
                .await?;
            let calls = stub.calls();
            let [_, list, upload, trash] = calls.as_slice() else {
                anyhow::bail!("expected account, list, create and trash requests")
            };
            assert!(list.contains("nookDeviceInvite"));
            assert!(list.contains("pageSize=1"));
            assert!(list.contains("nextPageToken"));
            assert!(list.contains("%27root%27+in+parents"));
            assert!(list.contains("%27me%27+in+owners"));
            assert!(list.contains("orderBy=createdTime+desc"));
            assert!(upload.starts_with("POST "));
            assert!(trash.ends_with("/private_1"));
            assert!(!calls.join(" ").contains("sealed-code"));
            Ok(())
        }

        #[wasm_bindgen_test]
        async fn a_failed_retirement_still_reports_successful_publication() -> anyhow::Result<()> {
            let new = Candidate {
                id: "private_2".to_owned(),
                ..Candidate::owner_file()
            };
            let stub = FetchStub::install(vec![
                FetchRoute::ok(
                    "POST",
                    "/upload/drive/v3/files?uploadType=multipart",
                    &serde_json::to_string(&new)?,
                ),
                FetchRoute::failing("PATCH", "/files/private_1", 403),
            ])?;
            let token = ProviderSecretText::try_from("fixture".to_owned())?;
            let drive = DriveStorageClient::new(&token);
            let previous = Candidate::owner_file().private(DriveRequest::EventList)?;
            let cleanup = drive
                .publish_invite(InviteSlot::Occupied(previous), "sealed-code")
                .await?;
            let InviteCleanup::PreviousFileRetained(cause) = cleanup else {
                anyhow::bail!("failed retirement was not reported")
            };
            assert_eq!(
                nook_core::NookFailure::from(&cause),
                nook_core::NookFailure::Provider(nook_core::ProviderFailure {
                    request: DriveRequest::NamespaceDelete.into(),
                    cause: nook_core::ProviderFailureCause::Answered(
                        reqwest::StatusCode::FORBIDDEN.into()
                    ),
                })
            );
            assert_eq!(stub.calls().len(), 2);
            Ok(())
        }

        #[wasm_bindgen_test]
        async fn a_failed_upload_never_retires_the_existing_invite() -> anyhow::Result<()> {
            let stub = FetchStub::install(vec![FetchRoute::failing(
                "POST",
                "/upload/drive/v3/files",
                403,
            )])?;
            let token = ProviderSecretText::try_from("fixture".to_owned())?;
            let drive = DriveStorageClient::new(&token);
            let previous = Candidate::owner_file().private(DriveRequest::EventList)?;
            assert!(
                drive
                    .publish_invite(InviteSlot::Occupied(previous), "sealed-code")
                    .await
                    .is_err()
            );
            assert_eq!(stub.calls().len(), 1);
            Ok(())
        }

        #[wasm_bindgen_test]
        async fn listing_failure_and_oversized_media_stop_without_retry() -> anyhow::Result<()> {
            let stub = FetchStub::install(vec![
                FetchRoute::failing("GET", "/files?q=", 401),
                FetchRoute::ok(
                    "GET",
                    "/files/private_1?alt=media",
                    &"a".repeat(MAX_BYTES + 1),
                ),
            ])?;
            let token = ProviderSecretText::try_from("fixture".to_owned())?;
            let drive = DriveStorageClient::new(&token);
            assert!(drive.invite_slot().await.is_err());
            let file = Candidate::owner_file().private(DriveRequest::EventList)?;
            assert!(file.read(&drive).await.is_err());
            assert_eq!(stub.calls().len(), 2);
            Ok(())
        }

        #[wasm_bindgen_test]
        async fn cleanup_only_trashes_the_matching_ciphertext() -> anyhow::Result<()> {
            let stub = FetchStub::install(vec![
                FetchRoute::ok("GET", "/files/private_1?alt=media", "newer"),
                FetchRoute::ok("GET", "/files/private_1?alt=media", "newer"),
                FetchRoute::ok("PATCH", "/files/private_1", ""),
            ])?;
            let token = ProviderSecretText::try_from("fixture".to_owned())?;
            let drive = DriveStorageClient::new(&token);
            Candidate::owner_file()
                .private(DriveRequest::EventList)?
                .trash_matching(&drive, "older")
                .await?;
            assert_eq!(stub.calls().len(), 1);
            Candidate::owner_file()
                .private(DriveRequest::EventList)?
                .trash_matching(&drive, "newer")
                .await?;
            assert_eq!(stub.calls().len(), 3);
            Ok(())
        }
    }
}
