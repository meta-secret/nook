//! GitHub immutable event file adapter (`put_event_if_absent`).

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::GitHubStorageClient;
use crate::GitHubStorageClientFetchGithubVault;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{AnswerDefect, GitHubRequest as Operation, ProtocolViolation};

use crate::storage::github::GitHubRequest;
use nook_core::EventId;
use nook_core::ProviderSecretText;
use reqwest::{Method, StatusCode};
use std::collections::BTreeSet;
use std::path::Path;

use super::checked_event_write::CheckedEventWrite;
use super::event_store::EventStore;
use super::github::{GitHubRootDiscovery, GitHubVaultDiscovery};
use super::remote_event::RemoteEventRead;

mod discovery;
pub(crate) use discovery::{
    GitHubCheckpoint, GitHubCheckpointVersions, GitHubDiscovery, GitHubDiscoveryRequest,
    GitHubListing, GitHubPublication,
};
mod namespace;
mod vault_listing;
use crate::NookError;
#[derive(Clone, Copy)]
struct RepositoryResponse<'a> {
    status: StatusCode,
    text: &'a str,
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
}

impl TryFrom<RepositoryResponse<'_>> for RepositoryDiscovery {
    type Error = NookError;

    fn try_from(request: RepositoryResponse<'_>) -> Result<Self, Self::Error> {
        let RepositoryResponse { status, text } = request;
        match status {
            StatusCode::NOT_FOUND => return Ok(RepositoryDiscovery::Missing),
            success if success.is_success() => {}
            other => return Err(Operation::RepositoryCheck.answered(other)),
        }

        serde_json::from_str(text)
            .map(RepositoryDiscovery::Loaded)
            .map_err(|_| Operation::RepositoryCheck.malformed(AnswerDefect::UnexpectedShape))
    }
}

impl GitHubEventStore<'_> {
    fn github_tree_response(status: StatusCode, text: &str) -> Result<TreeDiscovery, NookError> {
        if status == StatusCode::NOT_FOUND {
            return Ok(TreeDiscovery::Missing);
        }
        if status == StatusCode::CONFLICT
            && serde_json::from_str::<GitHubTreeConflict>(text)
                .is_ok_and(|body| matches!(body.message, TreeConflict::EmptyRepository))
        {
            return Ok(TreeDiscovery::EmptyRepository);
        }
        match status {
            success if success.is_success() => {}
            other => return Err(Operation::TreeRead.answered(other)),
        }

        let tree: GitTreeResponse = serde_json::from_str(text)
            .map_err(|_| Operation::TreeRead.malformed(AnswerDefect::UnexpectedShape))?;
        Ok(TreeDiscovery::Loaded(tree.complete()?))
    }

    fn event_ids_from_tree(entries: &[GitTreeEntry], root: &str) -> Vec<String> {
        entries
            .iter()
            .filter(|entry| entry.entry_type == EntryKind::Blob)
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
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubRepoResponse {
    default_branch: String,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitTreeResponse {
    tree: Vec<GitTreeEntry>,
    truncated: bool,
}

impl GitTreeResponse {
    fn complete(self) -> Result<Self, NookError> {
        if self.truncated {
            return Err(Operation::TreeRead.protocol(ProtocolViolation::IncompleteListing));
        }
        Ok(self)
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubTreeConflict {
    message: TreeConflict,
}

#[derive(Deserialize, strum::EnumString)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(try_from = "String")]
enum TreeConflict {
    #[strum(serialize = "Git Repository is empty.")]
    #[serde(rename = "Git Repository is empty.")]
    EmptyRepository,
}

impl TryFrom<String> for TreeConflict {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize, strum::EnumString)]
#[strum(serialize_all = "lowercase")]
#[serde(try_from = "String", rename_all = "lowercase")]
enum EntryKind {
    Blob,
    Tree,
    Commit,
}

impl TryFrom<String> for EntryKind {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Clone, Copy, Deserialize, serde::Serialize, strum::EnumString)]
#[serde(from = "String")]
enum FileMode {
    #[serde(rename = "100644")]
    #[strum(serialize = "100644")]
    Regular,
    #[serde(rename = "100755")]
    #[strum(serialize = "100755")]
    Executable,
    Other,
}

impl From<String> for FileMode {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Other)
    }
}

