//! Google Drive folders that mirror the provider layout: under the root, one
//! folder per keyring, holding its control log in `log` and each vault it
//! filed in a folder named by the store id.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::DriveStorageClient;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::ProviderSecretText;
use nook_core::{AnswerDefect, DriveRequest, ProtocolViolation};
use nook_core::{
    DriveEventParent, EventLogFolder, EventLogNamespaceKind, ExactKeyringSegment,
    KeyringSegmentError, PlacedNamespace, StoreSegmentError,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use super::drive::wire::{
    CreatedTime, DriveCreatedFolder, DrivePageRequest, PageAfter, PageCompletion,
};
use super::omittable_list::OmittableList;
use crate::NookError;

use nook_core::DRIVE_FOLDER_MIME_TYPE;

/// One page of a namespace-folder listing.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NamespaceFolderList {
    #[serde(default)]
    incomplete_search: bool,
    files: OmittableList<NamespaceFolder>,
    next_page_token: PageCompletion,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NamespaceFolder {
    id: String,
    name: String,
    mime_type: nook_core::DriveMimeType,
    created_time: CreatedTime,
}

/// Whether a parent holds the one folder of a name.
enum DriveFolderLookup {
    Found(DriveEventParent),
    Absent,
}

/// Only the two-level Drive lookup or the full hierarchy listing can bind
/// a folder ID to both its provider root and its filing keyring.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ResolvedDriveFolder {
    root: DriveEventParent,
    placed: PlacedNamespace,
    folder: DriveEventParent,
}

impl ResolvedDriveFolder {
    pub(super) fn root(&self) -> &DriveEventParent {
        &self.root
    }

    pub(crate) fn placement(&self) -> &PlacedNamespace {
        &self.placed
    }

    pub(crate) fn event_parent(&self) -> &DriveEventParent {
        &self.folder
    }
}

#[cfg(test)]
pub(super) struct DriveFolderFixture<'a> {
    pub(super) root: &'a DriveEventParent,
    pub(super) placed: &'a PlacedNamespace,
    pub(super) folder: &'a str,
}

#[cfg(test)]
impl From<DriveFolderFixture<'_>> for ResolvedDriveFolder {
    fn from(fixture: DriveFolderFixture<'_>) -> Self {
        Self {
            root: fixture.root.clone(),
            placed: fixture.placed.clone(),
            folder: DriveEventParent::shared_folder_id(fixture.folder),
        }
    }
}

/// One namespace folder listed under a provider's root.
pub(crate) struct ListedNamespaceFolder {
    pub(crate) target: ResolvedDriveFolder,
    pub(crate) created: CreatedTime,
}

struct KeyringFolders<'a> {
    root: &'a DriveEventParent,
    keyring: ExactKeyringSegment,
    kind: EventLogNamespaceKind,
}

impl KeyringFolders<'_> {
    fn namespaces(
        self,
        folders: Vec<NamespaceFolder>,
    ) -> Result<Vec<ListedNamespaceFolder>, NookError> {
        let mut names = BTreeSet::new();
        let mut listed = Vec::new();
        for folder in folders {
            let child = match EventLogFolder::try_from(folder.name.as_str()) {
                Ok(child) => child,
                Err(StoreSegmentError::Invalid(_) | StoreSegmentError::Noncanonical) => continue,
            };
            let placed = self.keyring.clone().place(child);
            let folder_id = folder.id.trim();
            match EventLogNamespaceKind::from(placed.location()) {
                kind if kind != self.kind => continue,
                _ if folder_id.is_empty() || !names.insert(placed.clone()) => {
                    return Err(DriveRequest::NamespaceLookup
                        .protocol(ProtocolViolation::AmbiguousNamespace));
                }
                EventLogNamespaceKind::Vault | EventLogNamespaceKind::Keyring => {}
            }
            listed.push(ListedNamespaceFolder {
                target: ResolvedDriveFolder {
                    root: self.root.clone(),
                    placed,
                    folder: DriveEventParent {
                        folder_id: folder_id.to_owned(),
                    },
                },
                created: folder.created_time,
            });
        }
        Ok(listed)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NamespaceFolderMetadata<'a> {
    name: &'a str,
    mime_type: nook_core::DriveMimeType,
    parents: [&'a str; 1],
}

/// Which folders one lookup lists: every child folder of `parent`, or only
/// the one with this name.
enum FolderQuery<'a> {
    Children,
    Named(&'a str),
}

/// Named values required by `DriveNamespace::folders`.
struct FolderLookup<'a> {
    token: &'a ProviderSecretText,
    parent: &'a DriveEventParent,
    query: FolderQuery<'a>,
}

