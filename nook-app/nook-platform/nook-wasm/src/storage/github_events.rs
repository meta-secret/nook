//! GitHub immutable event file adapter (`put_event_if_absent`).

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::GitHubStorageClient;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{GitHubRequest as Operation, ProtocolViolation};

use crate::storage::github::GitHubRequest;
use nook_core::ProviderSecretText;
use nook_core::{EventId, EventLogNamespaceKind, EventPath, NamespaceError, PlacedNamespace};
use reqwest::{Method, StatusCode};
use std::collections::BTreeSet;
use std::path::Path;

use super::checked_event_write::CheckedEventWrite;
use super::event_store::EventStore;
use super::github::GitHubContentsResponse;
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
    Loaded(Vec<GitTreeEntry>),
}
#[derive(Debug, PartialEq, Eq)]
enum TreeEvent {
    Unrelated,
    Event(EventId),
}

use serde::Deserialize;

pub(crate) struct GitHubEventStore<'a> {
    pub(crate) token: &'a ProviderSecretText,
    pub(crate) repo: &'a str,
    pub(crate) placed: &'a nook_core::PlacedNamespace,
}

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
            .map_err(|error| Operation::RepositoryCheck.response_error(error))
    }
}

impl GitHubEventStore<'_> {
    fn github_tree_response(status: StatusCode, text: &str) -> Result<TreeDiscovery, NookError> {
        if status == StatusCode::NOT_FOUND {
            return Ok(TreeDiscovery::Missing);
        }
        if status == StatusCode::CONFLICT {
            GitHubTreeConflict::confirm_empty(text, Operation::TreeRead)?;
            return Ok(TreeDiscovery::EmptyRepository);
        }
        match status {
            success if success.is_success() => {}
            other => return Err(Operation::TreeRead.answered(other)),
        }

        let tree: GitTreeResponse = serde_json::from_str(text)
            .map_err(|error| Operation::TreeRead.response_error(error))?;
        tree.try_into()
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

impl TryFrom<GitTreeResponse> for TreeDiscovery {
    type Error = NookError;

    fn try_from(response: GitTreeResponse) -> Result<Self, Self::Error> {
        match response {
            GitTreeResponse {
                truncated: true, ..
            } => Err(Operation::TreeRead.protocol(ProtocolViolation::IncompleteListing)),
            GitTreeResponse {
                truncated: false,
                tree,
            } => Ok(Self::Loaded(tree)),
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubTreeConflict {
    message: TreeConflict,
}

impl GitHubTreeConflict {
    fn confirm_empty(text: &str, operation: Operation) -> Result<(), NookError> {
        let Self {
            message: TreeConflict::EmptyRepository,
        } = serde_json::from_str(text)
            .map_err(|error| operation.rejected(StatusCode::CONFLICT).failed(error))?;
        Ok(())
    }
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

/// Select only blobs directly under this log. Legacy case-insensitive
/// YAML extensions are accepted on reads, while writes use canonical paths.
struct EventDirectory {
    prefix: String,
}

impl From<&nook_core::PlacedNamespace> for EventDirectory {
    fn from(placed: &nook_core::PlacedNamespace) -> Self {
        Self {
            prefix: format!("{}/", placed.root()),
        }
    }
}

impl EventDirectory {
    fn classify(&self, entry: &GitTreeEntry) -> Result<TreeEvent, NookError> {
        let Some(name) = entry
            .path
            .strip_prefix(&self.prefix)
            .filter(|relative| entry.entry_type == EntryKind::Blob && !relative.contains('/'))
        else {
            return Ok(TreeEvent::Unrelated);
        };
        if let Some(extension) = Path::new(name).extension()
            && extension
                .to_str()
                .is_some_and(|name| name.parse::<EventExtension>().is_ok())
            && let Some(stem) = Path::new(name).file_stem()
            && let Some(digest) = stem.to_str()
            && GitHubEventStore::is_sha256_base64url_digest(digest)
        {
            return Ok(TreeEvent::Event(EventId::parse(&format!(
                "sha256u:{digest}"
            ))?));
        }
        Ok(TreeEvent::Unrelated)
    }

    fn event_ids(self, entries: &[GitTreeEntry]) -> Result<BTreeSet<EventId>, NookError> {
        let mut ids = BTreeSet::new();
        for entry in entries {
            if let TreeEvent::Event(id) = self.classify(entry)? {
                ids.insert(id);
            }
        }
        Ok(ids)
    }
}

struct NamespaceTree<'a> {
    entries: &'a [GitTreeEntry],
    kind: EventLogNamespaceKind,
}

impl NamespaceTree<'_> {
    /// Every namespace of one kind among the repository's blobs, each in
    /// the keyring folder that files it.
    fn namespaces(self) -> Vec<PlacedNamespace> {
        let Self { entries, kind } = self;
        let mut placed = Vec::new();
        for entry in entries {
            let EntryKind::Blob = entry.entry_type else {
                continue;
            };
            // Placement discovery considers every direct blob, including
            // files whose names would not enter an event inventory.
            match EventPath::try_from(entry.path.as_str()) {
                Ok(EventPath::File(file))
                    if EventLogNamespaceKind::from(file.namespace.location()) == kind =>
                {
                    placed.push(file.namespace);
                }
                Ok(EventPath::OutsideNamespace | EventPath::File(_))
                | Err(NamespaceError::Keyring(_) | NamespaceError::Store(_)) => {}
            }
        }
        placed.sort();
        placed.dedup();
        placed
    }
}

impl GitHubEventStore<'_> {
    /// Every namespace of one kind in a repository.
    async fn tree_entries(&self) -> Result<Vec<GitTreeEntry>, NookError> {
        GitHubRepository::prepared(self.token, self.repo)
            .tree_entries()
            .await
    }
}

/// One repository reached with this browser's token.
#[cfg_attr(test, derive(PartialEq, Eq))]
pub(crate) struct GitHubRepository<'a> {
    token: &'a ProviderSecretText,
    scope: GitHubRepositoryScope<'a>,
}

#[cfg_attr(test, derive(PartialEq, Eq))]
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

    fn path(&self) -> &str {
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
        Ok(NamespaceTree {
            entries: &self.tree_entries().await?,
            kind,
        }
        .namespaces())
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
            TreeDiscovery::Loaded(tree) => Ok(tree),
        }
    }
}