#[derive(strum::EnumString)]
#[strum(ascii_case_insensitive)]
enum EventExtension {
    Yaml,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitTreeEntry {
    path: String,
    #[serde(rename = "type")]
    entry_type: EntryKind,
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
            && extension
                .to_str()
                .is_some_and(|name| name.parse::<EventExtension>().is_ok())
            && let Some(stem) = Path::new(name).file_stem()
            && let Some(digest) = stem.to_str()
            && Self::is_sha256_base64url_digest(digest)
        {
            return TreeEvent::Event(format!("sha256u:{digest}"));
        }
        TreeEvent::Unrelated
    }

    /// Every namespace of one kind among the repository's blobs, each in
    /// the keyring folder that files it.
    fn namespaces_from_tree(
        entries: &[GitTreeEntry],
        kind: nook_core::EventLogNamespaceKind,
    ) -> Vec<nook_core::PlacedNamespace> {
        let mut placed = entries
            .iter()
            .filter(|entry| entry.entry_type == EntryKind::Blob)
            .filter_map(|entry| nook_core::PlacedNamespace::from_event_path(&entry.path))
            .filter(|namespace| {
                nook_core::EventLogNamespaceKind::from(namespace.location()) == kind
            })
            .collect::<Vec<_>>();
        placed.sort();
        placed.dedup();
        placed
    }