/// Resolve the Drive folder that holds one placed namespace's events.
pub(crate) struct DriveNamespace<'a> {
    pub(crate) token: &'a ProviderSecretText,
    /// The provider's root folder.
    pub(crate) parent: &'a DriveEventParent,
    pub(crate) placed: &'a PlacedNamespace,
}

impl DriveNamespace<'_> {
    fn escape(value: &str) -> String {
        value.replace('\\', "\\\\").replace('\'', "\\'")
    }

    fn query(parent: &DriveEventParent, query: &FolderQuery<'_>) -> String {
        let escaped_parent = Self::escape(&parent.folder_id);
        let scope = format!(
            "mimeType = '{DRIVE_FOLDER_MIME_TYPE}' and '{escaped_parent}' in parents and trashed = false"
        );
        match query {
            FolderQuery::Children => scope,
            FolderQuery::Named(name) => format!("name = '{}' and {scope}", Self::escape(name)),
        }
    }

    fn select(folders: &[NamespaceFolder]) -> Result<DriveFolderLookup, NookError> {
        match folders {
            [] => Ok(DriveFolderLookup::Absent),
            [folder] if !folder.id.trim().is_empty() => {
                Ok(DriveFolderLookup::Found(DriveEventParent {
                    folder_id: folder.id.trim().to_owned(),
                }))
            }
            [_] => Err(DriveRequest::NamespaceLookup.malformed(AnswerDefect::UnexpectedShape)),
            _ => Err(DriveRequest::NamespaceLookup.protocol(ProtocolViolation::AmbiguousNamespace)),
        }
    }

    /// The child folders of one parent, across pages.
    async fn folders(lookup: FolderLookup<'_>) -> Result<Vec<NamespaceFolder>, NookError> {
        let FolderLookup {
            token,
            parent,
            query,
        } = lookup;
        let client = Client::new();
        let q = Self::query(parent, &query);
        let mut page_token = DrivePageRequest::FirstPage;
        let mut folders = Vec::new();
        let mut seen = BTreeSet::new();
        loop {
            let mut request =
                DriveStorageClient::fresh(client.get("https://www.googleapis.com/drive/v3/files"))
                    .bearer_auth(token.expose())
                    .query(&[
                        ("q", q.as_str()),
                        (
                            "fields",
                            "nextPageToken,incompleteSearch,files(id,name,mimeType,createdTime)",
                        ),
                        ("pageSize", "1000"),
                    ]);
            if let DrivePageRequest::Continuation(page) = &page_token {
                request = request.query(&[("pageToken", page.as_str())]);
            }

            let NamespaceFolderList {
                incomplete_search,
                files,
                next_page_token,
            } = DriveRequest::NamespaceLookup.json(request).await?;
            if incomplete_search
                || matches!(&next_page_token, PageCompletion::Continue(token) if token.trim().is_empty() || !seen.insert(token.clone()))
            {
                return Err(
                    DriveRequest::NamespaceLookup.protocol(ProtocolViolation::IncompleteListing)
                );
            }
            for folder in files {
                if folder.mime_type == nook_core::DriveMimeType::Folder
                    && match query {
                        FolderQuery::Children => true,
                        FolderQuery::Named(name) => folder.name == name,
                    }
                {
                    folders.push(folder);
                }
            }
            page_token = match PageAfter::from(next_page_token) {
                PageAfter::Next(next) => next,
                PageAfter::Done => return Ok(folders),
            };
        }
    }

    async fn create(&self, parent: &DriveEventParent, name: &str) -> Result<String, NookError> {
        let created: DriveCreatedFolder = DriveRequest::NamespaceCreate
            .json(
                Client::new()
                    .post("https://www.googleapis.com/drive/v3/files")
                    .bearer_auth(self.token.expose())
                    .header("User-Agent", "nook-wasm")
                    .json(&NamespaceFolderMetadata {
                        name,
                        mime_type: nook_core::DriveMimeType::Folder,
                        parents: [&parent.folder_id],
                    }),
            )
            .await?;
        if created.id.trim().is_empty() || created.name != name {
            return Err(DriveRequest::NamespaceCreate.malformed(AnswerDefect::UnexpectedShape));
        }
        Ok(created.id.trim().to_owned())
    }

    /// The one folder named `name` in `parent`; a duplicate fails closed.
    async fn existing(
        &self,
        parent: &DriveEventParent,
        name: &str,
    ) -> Result<DriveFolderLookup, NookError> {
        let folders = Self::folders(FolderLookup {
            token: self.token,
            parent,
            query: FolderQuery::Named(name),
        })
        .await?;
        Self::select(&folders)
    }

    /// The one folder named `name` in `parent`, created when missing.
    async fn ensure(
        &self,
        parent: &DriveEventParent,
        name: &str,
    ) -> Result<DriveEventParent, NookError> {
        if let DriveFolderLookup::Found(folder) = self.existing(parent, name).await? {
            return Ok(folder);
        }
        let created = self.create(parent, name).await?;
        // A second lookup catches a concurrent creation before any write picks
        // one of two ambiguous parents.
        Ok(match self.existing(parent, name).await? {
            DriveFolderLookup::Found(folder) => folder,
            DriveFolderLookup::Absent => DriveEventParent { folder_id: created },
        })
    }

    /// Every namespace of one kind under the root, each with its folder and
    /// the time Drive created it.
    pub(crate) async fn list_folders(
        token: &ProviderSecretText,
        root: &DriveEventParent,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<ListedNamespaceFolder>, NookError> {
        let keyrings = Self::folders(FolderLookup {
            token,
            parent: root,
            query: FolderQuery::Children,
        })
        .await?;
        let mut listed = Vec::new();
        let mut keyring_names = BTreeSet::new();
        for keyring in keyrings {
            // Only a folder named exactly by a keyring id is a keyring's.
            let folder_id = keyring.id.trim();
            let segment = match ExactKeyringSegment::try_from(keyring.name.as_str()) {
                Ok(segment) if !folder_id.is_empty() && keyring_names.insert(segment.clone()) => {
                    segment
                }
                Ok(_) => {
                    return Err(DriveRequest::NamespaceLookup
                        .protocol(ProtocolViolation::AmbiguousNamespace));
                }
                Err(KeyringSegmentError::Invalid(_) | KeyringSegmentError::Noncanonical) => {
                    continue;
                }
            };
            let keyring_folder = DriveEventParent {
                folder_id: folder_id.to_owned(),
            };
            let folders = Self::folders(FolderLookup {
                token,
                parent: &keyring_folder,
                query: FolderQuery::Children,
            })
            .await?;
            listed.extend(
                KeyringFolders {
                    root,
                    keyring: segment,
                    kind,
                }
                .namespaces(folders)?,
            );
        }
        listed.sort_by(|left, right| left.target.placed.cmp(&right.target.placed));
        Ok(listed)
    }

    /// Every namespace of one kind under the root.
    pub(crate) async fn list_placed(
        token: &ProviderSecretText,
        root: &DriveEventParent,
        kind: EventLogNamespaceKind,
    ) -> Result<Vec<PlacedNamespace>, NookError> {
        Ok(Self::list_folders(token, root, kind)
            .await?
            .into_iter()
            .map(|folder| folder.target.placed)
            .collect())
    }

    /// Resolve or create the namespace's folder inside its keyring's folder;
    /// a duplicate at either level fails closed.
    pub(crate) async fn resolve(&self) -> Result<ResolvedDriveFolder, NookError> {
        let keyring_folder = self
            .ensure(self.parent, self.placed.keyring().as_str())
            .await?;
        let folder = self
            .ensure(&keyring_folder, self.placed.folder_name())
            .await?;
        Ok(ResolvedDriveFolder {
            root: self.parent.clone(),
            placed: self.placed.clone(),
            folder,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn namespace_folders_stay_inside_their_parent_scope() -> anyhow::Result<()> {
        let shared = DriveEventParent::shared_folder_id("shared-root");
        assert_eq!(
            DriveEventParent {
                folder_id: "child".to_owned()
            },
            DriveEventParent::shared_folder_id("child")
        );
        assert_eq!(
            DriveNamespace::query(&shared, &FolderQuery::Named("nook-o'neil")),
            "name = 'nook-o\\'neil' and mimeType = 'application/vnd.google-apps.folder' and 'shared-root' in parents and trashed = false"
        );
        assert_eq!(
            DriveNamespace::query(&shared, &FolderQuery::Children),
            "mimeType = 'application/vnd.google-apps.folder' and 'shared-root' in parents and trashed = false"
        );
        assert!(matches!(
            DriveNamespace::select(&[]),
            Ok(DriveFolderLookup::Absent)
        ));
        let folder: NamespaceFolder = serde_json::from_value(serde_json::json!({
            "id": "f",
            "name": "n",
            "mimeType": DRIVE_FOLDER_MIME_TYPE,
            "createdTime": "2026-11-01T12:00:00Z",
        }))?;
        let duplicate: NamespaceFolder = serde_json::from_value(serde_json::json!({
            "id": "g",
            "name": "n",
            "mimeType": DRIVE_FOLDER_MIME_TYPE,
            "createdTime": "2026-11-01T12:00:00Z",
        }))?;
        assert!(DriveNamespace::select(&[folder, duplicate]).is_err());
        // Missing files are allowed, but incomplete rows make placement ambiguous.
        assert!(serde_json::from_str::<NamespaceFolderList>(r#"{"files":[{"id":"x"}]}"#).is_err());
        assert!(serde_json::from_str::<NamespaceFolderList>("{}").is_ok());
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::drive_events::DriveEventStore;
    use crate::storage::event_store::EventStore;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::storage::remote_event::RemoteEventRead;
    use nook_core::StoreId;
    use nook_core::{EventId, KeyringId};
    use std::str;
    use wasm_bindgen_test::wasm_bindgen_test;

    const FILES: &str = "drive/v3/files";
    const LIST: &str = "drive/v3/files?";
    const KEYRING: &str = "idn_abcdefghijk";
    const STORE: &str = "store_abcdefghijk";

    fn placed() -> anyhow::Result<PlacedNamespace> {
        Ok(PlacedNamespace::vault(
            KeyringId::parse(KEYRING)?,
            StoreId::parse(STORE)?,
        ))
    }

    /// A folder row as Drive answers the listing's requested fields.
    fn folder(id: &str, name: &str) -> String {
        format!(
            r#"{{"id":"{id}","name":"{name}","mimeType":"{DRIVE_FOLDER_MIME_TYPE}","createdTime":"2026-11-01T12:00:00Z"}}"#
        )
    }

    fn listing(folders: &[String]) -> String {
        format!(r#"{{"files":[{}]}}"#, folders.join(","))
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn resolve_reuses_the_keyring_and_vault_folders_across_pages() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let placed = placed()?;
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[folder("keyring", KEYRING)])),
            FetchRoute::ok("GET", LIST, r#"{"files":[],"nextPageToken":"page-2"}"#),
            FetchRoute::ok("GET", LIST, &listing(&[folder("existing", STORE)])),
        ])?;
        let resolved = DriveNamespace {
            token: &token,
            parent: &DriveEventParent::shared_folder_id("root-folder"),
            placed: &placed,
        }
        .resolve()
        .await?;
        assert_eq!(
            resolved.root,
            DriveEventParent::shared_folder_id("root-folder")
        );
        assert_eq!(resolved.placed, placed);
        assert_eq!(
            resolved.folder,
            DriveEventParent::shared_folder_id("existing")
        );
        let calls = stub.calls();
        let [root, keyring, continuation] = calls.as_slice() else {
            anyhow::bail!("expected three namespace lookups")
        };
        assert!(root.contains("root-folder"));
        assert!(keyring.contains("keyring"));
        assert!(continuation.contains("pageToken=page-2"));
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
    async fn resolve_creates_missing_folders_and_rechecks_them() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let placed = placed()?;
        let root = DriveEventParent::shared_folder_id("root-folder");
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[])),
            FetchRoute::ok("POST", FILES, &folder("keyring", KEYRING)),
            FetchRoute::ok("GET", LIST, &listing(&[folder("keyring", KEYRING)])),
            FetchRoute::ok("GET", LIST, &listing(&[])),
            FetchRoute::ok("POST", FILES, &folder("created", STORE)),
            FetchRoute::ok("GET", LIST, &listing(&[])),
        ])?;
        let resolved = DriveNamespace {
            token: &token,
            parent: &root,
            placed: &placed,
        }
        .resolve()
        .await?;
        assert_eq!(resolved.root, root);
        assert_eq!(resolved.placed, placed);
        assert_eq!(
            resolved.folder,
            DriveEventParent::shared_folder_id("created")
        );
        assert_eq!(stub.calls().len(), 6);

        drop(stub);
        let _stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[folder("keyring", KEYRING)])),
            FetchRoute::ok("GET", LIST, &listing(&[])),
            FetchRoute::ok("POST", FILES, &folder("created", "another-name")),
        ])?;
        assert!(
            DriveNamespace {
                token: &token,
                parent: &root,
                placed: &placed,
            }
            .resolve()
            .await
            .is_err()
        );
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
    async fn duplicate_or_failed_lookups_fail_closed() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let placed = placed()?;
        let namespace = DriveNamespace {
            token: &token,
            parent: &DriveEventParent::shared_folder_id("root-folder"),
            placed: &placed,
        };
        let stub = FetchStub::install(vec![FetchRoute::ok(
            "GET",
            LIST,
            &listing(&[folder("one", KEYRING), folder("two", KEYRING)]),
        )])?;
        assert!(namespace.resolve().await.is_err());
        drop(stub);
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[folder("keyring", KEYRING)])),
            FetchRoute::ok(
                "GET",
                LIST,
                &listing(&[folder("one", STORE), folder("two", STORE)]),
            ),
        ])?;
        assert!(namespace.resolve().await.is_err());
        drop(stub);
        for invalid in [
            r#"{"incompleteSearch":true,"files":[]}"#,
            r#"{"files":[{"id":"missing-namespace-name"}]}"#,
        ] {
            let stub = FetchStub::install(vec![FetchRoute::ok("GET", LIST, invalid)])?;
            assert!(namespace.resolve().await.is_err());
            assert_eq!(stub.calls().len(), 1);
        }
        let stub = FetchStub::install(vec![FetchRoute::failing("GET", LIST, 403)])?;
        assert!(namespace.resolve().await.is_err());
        drop(stub);
        let _stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[])),
            FetchRoute::failing("POST", FILES, 500),
        ])?;
        assert!(namespace.resolve().await.is_err());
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
    async fn listing_walks_each_keyring_folder() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let routes = || {
            vec![
                FetchRoute::ok(
                    "GET",
                    LIST,
                    &listing(&[
                        folder("ia", "idn_aaaaaaaaaaa"),
                        folder("ib", "idn_bbbbbbbbbbb"),
                        folder("notes", "notes"),
                    ]),
                ),
                FetchRoute::ok(
                    "GET",
                    LIST,
                    &listing(&[folder("va", "store_aaaaaaaaaaa"), folder("la", "log")]),
                ),
                FetchRoute::ok(
                    "GET",
                    LIST,
                    &listing(&[
                        folder("vb", "store_bbbbbbbbbbb"),
                        folder("junk", "not-a-store"),
                    ]),
                ),
            ]
        };
        let root = DriveEventParent::shared_folder_id("root-folder");
        let first = KeyringId::parse("idn_aaaaaaaaaaa")?;
        let second = KeyringId::parse("idn_bbbbbbbbbbb")?;

        let stub = FetchStub::install(routes())?;
        let vaults =
            DriveNamespace::list_placed(&token, &root, EventLogNamespaceKind::Vault).await?;
        assert_eq!(
            vaults,
            [
                PlacedNamespace::vault(first.clone(), StoreId::parse("store_aaaaaaaaaaa")?),
                PlacedNamespace::vault(second, StoreId::parse("store_bbbbbbbbbbb")?),
            ]
        );
        // A folder that names no keyring is never opened.
        assert_eq!(stub.calls().len(), 3);
        drop(stub);

        let stub = FetchStub::install(routes())?;
        assert_eq!(
            DriveNamespace::list_placed(&token, &root, EventLogNamespaceKind::Keyring).await?,
            [PlacedNamespace::from(first)]
        );
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", LIST, 401)])?;
        assert!(
            DriveNamespace::list_placed(&token, &root, EventLogNamespaceKind::Vault)
                .await
                .is_err()
        );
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
    async fn deleting_a_namespace_removes_its_folder() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let placed = placed()?;
        // The store's parent is the namespace folder itself.
        let store = DriveEventStore {
            token: &token,
            target: DriveFolderFixture {
                root: &DriveEventParent::shared_folder_id("root-folder"),
                placed: &placed,
                folder: "doomed",
            }
            .into(),
        };
        let stub = FetchStub::install(vec![FetchRoute::ok("DELETE", "drive/v3/files/doomed", "")])?;
        store.delete_events().await?;
        assert_eq!(stub.calls().len(), 1);
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing(
            "DELETE",
            "drive/v3/files/doomed",
            500,
        )])?;
        assert!(store.delete_events().await.is_err());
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
    async fn an_event_with_no_file_reads_as_unavailable() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let placed = placed()?;
        let store = DriveEventStore {
            token: &token,
            target: DriveFolderFixture {
                root: &DriveEventParent::shared_folder_id("root-folder"),
                placed: &placed,
                folder: "vault",
            }
            .into(),
        };
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let _stub = FetchStub::install(vec![FetchRoute::ok("GET", LIST, r#"{"files":[]}"#)])?;
        assert_eq!(store.read(&event_id).await?, RemoteEventRead::Unavailable);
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
    async fn an_attested_event_reads_its_signed_bytes_by_file_id() -> anyhow::Result<()> {
        let token = ProviderSecretText::try_from("drive-token".to_owned())?;
        let fixture = EventFixture::new()?;
        let placed = PlacedNamespace::vault(
            KeyringId::parse(KEYRING)?,
            StoreId::parse("store_testtoken11")?,
        );
        let store = DriveEventStore {
            token: &token,
            target: DriveFolderFixture {
                root: &DriveEventParent::shared_folder_id("root-folder"),
                placed: &placed,
                folder: "vault",
            }
            .into(),
        };
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Metadata<'a> {
            id: &'static str,
            name: String,
            created_time: &'static str,
            app_properties: Properties<'a>,
        }
        #[derive(Serialize)]
        struct Properties<'a> {
            event_id: &'a EventId,
        }
        let metadata = Metadata {
            id: "event-file",
            name: format!("{}.yaml", fixture.event_id.encoded_digest()),
            created_time: "2026-01-01T00:00:00Z",
            app_properties: Properties {
                event_id: &fixture.event_id,
            },
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", LIST, &listing(&[serde_json::to_string(&metadata)?])),
            FetchRoute::ok(
                "GET",
                "files/event-file?alt=media",
                str::from_utf8(&fixture.bytes)?,
            ),
        ])?;
        assert_eq!(
            store.read(&fixture.event_id).await?,
            RemoteEventRead::Retrieved(fixture.bytes.into())
        );
        assert!(stub.calls().iter().all(|call| call.starts_with("GET")));
        Ok(())
    }
}
