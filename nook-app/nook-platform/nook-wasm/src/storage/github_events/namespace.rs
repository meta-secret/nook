//! Deleting one event-log namespace (a vault deleted everywhere) from a
//! GitHub repository in a single commit. A branch that moved in between
//! fails the ref update instead of being overwritten.

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{GitHubRequest as Operation, ProtocolViolation};
use reqwest::{Method, RequestBuilder};

use serde::{Deserialize, Serialize};

use super::{EntryKind, FileMode, GitHubEventStore};
use crate::NookError;
use crate::storage::github::{GitHubRequest, GitHubStorageClient};

#[derive(Deserialize)]
struct RepoInfo {
    default_branch: String,
}

#[derive(Deserialize)]
struct ShaObject {
    sha: String,
}

#[derive(Deserialize)]
struct BranchRef {
    object: ShaObject,
}

#[derive(Deserialize)]
struct CommitInfo {
    tree: ShaObject,
}

#[derive(Deserialize)]
struct TreeItem {
    path: String,
    #[serde(rename = "type")]
    kind: EntryKind,
}

#[derive(Deserialize)]
struct TreeListing {
    tree: Vec<TreeItem>,
    truncated: bool,
}

/// A tree entry whose `sha` is null removes that path from the base tree.
#[derive(Serialize)]
struct PathRemoval<'a> {
    path: &'a str,
    mode: FileMode,
    #[serde(rename = "type")]
    kind: EntryKind,
    sha: RemovedBlob,
}

/// The blob of a removed path: always JSON `null`.
#[derive(Serialize)]
struct RemovedBlob;

#[derive(Serialize)]
struct TreeWrite<'a> {
    base_tree: &'a str,
    tree: Vec<PathRemoval<'a>>,
}

#[derive(Serialize)]
struct CommitWrite<'a> {
    message: &'a str,
    tree: &'a str,
    parents: [&'a str; 1],
}

#[derive(Serialize)]
struct RefMove<'a> {
    sha: &'a str,
    force: bool,
}

/// Named values required by `GitHubEventStore::github_api`.
struct GitHubCall<'a> {
    client: &'a GitHubStorageClient<'a>,
    method: Method,
    path: &'a str,
}

