//! GitHub's unpaginated comparison exposes at most 250 commits and 300
//! files. At the file limit completeness is unknowable. Rebuild against
//! the immutable target tree instead of accepting a prefix of changes.
use super::{
    File, GitHubRepository, GitHubRequest, GitHubStorageClient, GitSha, Inventory, NookError,
    ObservedListing, Revision,
};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct Comparison {
    status: Direction,
    ahead_by: usize,
    behind_by: usize,
    total_commits: usize,
    base_commit: Revision,
    merge_base_commit: Revision,
    commits: Vec<Revision>,
    files: Vec<ChangedFile>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
enum Direction {
    Ahead,
    Behind,
    Identical,
    Diverged,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct ChangedFile {
    filename: String,
    status: Change,
    sha: GitSha,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
enum Change {
    Added,
    Removed,
    Modified,
    Renamed,
    Copied,
    Changed,
    Unchanged,
}

pub(super) enum ComparisonResult {
    Applied(Inventory),
    Reconcile,
}

impl Comparison {
    fn apply(self, prior: &ObservedListing, head: &GitSha) -> Result<ComparisonResult, NookError> {
        if self.base_commit.sha != prior.commit {
            return Err(NookError::CloudInventoryConflict);
        }
        if !matches!(self.status, Direction::Ahead)
            || self.behind_by != 0
            || self.merge_base_commit.sha != prior.commit
            || self.files.len() >= 300
            || self.total_commits > 250
        {
            return Ok(ComparisonResult::Reconcile);
        }
        if self.total_commits == 0
            || self.commits.len() != self.total_commits
            || self.total_commits != self.ahead_by
            || self.commits.last().is_none_or(|commit| &commit.sha != head)
            || self.files.is_empty()
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let mut paths = BTreeSet::new();
        let mut next = prior.inventory.clone();
        for file in self.files {
            if !paths.insert(file.filename.clone()) {
                return Err(NookError::CloudInventoryConflict);
            }
            if !matches!(file.status, Change::Added) {
                return Ok(ComparisonResult::Reconcile);
            }
            next.insert(
                File {
                    mode: "100644".into(),
                    path: file.filename,
                    sha: file.sha,
                    kind: super::EntryKind::Blob,
                },
                &prior.scope.location,
            )?;
        }
        Ok(ComparisonResult::Applied(next))
    }
}

impl GitHubRepository<'_> {
    pub(super) async fn compare(
        &self,
        prior: &ObservedListing,
        head: &GitSha,
    ) -> Result<ComparisonResult, NookError> {
        let url = format!(
            "https://api.github.com/repos/{}/compare/{}...{}",
            self.path(),
            prior.commit.0,
            head.0
        );
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: &url,
            })
            .send()
            .await?;
        match response.status() {
            StatusCode::OK => {
                let comparison: Comparison = serde_json::from_slice(&response.bytes().await?)
                    .map_err(|_| NookError::GitHub("Invalid GitHub comparison.".into()))?;
                comparison.apply(prior, head)
            }
            StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY => {
                Ok(ComparisonResult::Reconcile)
            }
            status => Err(GitHubStorageClient::github_api_failure(
                status,
                format!("GitHub comparison failed: {status}"),
            )),
        }
    }
}
