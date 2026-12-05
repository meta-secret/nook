//! GitHub immutable event file adapter (`put_event_if_absent`).

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::GitHubStorageClient;
use crate::GitHubStorageClientFetchGithubVault;
use crate::GitHubStorageClientWriteGithubTextFile;
use crate::storage::github::GitHubRequest;
use nook_core::EventId;
use nook_core::ProviderSecretText;
use reqwest::{Method, StatusCode};
use std::collections::BTreeSet;
use std::path::Path;
use std::str;

use super::checked_event_write::CheckedEventWrite;
use super::event_store::EventStore;
use super::github::{GitHubRootDiscovery, GitHubVaultDiscovery};
use super::remote_event::RemoteEventRead;

mod discovery;
pub(crate) use discovery::{
    GitHubDiscovery, GitHubDiscoveryRequest, GitHubListing, GitHubPublication,
};
mod namespace;
mod vault_listing;
use crate::NookError;
#[derive(Clone, Copy)]
struct RepositoryResponse<'a> {
    status: StatusCode,
    text: &'a str,
    repo: &'a str,
}
enum RepositoryDiscovery {
    Missing,
    Loaded(GitHubRepoResponse),
}
enum TreeDiscovery {
    Missing,
    EmptyRepository,
    Loaded(GitTreeResponse),
}
#[derive(Debug, PartialEq, Eq)]
enum TreeEvent {
    Unrelated,
    Event(String),
}

use serde::Deserialize;

pub(crate) struct GitHubEventStore<'a> {
    pub(crate) token: &'a ProviderSecretText,
    pub(crate) repo: &'a str,
    pub(crate) placed: &'a nook_core::PlacedNamespace,
}

#[cfg(test)]
const EVENT_LOG_ROOT: &str = "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events";
const SHA256_BASE64URL_LEN: usize = 43;

impl GitHubEventStore<'_> {
    fn is_sha256_base64url_digest(digest: &str) -> bool {
        digest.len() == SHA256_BASE64URL_LEN
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    }

    fn github_repo_response(
        request: RepositoryResponse<'_>,
    ) -> Result<RepositoryDiscovery, NookError> {
        let RepositoryResponse { status, text, repo } = request;
        if status == StatusCode::NOT_FOUND {
            return Ok(RepositoryDiscovery::Missing);
        }
        if !status.is_success() {
            return Err(GitHubStorageClient::github_api_failure(
                status,
                format!("Failed to read GitHub repository {repo}: {status}"),
            ));
        }

        serde_json::from_str(text)
            .map(RepositoryDiscovery::Loaded)
            .map_err(|e| NookError::Serialization(e.to_string()))
    }

    fn github_tree_response(
        status: StatusCode,
        text: &str,
        root: &str,
    ) -> Result<TreeDiscovery, NookError> {
        if status == StatusCode::NOT_FOUND {
            return Ok(TreeDiscovery::Missing);
        }
        if status == StatusCode::CONFLICT
            && serde_json::from_str::<GitHubTreeConflict>(text)
                .is_ok_and(|body| body.message == "Git Repository is empty.")
        {
            return Ok(TreeDiscovery::EmptyRepository);
        }
        if !status.is_success() {
            return Err(GitHubStorageClient::github_api_failure(
                status,
                format!("Failed to list GitHub tree for {root}: {status}"),
            ));
        }

        let tree: GitTreeResponse =
            serde_json::from_str(text).map_err(|e| NookError::Serialization(e.to_string()))?;
        Ok(TreeDiscovery::Loaded(tree.complete()?))
    }

    fn event_ids_from_tree(entries: &[GitTreeEntry], root: &str) -> Vec<String> {
        entries
            .iter()
            .filter(|entry| entry.entry_type == "blob")
            .filter_map(
                |entry| match Self::event_id_from_tree_path(root, &entry.path) {
                    TreeEvent::Event(id) => Some(id),
                    TreeEvent::Unrelated => None,
                },
            )
            .collect()
    }

    fn parsed_event_ids(
        entries: &[GitTreeEntry],
        root: &str,
    ) -> Result<BTreeSet<EventId>, NookError> {
        Self::event_ids_from_tree(entries, root)
            .iter()
            .map(|raw| Ok(EventId::parse(raw)?))
            .collect()
    }

    fn event_content(bytes: &[u8]) -> Result<&str, NookError> {
        str::from_utf8(bytes)
            .map_err(|e| NookError::Serialization(format!("Event YAML must be UTF-8: {e}")))
    }

    fn is_retryable_event_write_error(message: &str) -> bool {
        message.contains("422") || message.contains("409")
    }
}