impl GitHubEventStore<'_> {
    fn github_api(&self, call: GitHubCall<'_>) -> RequestBuilder {
        let GitHubCall {
            client,
            method,
            path,
        } = call;
        client.call(GitHubRequest {
            method,
            url: &format!("https://api.github.com/repos/{}/{path}", self.repo),
        })
    }

    /// Paths under this namespace's root among the tree's blobs.
    fn namespace_paths<'a>(items: &'a [TreeItem], root: &str) -> Vec<&'a str> {
        let prefix = format!("{root}/");
        items
            .iter()
            .filter(|item| item.kind == EntryKind::Blob && item.path.starts_with(&prefix))
            .map(|item| item.path.as_str())
            .collect()
    }

    /// Delete every file of this namespace in one commit; nothing to do when
    /// the namespace holds none.
    pub(crate) async fn delete_github_namespace(&self) -> Result<(), NookError> {
        let client = GitHubStorageClient::new(self.token)?;
        let repo: RepoInfo = Operation::RepositoryCheck
            .json(self.github_api(GitHubCall {
                client: &client,
                method: Method::GET,
                path: "",
            }))
            .await?;
        let branch = urlencoding::encode(&repo.default_branch).into_owned();
        let head: BranchRef = Operation::ReferenceRead
            .json(self.github_api(GitHubCall {
                client: &client,
                method: Method::GET,
                path: &format!("git/ref/heads/{branch}"),
            }))
            .await?;
        let commit: CommitInfo = Operation::CommitRead
            .json(self.github_api(GitHubCall {
                client: &client,
                method: Method::GET,
                path: &format!("git/commits/{}", head.object.sha),
            }))
            .await?;
        let listing: TreeListing = Operation::TreeRead
            .json(self.github_api(GitHubCall {
                client: &client,
                method: Method::GET,
                path: &format!("git/trees/{}?recursive=1", commit.tree.sha),
            }))
            .await?;
        if listing.truncated {
            return Err(Operation::TreeRead.protocol(ProtocolViolation::IncompleteListing));
        }
        let root = self.placed.root();
        let paths = Self::namespace_paths(&listing.tree, &root);
        if paths.is_empty() {
            return Ok(());
        }
        let tree: ShaObject = Operation::TreeCreate
            .json(
                self.github_api(GitHubCall {
                    client: &client,
                    method: Method::POST,
                    path: "git/trees",
                })
                .json(&TreeWrite {
                    base_tree: &commit.tree.sha,
                    tree: paths
                        .iter()
                        .map(|path| PathRemoval {
                            path,
                            mode: FileMode::Regular,
                            kind: EntryKind::Blob,
                            sha: RemovedBlob,
                        })
                        .collect(),
                }),
            )
            .await?;
        let message = format!("Delete {root}");
        let new_commit: ShaObject = Operation::CommitCreate
            .json(
                self.github_api(GitHubCall {
                    client: &client,
                    method: Method::POST,
                    path: "git/commits",
                })
                .json(&CommitWrite {
                    message: &message,
                    tree: &tree.sha,
                    parents: [&head.object.sha],
                }),
            )
            .await?;
        let moved: BranchRef = Operation::ReferenceUpdate
            .json(
                self.github_api(GitHubCall {
                    client: &client,
                    method: Method::PATCH,
                    path: &format!("git/refs/heads/{branch}"),
                })
                .json(&RefMove {
                    sha: &new_commit.sha,
                    force: false,
                }),
            )
            .await?;
        if moved.object.sha != new_commit.sha {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn item(path: &str, kind: EntryKind) -> TreeItem {
        TreeItem {
            path: path.to_owned(),
            kind,
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn only_the_namespace_blobs_are_deleted() {
        let items = [
            item(
                "nook-log/v1/vaults/store_drop/events/a.yaml",
                EntryKind::Blob,
            ),
            item(
                "nook-log/v1/vaults/store_drop/events/b.yaml",
                EntryKind::Blob,
            ),
            item("nook-log/v1/vaults/store_drop/events", EntryKind::Tree),
            item(
                "nook-log/v1/vaults/store_dropped/events/c.yaml",
                EntryKind::Blob,
            ),
            item(
                "nook-log/v1/vaults/store_keep/events/d.yaml",
                EntryKind::Blob,
            ),
            item("nook-identity/v1/idn_x/events/e.yaml", EntryKind::Blob),
        ];
        assert_eq!(
            GitHubEventStore::namespace_paths(&items, "nook-log/v1/vaults/store_drop/events"),
            vec![
                "nook-log/v1/vaults/store_drop/events/a.yaml",
                "nook-log/v1/vaults/store_drop/events/b.yaml",
            ]
        );
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn a_removal_entry_serializes_a_null_sha() -> anyhow::Result<()> {
        let removal = PathRemoval {
            path: "nook-log/v1/vaults/store_drop/events/a.yaml",
            mode: FileMode::Regular,
            kind: EntryKind::Blob,
            sha: RemovedBlob,
        };
        let json = serde_json::to_value(&removal)?;
        assert!(json.get("sha").is_some_and(serde_json::Value::is_null));
        assert_eq!(json.get("type"), Some(&serde_json::json!("blob")));
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::super::GitHubRepository;
    use super::*;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use nook_core::ProviderSecretText;
    use nook_core::{EventLogNamespaceKind, KeyringId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    const REPO: &str = "repos/owner/repo";

    fn location() -> anyhow::Result<PlacedNamespace> {
        Ok(PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_abcdefghijk")?,
        ))
    }

    fn head_routes(tree: &str) -> Vec<FetchRoute> {
        vec![
            FetchRoute::ok(
                "GET",
                "git/ref/heads/main",
                r#"{"object":{"sha":"head-sha"}}"#,
            ),
            FetchRoute::ok(
                "GET",
                "git/commits/head-sha",
                r#"{"tree":{"sha":"tree-sha"}}"#,
            ),
            FetchRoute::ok("GET", "git/trees/tree-sha?recursive=1", tree),
            FetchRoute::ok("GET", REPO, r#"{"default_branch":"main"}"#),
        ]
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn deleting_a_namespace_commits_its_removal_once() -> anyhow::Result<()> {
        let location = location()?;
        let tree = r#"{"truncated":false,"tree":[
            {"path":"meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/a.yaml","type":"blob"},
            {"path":"meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/b.yaml","type":"blob"},
            {"path":"meta-secret-nook/idn_abcdefghijk/store_keepkeepkee/events/c.yaml","type":"blob"},
            {"path":"meta-secret-nook/idn_abcdefghijk/log/events/d.yaml","type":"blob"}
        ]}"#;
        let mut routes = head_routes(tree);
        routes.extend([
            FetchRoute::ok("POST", "git/trees", r#"{"sha":"new-tree"}"#),
            FetchRoute::ok("POST", "git/commits", r#"{"sha":"new-commit"}"#),
            FetchRoute::ok(
                "PATCH",
                "git/refs/heads/main",
                r#"{"object":{"sha":"new-commit"}}"#,
            ),
        ]);
        let stub = FetchStub::install(routes)?;
        GitHubEventStore {
            token: &ProviderSecretText::try_from("pat".to_owned())?,
            repo: "owner/repo",
            placed: &location,
        }
        .delete_github_namespace()
        .await?;
        let calls = stub.calls();
        assert_eq!(calls.len(), 7);
        assert!(calls[6].starts_with("PATCH"));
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
    async fn empty_truncated_or_failed_namespaces_write_nothing() -> anyhow::Result<()> {
        let location = location()?;
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let store = GitHubEventStore {
            token: &token,
            repo: "owner/repo",
            placed: &location,
        };
        let stub = FetchStub::install(head_routes(r#"{"truncated":false,"tree":[]}"#))?;
        store.delete_github_namespace().await?;
        assert!(stub.calls().iter().all(|call| call.starts_with("GET")));
        drop(stub);

        let stub = FetchStub::install(head_routes(r#"{"truncated":true,"tree":[]}"#))?;
        assert!(store.delete_github_namespace().await.is_err());
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", REPO, 401)])?;
        assert!(store.delete_github_namespace().await.is_err());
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
    async fn namespaces_come_from_the_default_branch_tree() -> anyhow::Result<()> {
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "git/trees/main?recursive=1",
                r#"{"truncated":false,"tree":[
                    {"path":"meta-secret-nook/idn_bbbbbbbbbbb/store_bbbbbbbbbbb/events/x.yaml","type":"blob"},
                    {"path":"meta-secret-nook/idn_aaaaaaaaaaa/store_aaaaaaaaaaa/events/y.yaml","type":"blob"},
                    {"path":"meta-secret-nook/idn_aaaaaaaaaaa/store_aaaaaaaaaaa/events/z.yaml","type":"blob"},
                    {"path":"meta-secret-nook/idn_aaaaaaaaaaa/store_aaaaaaaaaaa/events","type":"tree"}
                ]}"#,
            ),
            FetchRoute::ok("GET", REPO, r#"{"default_branch":"main"}"#),
        ])?;
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repository = GitHubRepository::prepared(&token, "owner/repo");
        let placed = repository.namespaces(EventLogNamespaceKind::Vault).await?;
        assert_eq!(
            placed,
            [
                PlacedNamespace::vault(
                    KeyringId::parse("idn_aaaaaaaaaaa")?,
                    StoreId::parse("store_aaaaaaaaaaa")?
                ),
                PlacedNamespace::vault(
                    KeyringId::parse("idn_bbbbbbbbbbb")?,
                    StoreId::parse("store_bbbbbbbbbbb")?
                ),
            ]
        );
        assert_eq!(stub.calls().len(), 2);
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", REPO, 404)])?;
        assert!(
            repository
                .namespaces(EventLogNamespaceKind::Keyring)
                .await?
                .is_empty()
        );
        Ok(())
    }
}