impl GitHubEventStore<'_> {
    async fn read_github_event(&self, event_id: &EventId) -> Result<RemoteEventRead, NookError> {
        // Both keyring and vault objects are immutable files within a
        // placed event directory. A repository root cannot name an event.
        let path = self.placed.event_path(event_id);
        let url = GitHubStorageClient::github_cache_bust_url(&format!(
            "https://api.github.com/repos/{}/contents/{path}",
            self.repo
        ));
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: &url,
            })
            .send()
            .await
            .map_err(|error| Operation::FileRead.transport(error))?;
        GitHubContentsResponse {
            status: response.status(),
            text: &Operation::FileRead.response_text(response).await?,
        }
        .try_into()
    }
}

impl EventStore for GitHubEventStore<'_> {
    /// The events in the namespace's folder of the default branch's tree.
    async fn event_ids(&self) -> Result<BTreeSet<EventId>, NookError> {
        EventDirectory::from(self.placed).event_ids(&self.tree_entries().await?)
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
    use nook_core::{
        AnswerDefect, NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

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
            malformed.map_err(|error| NookFailure::from(&error)),
            Err(NookFailure::Provider(ProviderFailure {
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
            malformed.map_err(|error| NookFailure::from(&error)),
            Err(NookFailure::Provider(ProviderFailure {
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
        let [entry] = tree.as_slice() else {
            anyhow::bail!("expected a single tree entry")
        };
        assert_eq!(entry.path, "event.yaml");
        assert_eq!(entry.entry_type, EntryKind::Blob);
        assert!(
            GitHubEventStore::github_tree_response(
                StatusCode::OK,
                r#"{"truncated":false,"tree":[{"path":"event.yaml","type":{"blob":null}}]}"#
            )
            .is_err()
        );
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
        let placed = nook_core::PlacedNamespace::vault(
            nook_core::KeyringId::parse("idn_abcdefghijk")?,
            nook_core::StoreId::parse("store_abcdefghijk")?,
        );
        let root = placed.root();
        let digest = "ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0";
        let other = "A".repeat(43);
        let invalid = format!("{}!", "A".repeat(42));
        let entries: Vec<GitTreeEntry> = serde_json::from_str(&format!(
            r#"[
            {{"path":"{root}/{digest}.YaMl","type":"blob"}},
            {{"path":"{root}/{other}.yaml","type":"tree"}},
            {{"path":"{root}/nested/{other}.yaml","type":"blob"}},
            {{"path":"{root}/{other}.json","type":"blob"}},
            {{"path":"{root}/{other}.yaml.bak","type":"blob"}},
            {{"path":"{root}/{invalid}.yaml","type":"blob"}},
            {{"path":"{root}/short.yaml","type":"blob"}},
            {{"path":"other/{other}.yaml","type":"blob"}}
        ]"#
        ))?;
        assert_eq!(
            EventDirectory::from(&placed).event_ids(&entries)?,
            BTreeSet::from([EventId::parse(&format!("sha256u:{digest}"))?])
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
        let vault = nook_core::PlacedNamespace::vault(keyring.clone(), store);
        let log = nook_core::PlacedNamespace::from(keyring.clone());
        let vault_root = vault.root();
        let keyring_root = log.root();
        let entries: Vec<GitTreeEntry> = serde_json::from_str(&format!(
            r#"[
                {{"path":"{vault_root}/{digest}.yaml","type":"blob"}},
                {{"path":"{keyring_root}/{digest}.yaml","type":"blob"}}
            ]"#
        ))?;
        let expected = BTreeSet::from([EventId::parse(&format!("sha256u:{digest}"))?]);
        assert_eq!(EventDirectory::from(&vault).event_ids(&entries)?, expected);
        assert_eq!(EventDirectory::from(&log).event_ids(&entries)?, expected);
        let other_vault = nook_core::PlacedNamespace::vault(
            keyring,
            nook_core::StoreId::parse("store_zyxwvutsrqp")?,
        );
        assert!(
            EventDirectory::from(&other_vault)
                .event_ids(&entries)?
                .is_empty()
        );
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
            NamespaceTree {
                entries: &entries,
                kind: EventLogNamespaceKind::Keyring,
            }
            .namespaces(),
            vec![
                nook_core::PlacedNamespace::from(first.clone()),
                nook_core::PlacedNamespace::from(second),
            ]
        );
        // A vault is listed in the keyring folder that files it; the old
        // flat layout is no namespace at all.
        assert_eq!(
            NamespaceTree {
                entries: &entries,
                kind: EventLogNamespaceKind::Vault,
            }
            .namespaces(),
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
        let token = ProviderSecretText::try_from("pat".to_owned())?;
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
        let token = ProviderSecretText::try_from("pat".to_owned())?;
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
