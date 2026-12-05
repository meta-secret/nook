//! GitHub additions can replace an existing path. Only add paths proven
//! absent at the guarded parent. Existing paths must match their pinned blob.
use super::super::{CheckedEventWrite, GitHubRepoResponse};
use super::{
    GitHubDiscovery, GitHubEventStore, GitHubRepository, GitHubRequest, GitHubStorageClient,
    GitSha, Inventory, NookError, Revision, Scope,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use nook_core::{EventId, VaultPlacement};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) struct GitHubPublication<'a> {
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) discovery: &'a mut GitHubDiscovery,
}

#[derive(Serialize)]
struct Addition {
    path: String,
    contents: String,
}
#[derive(Serialize)]
struct Bootstrap<'a> {
    message: &'static str,
    content: &'a str,
}
#[derive(Deserialize)]
struct Created {
    commit: InitialCommit,
}
#[derive(Deserialize)]
struct InitialCommit {
    sha: GitSha,
    parents: Vec<Revision>,
}
#[derive(Serialize)]
struct Mutation<'a> {
    query: &'static str,
    variables: Variables<'a>,
}
#[derive(Serialize)]
struct Variables<'a> {
    input: CommitInput<'a>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommitInput<'a> {
    branch: Branch<'a>,
    expected_head_oid: &'a GitSha,
    file_changes: Changes<'a>,
    message: Message,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Branch<'a> {
    repository_name_with_owner: &'a str,
    branch_name: &'a str,
}
#[derive(Serialize)]
struct Changes<'a> {
    additions: &'a [Addition],
}
#[derive(Serialize)]
struct Message {
    headline: &'static str,
}
#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    errors: Vec<ApiError>,
    data: Option<Data>,
}
#[derive(Deserialize)]
struct ApiError {
    #[serde(rename = "type")]
    kind: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    create_commit_on_branch: Option<ResultCommit>,
}
#[derive(Deserialize)]
struct ResultCommit {
    commit: Commit,
}
#[derive(Deserialize)]
struct Commit {
    oid: GitSha,
    tree: Tree,
}
#[derive(Deserialize)]
struct Tree {
    oid: GitSha,
}
#[derive(Deserialize)]
struct Blob {
    sha: GitSha,
    encoding: String,
    content: String,
}

impl Answer {
    fn confirmed(self, parent: &GitSha) -> Result<GitSha, NookError> {
        if !self.errors.is_empty() {
            if self.errors.iter().all(|error| {
                matches!(
                    error.kind.as_deref(),
                    Some("UNPROCESSABLE" | "STALE_DATA" | "CONFLICT")
                )
            }) {
                return Err(NookError::CloudInventoryConflict);
            }
            return Err(NookError::GitHub(
                "GitHub refused the branch update.".into(),
            ));
        }
        let Some(result) = self.data.and_then(|data| data.create_commit_on_branch) else {
            return Err(NookError::CloudInventoryConflict);
        };
        if &result.commit.oid == parent || result.commit.oid == result.commit.tree.oid {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(result.commit.oid)
    }
}

impl GitHubEventStore<'_> {
    const MESSAGE: &'static str = "Append encrypted Nook events";
    const MUTATION: &'static str = "mutation Append($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid tree { oid } } } }";

