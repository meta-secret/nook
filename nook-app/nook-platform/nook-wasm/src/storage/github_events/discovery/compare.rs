//! GitHub's unpaginated comparison exposes at most 250 commits and 300
//! files. At the file limit completeness is unknowable. Rebuild against
//! the immutable target tree instead of accepting a prefix of changes.
use super::{
    EntryKind, File, FileMode, GitHubRepository, GitHubRequest, GitHubStorageClient, GitSha,
    Inventory, ListedFile, NookError, ObservedListing, Revision,
};
use crate::storage::provider_request::{InventoryError, ProviderRequestExt};
use nook_core::{GitHubObject, GitHubRequest as Operation};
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
            next = next.with_file(ListedFile {
                file: File {
                    mode: FileMode::Regular,
                    path: file.filename,
                    sha: file.sha,
                    kind: EntryKind::Blob,
                },
                location: &prior.scope.location,
            })?;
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
        let url = GitHubObject::Comparison {
            base: &prior.commit,
            head,
        }
        .endpoint(&prior.scope.repository)
        .map_err(InventoryError::Endpoint)?;
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: url.as_str(),
            })
            .send()
            .await
            .map_err(|error| Operation::CommitCompare.transport(error))?;
        match response.status() {
            StatusCode::OK => {
                let comparison: Comparison =
                    Self::bounded(Operation::CommitCompare, response).await?;
                comparison.apply(prior, head)
            }
            StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY => {
                Ok(ComparisonResult::Reconcile)
            }
            status => Err(Operation::CommitCompare.answered(status)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::github_events::discovery::Scope;
    use nook_core::ProviderSecretText;
    use nook_core::{EventId, KeyringId, PlacedNamespace};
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
                    sha: head.clone(),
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
        let placed = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?);
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let prior = ObservedListing {
            scope: Scope::new(&repo, placed.location())?,
            commit: GitSha::try_from("a".repeat(40))?,
            tree: GitSha::try_from("b".repeat(40))?,
            inventory: Inventory::from(placed.location()),
        };
        let head = GitSha::try_from("c".repeat(40))?;
        let id = EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?;
        let reply = || Comparison::addition(&prior, &head, &placed.event_path(&id));
        let ComparisonResult::Applied(updated) = reply().apply(&prior, &head)? else {
            anyhow::bail!("forward addition discarded")
        };
        assert!(updated.blobs.contains_key(&id));
        let mut mixed = reply();
        for path in [
            "meta-secret-nook/idn_abcdefghijk/log/events/notes.yaml",
            "meta-secret-nook/idn_abcdefghijk/log/events/notes.txt",
            "meta-secret-nook/idn_abcdefghijk /log/events/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.yaml",
            "meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/events/ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0.yaml",
            "README.md",
        ] {
            mixed.files.push(ChangedFile {
                filename: path.into(),
                status: Change::Added,
                sha: head.clone(),
            });
        }
        let ComparisonResult::Applied(filtered) = mixed.apply(&prior, &head)? else {
            anyhow::bail!("unrelated additions must not reject the comparison")
        };
        assert!(filtered.blobs == updated.blobs);
        let padded = Comparison::addition(
            &prior,
            &head,
            "meta-secret-nook/idn_abcdefghijk/log/events/ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0 .yaml",
        );
        assert!(matches!(
            padded.apply(&prior, &head),
            Err(NookError::CloudInventoryConflict)
        ));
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
    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    async fn resumed_keyring_accepts_a_peer_addition_via_compare_without_another_tree()
    -> anyhow::Result<()> {
        use super::super::{BranchCommit, GitCommit, GitHubDiscovery, GitHubDiscoveryRequest};
        use crate::storage::GitHubResume;
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        let placed = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?);
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let original = EventId::from_sha256_hex(&"ca".repeat(32))?;
        let peer = EventId::from_sha256_hex(&"db".repeat(32))?;
        let mut inventory = Inventory::from(placed.location());
        inventory
            .blobs
            .insert(original.clone(), GitSha::try_from("e".repeat(40))?);
        let prior = ObservedListing {
            scope: Scope::new(&repo, placed.location())?,
            commit: GitSha::try_from("a".repeat(40))?,
            tree: GitSha::try_from("b".repeat(40))?,
            inventory,
        };
        let tip = BranchCommit {
            sha: GitSha::try_from("c".repeat(40))?,
            commit: GitCommit {
                tree: Revision {
                    sha: GitSha::try_from("f".repeat(40))?,
                },
            },
        };
        let compare = Comparison::addition(&prior, &tip.sha, &placed.event_path(&peer));
        let uri = format!("/compare/{}...{}", "a".repeat(40), "c".repeat(40));
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "/commits?per_page=1&_=",
                &serde_json::to_string(&[tip])?,
            ),
            FetchRoute::ok("GET", &uri, &serde_json::to_string(&compare)?),
        ])?;
        let GitHubResume::Available(cursor) =
            GitHubDiscovery::Complete(Box::new(prior)).checkpoint()?
        else {
            anyhow::bail!("missing prior")
        };
        let mut restored = GitHubDiscovery::restore(
            cursor,
            &repo.store(&placed),
            &BTreeSet::from([original.clone()]),
        )?;
        let listing = repo
            .discover(GitHubDiscoveryRequest {
                location: placed.location(),
                discovery: &mut restored,
            })
            .await?;
        assert_eq!(listing.ids, BTreeSet::from([original, peer]));
        assert_eq!(stub.calls().len(), 2);
        Ok(())
    }
}