    /// Every namespace of one kind in a repository.
    async fn tree_entries(&self) -> Result<Vec<GitTreeEntry>, NookError> {
        GitHubRepository::prepared(self.token, self.repo)
            .tree_entries()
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
            Self::Existing(_) => Err(Operation::TreeRead.answered(StatusCode::NOT_FOUND)),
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
            &self.tree_entries().await?,
            kind,
        ))
    }

    async fn tree_entries(&self) -> Result<Vec<GitTreeEntry>, NookError> {
        let repo = self.path();
        let client = GitHubStorageClient::new(self.token)?;
        let repo_url = format!("https://api.github.com/repos/{repo}");
        let repo_response = client
            .call(GitHubRequest {
                method: Method::GET,
                url: &repo_url,
            })
            .send()
            .await
            .map_err(|error| Operation::RepositoryCheck.transport(error))?;

        let repo_status = repo_response.status();
        let repo_text = Operation::RepositoryCheck
            .response_text(repo_response)
            .await?;
        let RepositoryDiscovery::Loaded(repo_info) =
            RepositoryDiscovery::try_from(RepositoryResponse {
                status: repo_status,
                text: &repo_text,
            })?
        else {
            return match &self.scope {
                GitHubRepositoryScope::Existing(_) => {
                    Err(Operation::RepositoryCheck.answered(repo_status))
                }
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
            .await
            .map_err(|error| Operation::TreeRead.transport(error))?;

        let tree_status = tree_response.status();
        let tree_text = Operation::TreeRead.response_text(tree_response).await?;
        match GitHubEventStore::github_tree_response(tree_status, &tree_text)? {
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
        Self::parsed_event_ids(&self.tree_entries().await?, &root)
    }

    /// A contents answer of 404 is an event the namespace does not hold.
    async fn read(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        self.read_github_event(event_id).await
    }

    async fn delete_events(&self) -> Result<(), NookError> {
        self.delete_github_namespace().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest};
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
        assert_eq!(entry.entry_type, EntryKind::Blob);
        assert!(
            serde_json::from_str::<GitTreeEntry>(r#"{"path":"event.yaml","type":{"blob":null}}"#)
                .is_err()
        );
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
            RepositoryDiscovery::try_from(RepositoryResponse {
                status: StatusCode::NOT_FOUND,
                text: "",
            })?,
            RepositoryDiscovery::Missing
        ));

        let unavailable = RepositoryDiscovery::try_from(RepositoryResponse {
            status: StatusCode::FORBIDDEN,
            text: "",
        });
        let Err(rejection) = unavailable else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::RepositoryCheck),
                cause: ProviderFailureCause::Answered(StatusCode::FORBIDDEN.into()),
            })
        );

        let malformed = RepositoryDiscovery::try_from(RepositoryResponse {
            status: StatusCode::OK,
            text: "not-json",
        });
        assert!(matches!(
            malformed,
            Err(NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            }))
        ));

        let RepositoryDiscovery::Loaded(repo) =
            RepositoryDiscovery::try_from(RepositoryResponse {
                status: StatusCode::OK,
                text: r#"{"default_branch":"release"}"#,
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
            )?,
            TreeDiscovery::EmptyRepository
        ));
        assert!(matches!(
            GitHubEventStore::github_tree_response(StatusCode::NOT_FOUND, "")?,
            TreeDiscovery::Missing
        ));

        let unavailable = GitHubEventStore::github_tree_response(StatusCode::BAD_GATEWAY, "");
        let Err(rejection) = unavailable else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::TreeRead),
                cause: ProviderFailureCause::Answered(StatusCode::BAD_GATEWAY.into()),
            })
        );

        let malformed = GitHubEventStore::github_tree_response(StatusCode::OK, "not-json");
        assert!(matches!(
            malformed,
            Err(NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            }))
        ));

        let truncated = GitHubEventStore::github_tree_response(
            StatusCode::OK,
            r#"{"truncated":true,"tree":[]}"#,
        );
        assert!(matches!(
            truncated,
            Err(NookError::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::TreeRead),
                cause: ProviderFailureCause::Protocol(ProtocolViolation::IncompleteListing)
            }))
        ));

        let TreeDiscovery::Loaded(tree) = GitHubEventStore::github_tree_response(
            StatusCode::OK,
            r#"{"truncated":false,"tree":[{"path":"event.yaml","type":"blob"}]}"#,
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
    fn event_tree_projection_filters_non_event_entries() -> anyhow::Result<()> {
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
        let keyring = nook_core::KeyringId::parse("idn_abcdefghijk")?;
        let vault_root = nook_core::PlacedNamespace::vault(keyring.clone(), store).root();
        let keyring_root = nook_core::PlacedNamespace::from(keyring.clone()).root();
        let entries: Vec<GitTreeEntry> = serde_json::from_str(&format!(
            r#"[
                {{"path":"{vault_root}/{digest}.yaml","type":"blob"}},
                {{"path":"{keyring_root}/{digest}.yaml","type":"blob"}}
            ]"#
        ))?;
        let expected = vec![format!("sha256u:{digest}")];
        assert_eq!(
            GitHubEventStore::event_ids_from_tree(&entries, &vault_root),
            expected
        );
        assert_eq!(
            GitHubEventStore::event_ids_from_tree(&entries, &keyring_root),
            expected
        );
        let other_vault = nook_core::PlacedNamespace::vault(
            keyring,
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
        let first = nook_core::KeyringId::parse("idn_aaaaaaaaaaa")?;
        let second = nook_core::KeyringId::parse("idn_bbbbbbbbbbb")?;
        assert_eq!(
            GitHubEventStore::namespaces_from_tree(
                &entries,
                nook_core::EventLogNamespaceKind::Keyring
            ),
            vec![
                nook_core::PlacedNamespace::from(first.clone()),
                nook_core::PlacedNamespace::from(second),
            ]
        );
        // A vault is listed in the keyring folder that files it; the old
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
    use nook_core::{KeyringId, PlacedNamespace, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    const CONTENTS: &str = "contents/meta-secret-nook";

    fn location() -> anyhow::Result<PlacedNamespace> {
        Ok(PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijk")?,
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
    async fn contents_reads_distinguish_present_and_missing_events() -> anyhow::Result<()> {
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

        let _stub = FetchStub::install(vec![FetchRoute::failing("GET", CONTENTS, 404)])?;
        assert_eq!(
            store.read(&fixture.event_id).await?,
            RemoteEventRead::Unavailable
        );
        Ok(())
    }
}