#[derive(Deserialize)]
struct GitHubRepoResponse {
    default_branch: String,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitTreeResponse<Metadata = Unpinned> {
    // Decode the potentially large entry array directly, outside the metadata buffer.
    #[serde(flatten)]
    metadata: Metadata,
    tree: Vec<GitTreeEntry>,
    truncated: bool,
}

#[derive(Deserialize)]
struct Unpinned {}

impl<Metadata> GitTreeResponse<Metadata> {
    fn complete(self) -> Result<Self, NookError> {
        if self.truncated {
            return Err(NookError::GitHub(
                "GitHub event tree listing was truncated; sync would be incomplete.".to_owned(),
            ));
        }
        Ok(self)
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubTreeConflict {
    message: String,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitTreeEntry {
    path: String,
    #[serde(rename = "type")]
    entry_type: String,
}

impl GitHubEventStore<'_> {
    fn event_id_from_tree_path(root: &str, path: &str) -> TreeEvent {
        let Some(name) = path
            .strip_prefix(&format!("{root}/"))
            .filter(|relative| !relative.contains('/'))
        else {
            return TreeEvent::Unrelated;
        };
        if let Some(extension) = Path::new(name).extension()
            && extension.eq_ignore_ascii_case("yaml")
            && let Some(stem) = Path::new(name).file_stem()
            && let Some(digest) = stem.to_str()
            && Self::is_sha256_base64url_digest(digest)
        {
            return TreeEvent::Event(format!("sha256u:{digest}"));
        }
        TreeEvent::Unrelated
    }

    /// Every namespace of one kind among the repository's blobs, each in
    /// the identity folder that files it.
    fn namespaces_from_tree(
        entries: &[GitTreeEntry],
        kind: nook_core::EventLogNamespaceKind,
    ) -> Vec<nook_core::PlacedNamespace> {
        let mut placed = entries
            .iter()
            .filter(|entry| entry.entry_type == "blob")
            .filter_map(|entry| nook_core::PlacedNamespace::from_event_path(&entry.path))
            .filter(|namespace| namespace.location().kind() == kind)
            .collect::<Vec<_>>();
        placed.sort();
        placed.dedup();
        placed
    }

    /// Every namespace of one kind in a repository.
    async fn tree_entries(&self, root: &str) -> Result<Vec<GitTreeEntry>, NookError> {
        GitHubRepository::prepared(self.token, self.repo)
            .tree_entries(root)
            .await
    }
}

/// One repository reached with this browser's token.
pub(crate) struct GitHubRepository<'a> {
    token: &'a ProviderSecretText,
    scope: GitHubRepositoryScope<'a>,
}

enum GitHubRepositoryScope<'a> {
    Prepared(&'a str),
    Existing(String),
}

impl GitHubRepositoryScope<'_> {
    fn missing_tree(&self) -> Result<Vec<GitTreeEntry>, NookError> {
        match self {
            Self::Prepared(_) => Ok(Vec::new()),
            Self::Existing(_) => Err(NookError::GitHub(
                "The selected repository tree is not readable.".to_owned(),
            )),
        }
    }
}

impl<'a> GitHubRepository<'a> {
    pub(crate) fn prepared(token: &'a ProviderSecretText, path: &'a str) -> Self {
        Self {
            token,
            scope: GitHubRepositoryScope::Prepared(path),
        }
    }

