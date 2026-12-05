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
                let comparison: Comparison = Self::bounded(response).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::github_events::discovery::Scope;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{EventId, IdentityId, PlacedNamespace};
    use wasm_bindgen_test::wasm_bindgen_test;

    impl Comparison {
        fn addition(prior: &ObservedListing, head: &GitSha, path: &str) -> Self {
            Self {
                status: Direction::Ahead,
                ahead_by: 1,
                behind_by: 0,
                total_commits: 1,
                base_commit: Revision {
                    sha: prior.commit.clone(),
                },
                merge_base_commit: Revision {
                    sha: prior.commit.clone(),
                },
                commits: vec![Revision { sha: head.clone() }],
                files: vec![ChangedFile {
                    filename: path.into(),
                    status: Change::Added,
                    sha: GitSha("d".repeat(40)),
                }],
            }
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
    fn only_complete_forward_comparisons_can_extend_an_inventory() -> anyhow::Result<()> {
        let placed = PlacedNamespace::identity_log(IdentityId::parse("idn_abcdefghijk")?);
        let token = WasmFixture::secret("pat")?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let prior = ObservedListing {
            scope: Scope::new(&repo, placed.location())?,
            commit: GitSha("a".repeat(40)),
            tree: GitSha("b".repeat(40)),
            inventory: Inventory::empty(placed.location()),
        };
        let head = GitSha("c".repeat(40));
        let id = EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?;
        let reply = || Comparison::addition(&prior, &head, &placed.event_path(&id));
        let ComparisonResult::Applied(updated) = reply().apply(&prior, &head)? else {
            anyhow::bail!("forward addition discarded")
        };
        assert!(updated.blobs.contains_key(&id));
        let mut wrong = reply();
        wrong.commits.clear();
        assert!(wrong.apply(&prior, &head).is_err());
        let mut truncated = reply();
        truncated.files.extend((1..300).map(|i| ChangedFile {
            filename: i.to_string(),
            status: Change::Added,
            sha: head.clone(),
        }));
        let mut divergent = reply();
        divergent.status = Direction::Diverged;
        let mut changed = reply();
        changed
            .files
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("missing comparison file"))?
            .status = Change::Modified;
        let mut removed = reply();
        removed
            .files
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("missing comparison file"))?
            .status = Change::Removed;
        let mut long = reply();
        long.total_commits = 251;
        for comparison in [truncated, divergent, changed, removed, long] {
            assert!(matches!(
                comparison.apply(&prior, &head)?,
                ComparisonResult::Reconcile
            ));
        }
        Ok(())
    }
}