    async fn create_root(&self, first: &Addition) -> Result<GitSha, NookError> {
        let url = format!(
            "https://api.github.com/repos/{}/contents/{}",
            self.repo, first.path
        );
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::PUT,
                url: &url,
            })
            .json(&Bootstrap {
                message: Self::MESSAGE,
                content: &first.contents,
            })
            .send()
            .await?;
        match response.status() {
            StatusCode::CREATED => {
                let created: Created = response.json().await?;
                if !created.commit.parents.is_empty() {
                    return Err(NookError::CloudInventoryConflict);
                }
                Ok(created.commit.sha)
            }
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY => {
                Err(NookError::CloudInventoryConflict)
            }
            status => Err(GitHubStorageClient::github_api_failure(
                status,
                format!("GitHub initial commit failed: {status}"),
            )),
        }
    }

    async fn commit(
        &self,
        branch: Branch<'_>,
        parent: &GitSha,
        additions: &[Addition],
    ) -> Result<GitSha, NookError> {
        let input = CommitInput {
            branch,
            expected_head_oid: parent,
            file_changes: Changes { additions },
            message: Message {
                headline: Self::MESSAGE,
            },
        };
        let mutation = Mutation {
            query: Self::MUTATION,
            variables: Variables { input },
        };
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::POST,
                url: "https://api.github.com/graphql",
            })
            .json(&mutation)
            .send()
            .await?;
        match response.status() {
            StatusCode::OK => response.json::<Answer>().await?.confirmed(parent),
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY => {
                Err(NookError::CloudInventoryConflict)
            }
            status => Err(GitHubStorageClient::github_api_failure(
                status,
                format!("GitHub update failed: {status}"),
            )),
        }
    }

    async fn default_branch(&self, scope: &Scope) -> Result<String, NookError> {
        let url = GitHubStorageClient::github_cache_bust_url(scope.repository.as_str());
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: &url,
            })
            .send()
            .await?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(GitHubStorageClient::github_api_failure(
                status,
                format!("GitHub repository lookup failed: {status}"),
            ));
        }
        let branch = response.json::<GitHubRepoResponse>().await?.default_branch;
        if branch.starts_with("refs/")
            || branch.contains("..")
            || branch.contains("@{")
            || branch.ends_with('.')
            || branch.split('/').any(|part| {
                part.is_empty() || part.starts_with('.') || part.strip_suffix(".lock").is_some()
            })
            || branch
                .chars()
                .any(|c| c.is_control() || " ~^:?*[\\".contains(c))
        {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(branch)
    }

    async fn additions(
        &self,
        inventory: &Inventory,
        request: &GitHubPublication<'_>,
    ) -> Result<Vec<Addition>, NookError> {
        if matches!(&inventory.placement,VaultPlacement::Filed(placed) if placed!=self.placed)
            || !inventory.blobs.keys().eq(request.approved.iter())
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let mut additions = Vec::new();
        let mut seen = BTreeSet::new();
        for event in request.events {
            let id = event.event_id();
            let path = self.placed.event_path(id);
            if event.location() != self.placed.location()
                || !seen.insert(id)
                || self.placed.event_id_from_path(&path).as_ref() != Some(id)
            {
                return Err(NookError::CloudInventoryConflict);
            }
            if let Some(sha) = inventory.blobs.get(id) {
                if self.blob(sha).await? != event.bytes() {
                    return Err(NookError::CloudInventoryConflict);
                }
            } else {
                additions.push(Addition {
                    path,
                    contents: STANDARD.encode(event.bytes()),
                });
            }
        }
        Ok(additions)
    }

    pub(crate) async fn publish_events(
        &self,
        request: GitHubPublication<'_>,
    ) -> Result<(), NookError> {
        let scope = Scope::new(
            &GitHubRepository::prepared(self.token, self.repo),
            self.placed.location(),
        )?;
        let empty = Inventory::empty(&scope.location);
        let (inventory, head) = match &*request.discovery {
            GitHubDiscovery::Complete(old) if old.scope == scope => {
                (&old.inventory, Some(old.commit.clone()))
            }
            GitHubDiscovery::Empty(saved) if **saved == scope => (&empty, None),
            _ => return Err(NookError::CloudInventoryConflict),
        };
        let additions = self.additions(inventory, &request).await?;
        let mut pending = additions.as_slice();
        let mut parent = match (head, pending.split_first()) {
            (_, None) => return Ok(()),
            (Some(sha), _) => sha,
            (None, Some((first, rest))) => {
                pending = rest;
                self.create_root(first).await?
            }
        };
        if pending.is_empty() {
            return Ok(());
        }
        let name = self.default_branch(&scope).await?;
        while !pending.is_empty() {
            let mut size = 0;
            let count = pending
                .iter()
                .take(200)
                .take_while(|file| {
                    size += file.contents.len() + file.path.len() + 64;
                    size <= 16 * 1024 * 1024
                })
                .count();
            if count == 0 {
                return Err(NookError::GitHub(
                    "GitHub event exceeds the upload budget.".into(),
                ));
            }
            let (batch, rest) = pending.split_at(count);
            parent = self
                .commit(
                    Branch {
                        repository_name_with_owner: self.repo,
                        branch_name: &name,
                    },
                    &parent,
                    batch,
                )
                .await?;
            pending = rest;
        }
        Ok(())
    }
    pub(super) async fn blob(&self, sha: &GitSha) -> Result<Vec<u8>, NookError> {
        let url = format!(
            "https://api.github.com/repos/{}/git/blobs/{}",
            self.repo, sha.0
        );
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: &url,
            })
            .send()
            .await?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(GitHubStorageClient::github_api_failure(
                status,
                format!("GitHub blob read failed: {status}"),
            ));
        }
        let blob: Blob = GitHubRepository::bounded(response).await?;
        if blob.sha != *sha || blob.encoding != "base64" {
            return Err(NookError::CloudInventoryConflict);
        }
        STANDARD
            .decode(blob.content.replace(['\r', '\n'], ""))
            .map_err(|_| NookError::CloudInventoryConflict)
    }
}