    pub(crate) async fn existing(
        token: &'a ProviderSecretText,
        repo: &str,
    ) -> Result<Self, NookError> {
        let name = nook_core::GithubRepoName::parse(repo)?;
        let owner = GitHubStorageClient::new(token)?
            .fetch_github_username()
            .await?;
        Ok(Self {
            token,
            scope: GitHubRepositoryScope::Existing(format!("{owner}/{name}")),
        })
    }

    pub(crate) fn path(&self) -> &str {
        match &self.scope {
            GitHubRepositoryScope::Prepared(path) => path,
            GitHubRepositoryScope::Existing(path) => path,
        }
    }
}

impl GitHubRepository<'_> {
    /// Every namespace of one kind in the repository.
    pub(crate) async fn namespaces(
        &self,
        kind: nook_core::EventLogNamespaceKind,
    ) -> Result<Vec<nook_core::PlacedNamespace>, NookError> {
        Ok(GitHubEventStore::namespaces_from_tree(
            &self.tree_entries(nook_core::PROVIDER_ROOT_DIR).await?,
            kind,
        ))
    }

    async fn tree_entries(&self, root: &str) -> Result<Vec<GitTreeEntry>, NookError> {
        let repo = self.path();
        let client = GitHubStorageClient::new(self.token)?;
        let repo_url = format!("https://api.github.com/repos/{repo}");
        let repo_response = client
            .call(GitHubRequest {
                method: Method::GET,
                url: &repo_url,
            })
            .send()
            .await?;

        let repo_status = repo_response.status();
        let repo_text = repo_response
            .text()
            .await
            .map_err(|e| NookError::Serialization(e.to_string()))?;
        let RepositoryDiscovery::Loaded(repo_info) =
            GitHubEventStore::github_repo_response(RepositoryResponse {
                status: repo_status,
                text: &repo_text,
                repo,
            })?
        else {
            return match &self.scope {
                GitHubRepositoryScope::Existing(_) => Err(NookError::GitHubRepositoryNotFound),
                GitHubRepositoryScope::Prepared(_) => Ok(Vec::new()),
            };
        };
        let branch = urlencoding::encode(&repo_info.default_branch);
        let tree_url =
            format!("https://api.github.com/repos/{repo}/git/trees/{branch}?recursive=1");
        let tree_response = client
            .call(GitHubRequest {
                method: Method::GET,
                url: &tree_url,
            })
            .send()
            .await?;

        let tree_status = tree_response.status();
        let tree_text = tree_response
            .text()
            .await
            .map_err(|e| NookError::Serialization(e.to_string()))?;
        match GitHubEventStore::github_tree_response(tree_status, &tree_text, root)? {
            TreeDiscovery::Missing => self.scope.missing_tree(),
            TreeDiscovery::EmptyRepository => Ok(Vec::new()),
            TreeDiscovery::Loaded(tree) => Ok(tree.tree),
        }
    }
}

impl GitHubEventStore<'_> {
    async fn read_github_event(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        let repo = self.repo;
        let path = self.placed.event_path(event_id);
        if let GitHubVaultDiscovery::FileLoaded(file) = GitHubStorageClient::new(self.token)?
            .fetch_github_vault(GitHubStorageClientFetchGithubVault {
                repo,
                path: &path,
                root: GitHubRootDiscovery::Inspect,
            })
            .await?
        {
            return Ok(RemoteEventRead::Retrieved(file.content.into_bytes().into()));
        }
        Ok(RemoteEventRead::Unavailable)
    }
}

impl EventStore for GitHubEventStore<'_> {
    /// The events in the namespace's folder of the default branch's tree.
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        let root = self.placed.root();
        Self::parsed_event_ids(&self.tree_entries(&root).await?, &root)
    }

    /// A contents answer of 404 is an event the namespace does not hold.
    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        self.read_github_event(event_id).await
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        self.delete_github_namespace().await
    }

    /// Append-only event upload. Retries branch conflicts; never overwrites
    /// different content.
    async fn put_checked(&self, checked: CheckedEventWrite<'_>) -> Result<(), NookError> {
        let repo = self.repo;
        let event_id = checked.event_id();
        let bytes = checked.bytes();
        match self.read_github_event(event_id).await? {
            RemoteEventRead::Retrieved(existing) if checked.matches(existing.as_ref()) => {
                return Ok(());
            }
            RemoteEventRead::Retrieved(_) => {
                return Err(NookError::GitHub(
                    "Event path exists with different content (corruption)".to_owned(),
                ));
            }
            RemoteEventRead::Unavailable => {}
        }

        let path = self.placed.event_path(event_id);
        let content = Self::event_content(bytes)?;

        for attempt in 0..3 {
            match GitHubStorageClient::new(self.token)?
                .write_github_text_file(GitHubStorageClientWriteGithubTextFile {
                    repo,
                    path: &path,
                    content,
                })
                .await
            {
                Ok(_) => return Ok(()),
                Err(NookError::GitHub(message)) if attempt < 2 => {
                    if Self::is_retryable_event_write_error(&message) {
                        if let Ok(GitHubVaultDiscovery::FileLoaded(existing)) =
                            GitHubStorageClient::new(self.token)?
                                .fetch_github_vault(GitHubStorageClientFetchGithubVault {
                                    repo,
                                    path: &path,
                                    root: GitHubRootDiscovery::Inspect,
                                })
                                .await
                        {
                            let existing_bytes = existing.content.as_bytes();
                            if checked.matches(existing_bytes) {
                                return Ok(());
                            }
                            return Err(NookError::GitHub(
                                "Event path exists with different content (corruption)".to_owned(),
                            ));
                        }
                        continue;
                    }
                    return Err(NookError::GitHub(message));
                }
                Err(err) => return Err(err),
            }
        }
        Err(NookError::GitHub(
            "GitHub event upload failed after retries.".to_owned(),
        ))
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
    fn tree_path_filter_accepts_only_flat_event_yaml_files() {
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!("{EVENT_LOG_ROOT}/{digest}.yaml")
            ),
            TreeEvent::Event(format!("sha256u:{digest}"))
        );
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!("{EVENT_LOG_ROOT}/aa/{digest}.yaml")
            ),
            TreeEvent::Unrelated
        );
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!("{EVENT_LOG_ROOT}/{digest}.json")
            ),
            TreeEvent::Unrelated
        );
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                "other/path/ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml"
            ),
            TreeEvent::Unrelated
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
    fn tree_path_filter_rejects_invalid_digests_and_accepts_case_insensitive_yaml()
    -> anyhow::Result<()> {
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!("{EVENT_LOG_ROOT}/{digest}.YaMl")
            ),
            TreeEvent::Event(format!("sha256u:{digest}"))
        );
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!(
                    "{EVENT_LOG_ROOT}/{}!.yaml",
                    digest
                        .get(..42)
                        .ok_or_else(|| anyhow::anyhow!("digest prefix fixture must be present"))?
                )
            ),
            TreeEvent::Unrelated
        );
        assert_eq!(
            GitHubEventStore::event_id_from_tree_path(
                EVENT_LOG_ROOT,
                &format!("{EVENT_LOG_ROOT}/{}.yaml.bak", digest)
            ),
            TreeEvent::Unrelated
        );
        assert!(!GitHubEventStore::is_sha256_base64url_digest("short"));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn github_tree_response_decodes_entries_and_truncation() -> anyhow::Result<()> {
        let response: GitTreeResponse = serde_json::from_str(
            r#"{"truncated":true,"tree":[{"path":"nook-log/v1/events/event.yaml","type":"blob"}]}"#,
        )?;
        assert!(response.truncated);
        assert_eq!(response.tree.len(), 1);
        let entry = response
            .tree
            .first()
            .ok_or_else(|| anyhow::anyhow!("tree entry fixture must be present"))?;
        assert_eq!(entry.path, "nook-log/v1/events/event.yaml");
        assert_eq!(entry.entry_type, "blob");
        let repo: GitHubRepoResponse = serde_json::from_str(r#"{"default_branch":"main"}"#)?;
        assert_eq!(repo.default_branch, "main");
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn github_repo_response_projects_missing_errors_and_json() -> anyhow::Result<()> {
        assert!(matches!(
            GitHubEventStore::github_repo_response(RepositoryResponse {
                status: StatusCode::NOT_FOUND,
                text: "",
                repo: "owner/repo"
            })?,
            RepositoryDiscovery::Missing
        ));

        let unavailable = GitHubEventStore::github_repo_response(RepositoryResponse {
            status: StatusCode::FORBIDDEN,
            text: "",
            repo: "owner/repo",
        });
        assert!(matches!(
            unavailable,
            Err(NookError::GitHub(message))
                if message.contains("owner/repo") && message.contains("403")
        ));

        let malformed = GitHubEventStore::github_repo_response(RepositoryResponse {
            status: StatusCode::OK,
            text: "not-json",
            repo: "owner/repo",
        });
        assert!(matches!(malformed, Err(NookError::Serialization(_))));

        let RepositoryDiscovery::Loaded(repo) =
            GitHubEventStore::github_repo_response(RepositoryResponse {
                status: StatusCode::OK,
                text: r#"{"default_branch":"release"}"#,
                repo: "owner/repo",
            })?
        else {
            panic!("successful repository response must decode")
        };
        assert_eq!(repo.default_branch, "release");
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn github_tree_response_projects_missing_errors_truncation_and_entries() -> anyhow::Result<()> {
        assert!(matches!(
            GitHubEventStore::github_tree_response(
                StatusCode::CONFLICT,
                r#"{"message":"Git Repository is empty."}"#,
                EVENT_LOG_ROOT
            )?,
            TreeDiscovery::EmptyRepository
        ));
        assert!(matches!(
            GitHubEventStore::github_tree_response(StatusCode::NOT_FOUND, "", EVENT_LOG_ROOT)?,
            TreeDiscovery::Missing
        ));

        let unavailable =
            GitHubEventStore::github_tree_response(StatusCode::BAD_GATEWAY, "", EVENT_LOG_ROOT);
        assert!(matches!(
            unavailable,
            Err(NookError::GitHub(message)) if message.contains(EVENT_LOG_ROOT) && message.contains("502")
        ));

        let malformed =
            GitHubEventStore::github_tree_response(StatusCode::OK, "not-json", EVENT_LOG_ROOT);
        assert!(matches!(malformed, Err(NookError::Serialization(_))));

        let truncated = GitHubEventStore::github_tree_response(
            StatusCode::OK,
            r#"{"truncated":true,"tree":[]}"#,
            EVENT_LOG_ROOT,
        );
        assert!(matches!(
            truncated,
            Err(NookError::GitHub(message)) if message.contains("truncated")
        ));

        let TreeDiscovery::Loaded(tree) = GitHubEventStore::github_tree_response(
            StatusCode::OK,
            r#"{"truncated":false,"tree":[{"path":"event.yaml","type":"blob"}]}"#,
            EVENT_LOG_ROOT,
        )?
        else {
            panic!("complete tree response must decode")
        };
        assert_eq!(tree.tree.len(), 1);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn event_tree_projection_filters_non_event_entries_and_retries() -> anyhow::Result<()> {
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
        let entries: Vec<GitTreeEntry> = serde_json::from_str(&format!(
            r#"[
                {{"path":"{EVENT_LOG_ROOT}/{digest}.yaml","type":"blob"}},
                {{"path":"{EVENT_LOG_ROOT}/{digest}.yaml","type":"tree"}},
                {{"path":"{EVENT_LOG_ROOT}/nested/{digest}.yaml","type":"blob"}},
                {{"path":"other/{digest}.yaml","type":"blob"}}
            ]"#
        ))?;
        assert_eq!(
            GitHubEventStore::event_ids_from_tree(&entries, EVENT_LOG_ROOT),
            vec![format!("sha256u:{digest}")]
        );
        assert!(GitHubEventStore::is_retryable_event_write_error(
            "status 422"
        ));
        assert!(GitHubEventStore::is_retryable_event_write_error(
            "status 409"
        ));
        assert!(!GitHubEventStore::is_retryable_event_write_error(
            "status 500"
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn event_content_accepts_utf8_and_rejects_binary_payloads() -> anyhow::Result<()> {
        assert_eq!(
            GitHubEventStore::event_content(b"event: yaml")?,
            "event: yaml"
        );
        let invalid = GitHubEventStore::event_content(&[0xff, 0xfe]);
        assert!(matches!(
            invalid,
            Err(NookError::Serialization(message)) if message.contains("Event YAML must be UTF-8")
        ));
        Ok(())
    }
}

#[cfg(test)]
mod namespace_tests {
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
    fn namespaced_listing_never_sees_another_namespace() -> anyhow::Result<()> {
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
        let store = nook_core::StoreId::parse("store_abcdefghijk")?;
        let identity = nook_core::IdentityId::parse("idn_abcdefghijk")?;
        let vault_root = nook_core::PlacedNamespace::vault(identity.clone(), store).root();
        let identity_root = nook_core::PlacedNamespace::identity_log(identity.clone()).root();
        let entries: Vec<GitTreeEntry> = serde_json::from_str(&format!(
            r#"[
                {{"path":"{vault_root}/{digest}.yaml","type":"blob"}},
                {{"path":"{identity_root}/{digest}.yaml","type":"blob"}}
            ]"#
        ))?;
        let expected = vec![format!("sha256u:{digest}")];
        assert_eq!(
            GitHubEventStore::event_ids_from_tree(&entries, &vault_root),
            expected
        );
        assert_eq!(
            GitHubEventStore::event_ids_from_tree(&entries, &identity_root),
            expected
        );
        let other_vault = nook_core::PlacedNamespace::vault(
            identity,
            nook_core::StoreId::parse("store_zyxwvutsrqp")?,
        )
        .root();
        assert!(GitHubEventStore::event_ids_from_tree(&entries, &other_vault).is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn namespace_listing_reads_each_namespace_once() -> anyhow::Result<()> {
        let entries: Vec<GitTreeEntry> = serde_json::from_str(
            r#"[
                {"path":"meta-secret-nook/idn_bbbbbbbbbbb/log/events/a.yaml","type":"blob"},
                {"path":"meta-secret-nook/idn_aaaaaaaaaaa/log/events/a.yaml","type":"blob"},
                {"path":"meta-secret-nook/idn_aaaaaaaaaaa/log/events/b.yaml","type":"blob"},
                {"path":"meta-secret-nook/idn_ccccccccccc/log/notes/a.yaml","type":"blob"},
                {"path":"meta-secret-nook/idn_ddddddddddd/log/events","type":"tree"},
                {"path":"meta-secret-nook/idn_aaaaaaaaaaa/store_aaaaaaaaaaa/events/a.yaml","type":"blob"},
                {"path":"nook-log/v1/vaults/store_bbbbbbbbbbb/events/a.yaml","type":"blob"}
            ]"#,
        )?;
        let first = nook_core::IdentityId::parse("idn_aaaaaaaaaaa")?;
        let second = nook_core::IdentityId::parse("idn_bbbbbbbbbbb")?;
        assert_eq!(
            GitHubEventStore::namespaces_from_tree(
                &entries,
                nook_core::EventLogNamespaceKind::Identity
            ),
            vec![
                nook_core::PlacedNamespace::identity_log(first.clone()),
                nook_core::PlacedNamespace::identity_log(second),
            ]
        );
        // A vault is listed in the identity folder that files it; the old
        // flat layout is no namespace at all.
        assert_eq!(
            GitHubEventStore::namespaces_from_tree(
                &entries,
                nook_core::EventLogNamespaceKind::Vault
            ),
            vec![nook_core::PlacedNamespace::vault(
                first,
                nook_core::StoreId::parse("store_aaaaaaaaaaa")?
            )]
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod fetch_tests {
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::test_fixtures::WasmFixture;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use nook_core::{IdentityId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    const CONTENTS: &str = "contents/meta-secret-nook";

    fn location() -> anyhow::Result<PlacedNamespace> {
        Ok(PlacedNamespace::vault(
            IdentityId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_testtoken11")?,
        ))
    }

    fn file(content: &[u8]) -> String {
        format!(r#"{{"content":"{}"}}"#, STANDARD.encode(content))
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn event_ids_come_from_the_namespace_tree() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = location()?;
        let token = WasmFixture::secret("pat")?;
        let path = location.event_path(&fixture.event_id);
        let tree = serde_json::json!({
            "truncated": false,
            "tree": [
                {"path": path, "type": "blob"},
                {"path": format!("{}/notes.txt", location.root()), "type": "blob"},
            ],
        })
        .to_string();
        let stub = FetchStub::install(vec![
            FetchRoute::ok("GET", "git/trees/main?recursive=1", &tree),
            FetchRoute::ok("GET", "repos/owner/repo", r#"{"default_branch":"main"}"#),
        ])?;
        let store = GitHubEventStore {
            token: &token,
            repo: "owner/repo",
            placed: &location,
        };
        assert_eq!(
            store.event_ids().await?,
            BTreeSet::from([fixture.event_id.clone()])
        );
        assert_eq!(stub.calls().len(), 2);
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
    async fn events_are_fetched_and_written_only_when_absent() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = location()?;
        let token = WasmFixture::secret("pat")?;
        let store = GitHubEventStore {
            token: &token,
            repo: "owner/repo",
            placed: &location,
        };

        let stub =
            FetchStub::install(vec![FetchRoute::ok("GET", CONTENTS, &file(&fixture.bytes))])?;
        assert_eq!(
            store.read(&fixture.event_id).await?,
            RemoteEventRead::Retrieved(fixture.bytes.clone().into())
        );
        drop(stub);

        let stub = FetchStub::install(vec![
            FetchRoute::failing("GET", CONTENTS, 404),
            FetchRoute::ok("PUT", CONTENTS, r#"{"content":{"sha":"written"}}"#),
        ])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert!(stub.calls()[1].starts_with("PUT"));
        drop(stub);

        let stub =
            FetchStub::install(vec![FetchRoute::ok("GET", CONTENTS, &file(&fixture.bytes))])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 1);
        drop(stub);

        let stub = FetchStub::install(vec![FetchRoute::ok("GET", CONTENTS, &file(b"other"))])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
        );
        drop(stub);

        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", CONTENTS, 404)])?;
        assert_eq!(
            store.read(&fixture.event_id).await?,
            RemoteEventRead::Unavailable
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
    async fn write_conflicts_compare_the_stored_event() -> anyhow::Result<()> {
        let fixture = EventFixture::new()?;
        let location = location()?;
        let token = WasmFixture::secret("pat")?;
        let store = GitHubEventStore {
            token: &token,
            repo: "owner/repo",
            placed: &location,
        };
        let stub = FetchStub::install(vec![
            FetchRoute::failing("GET", CONTENTS, 404),
            FetchRoute::failing("PUT", CONTENTS, 409),
            FetchRoute::ok("GET", CONTENTS, &file(&fixture.bytes)),
        ])?;
        store
            .put_checked(fixture.checked(location.location())?)
            .await?;
        assert_eq!(stub.calls().len(), 3);
        drop(stub);

        let stub = FetchStub::install(vec![
            FetchRoute::failing("GET", CONTENTS, 404),
            FetchRoute::failing("PUT", CONTENTS, 422),
            FetchRoute::ok("GET", CONTENTS, &file(b"other")),
        ])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
        );
        drop(stub);

        let _stub = FetchStub::install(vec![
            FetchRoute::failing("GET", CONTENTS, 404),
            FetchRoute::failing("PUT", CONTENTS, 500),
        ])?;
        assert!(
            store
                .put_checked(fixture.checked(location.location())?)
                .await
                .is_err()
        );
        Ok(())
    }
}
