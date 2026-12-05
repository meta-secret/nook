//! One complete placement and event listing for the manager's current connection.
//! A fresh authenticated tip read is required even on a cache hit. The manager
//! drops discovery on credential replacement. No credential is stored here.

use std::collections::BTreeSet;
use std::mem;

use nook_core::{
    EventId, EventLogLocation, EventLogNamespaceKind, PlacedNamespace, VaultPlacement,
};
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;

use super::{
    GitHubEventStore, GitHubRepository, GitHubTreeConflict, GitTreeEntry, GitTreeResponse,
};
use crate::NookError;
use crate::storage::github::{GitHubRequest, GitHubStorageClient};

pub(crate) struct GitHubDiscoveryRequest<'a> {
    pub(crate) location: &'a EventLogLocation,
    pub(crate) discovery: &'a mut GitHubDiscovery,
}

#[derive(Clone)]
pub(crate) struct GitHubListing {
    pub(crate) placement: VaultPlacement,
    pub(crate) ids: BTreeSet<EventId>,
}

impl GitHubListing {
    fn from_entries(
        location: &EventLogLocation,
        entries: &[GitTreeEntry],
    ) -> Result<Self, NookError> {
        let placement = match location {
            EventLogLocation::Identity(identity) => {
                VaultPlacement::Filed(PlacedNamespace::identity_log(identity.clone()))
            }
            EventLogLocation::Vault(store) => VaultPlacement::of(
                store,
                GitHubEventStore::namespaces_from_tree(entries, EventLogNamespaceKind::Vault),
            )?,
        };
        let ids = match &placement {
            VaultPlacement::Unfiled => BTreeSet::new(),
            VaultPlacement::Filed(placed) => {
                GitHubEventStore::parsed_event_ids(entries, &placed.root())?
            }
        };
        Ok(Self { placement, ids })
    }
}

#[derive(Clone, Default)]
pub(crate) enum GitHubDiscovery {
    #[default]
    Cold,
    Complete(Box<ObservedListing>),
}

#[derive(Clone)]
pub(crate) struct ObservedListing {
    repository: Url,
    location: EventLogLocation,
    tree: TreeSha,
    listing: GitHubListing,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(try_from = "String")]
struct TreeSha(String);

impl TryFrom<String> for TreeSha {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.len() {
            40 if value.bytes().all(|byte| byte.is_ascii_hexdigit()) => Ok(Self(value)),
            _ => Err("Invalid GitHub tree SHA"),
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct BranchCommit {
    commit: GitCommit,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitCommit {
    tree: TreeRef,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct TreeRef {
    sha: TreeSha,
}

type PinnedTree = GitTreeResponse<TreeRef>;

enum DefaultBranch {
    Empty,
    Tree(TreeSha),
}

impl DefaultBranch {
    fn decode(status: StatusCode, text: &str) -> Result<Self, NookError> {
        match status {
            StatusCode::OK => {
                let [head]: [BranchCommit; 1] = serde_json::from_str(text).map_err(|_| {
                    NookError::GitHub("Invalid GitHub default branch response.".into())
                })?;
                Ok(Self::Tree(head.commit.tree.sha))
            }
            StatusCode::CONFLICT
                if serde_json::from_str::<GitHubTreeConflict>(text)
                    .is_ok_and(|body| body.message == "Git Repository is empty.") =>
            {
                Ok(Self::Empty)
            }
            StatusCode::NOT_FOUND => Err(NookError::GitHubRepositoryNotFound),
            _ => Err(GitHubStorageClient::github_api_failure(
                status,
                format!("Failed to read GitHub default branch: {status}"),
            )),
        }
    }
}

impl GitHubRepository<'_> {
    /// List commits defaults to the current default branch and returns a root
    /// tree SHA without downloading a commit diff. Cache only a matching tree.
    pub(crate) async fn discover(
        &self,
        request: GitHubDiscoveryRequest<'_>,
    ) -> Result<GitHubListing, NookError> {
        let GitHubDiscoveryRequest {
            location,
            discovery,
        } = request;
        let previous = mem::take(discovery);
        let repository = Url::parse(&format!("https://api.github.com/repos/{}", self.path()))
            .map_err(|_| NookError::GitHub("Invalid repository URL.".into()))?;
        let client = GitHubStorageClient::new(self.token)?;
        let tip =
            GitHubStorageClient::github_cache_bust_url(&format!("{repository}/commits?per_page=1"));
        let response = client
            .call(GitHubRequest {
                method: Method::GET,
                url: &tip,
            })
            .send()
            .await?;
        let DefaultBranch::Tree(tree) =
            DefaultBranch::decode(response.status(), &response.text().await?)?
        else {
            return GitHubListing::from_entries(location, &[]);
        };
        if let GitHubDiscovery::Complete(observed) = &previous
            && observed.repository == repository
            && observed.location == *location
            && observed.tree == tree
        {
            let listing = observed.listing.clone();
            *discovery = previous;
            return Ok(listing);
        }

        let tree_url = format!("{repository}/git/trees/{}?recursive=1", tree.0);
        let response = client
            .call(GitHubRequest {
                method: Method::GET,
                url: &tree_url,
            })
            .send()
            .await?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(GitHubStorageClient::github_api_failure(
                status,
                format!("Failed to read pinned GitHub tree: {status}"),
            ));
        }
        let pinned: PinnedTree = serde_json::from_slice(&response.bytes().await?)
            .map_err(|_| NookError::GitHub("Invalid GitHub tree response.".into()))?;
        if pinned.metadata.sha != tree {
            return Err(NookError::GitHub(
                "GitHub returned a different tree.".into(),
            ));
        }
        let listing = GitHubListing::from_entries(location, &pinned.complete()?.tree)?;
        *discovery = GitHubDiscovery::Complete(Box::new(ObservedListing {
            repository,
            location: location.clone(),
            tree,
            listing: listing.clone(),
        }));
        Ok(listing)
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
    fn default_branch_requires_one_full_object_id() -> anyhow::Result<()> {
        for invalid in [
            "main".to_owned(),
            "x".repeat(40),
            "a".repeat(39),
            "../".repeat(14),
        ] {
            assert!(TreeSha::try_from(invalid.clone()).is_err());
            assert!(serde_json::from_str::<TreeSha>(&serde_json::to_string(&invalid)?).is_err());
        }
        for body in ["[]", "[{}]", "not-json"] {
            assert!(DefaultBranch::decode(StatusCode::OK, body).is_err());
        }
        assert!(DefaultBranch::decode(StatusCode::CONFLICT, "{}").is_err());
        assert!(matches!(
            DefaultBranch::decode(StatusCode::UNAUTHORIZED, ""),
            Err(NookError::GitHubTokenRejected)
        ));
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    mod browser {
        use super::*;
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::test_fixtures::WasmFixture;
        use nook_core::{IdentityId, StoreId};

        struct Revision {
            sha: TreeSha,
            placed: PlacedNamespace,
            id: EventId,
        }

        impl Revision {
            fn original() -> anyhow::Result<Self> {
                Ok(Self {
                    sha: TreeSha("a".repeat(40)),
                    placed: PlacedNamespace::vault(
                        IdentityId::parse("idn_abcdefghijk")?,
                        StoreId::parse("store_abcdefghijk")?,
                    ),
                    id: EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?,
                })
            }

            fn tip(&self) -> anyhow::Result<FetchRoute> {
                let head = BranchCommit {
                    commit: GitCommit {
                        tree: TreeRef {
                            sha: self.sha.clone(),
                        },
                    },
                };
                Ok(FetchRoute::ok(
                    "GET",
                    "/commits?per_page=1&_=",
                    &serde_json::to_string(&[head])?,
                ))
            }

            fn tree(&self) -> PinnedTree {
                PinnedTree {
                    metadata: TreeRef {
                        sha: self.sha.clone(),
                    },
                    tree: vec![GitTreeEntry {
                        path: self.placed.event_path(&self.id),
                        entry_type: "blob".to_owned(),
                    }],
                    truncated: false,
                }
            }

            fn route(&self, reply: &PinnedTree) -> anyhow::Result<FetchRoute> {
                Ok(FetchRoute::ok(
                    "GET",
                    &format!("/git/trees/{}?recursive=1", self.sha.0),
                    &serde_json::to_string(reply)?,
                ))
            }

            fn request<'a>(
                &'a self,
                discovery: &'a mut GitHubDiscovery,
            ) -> GitHubDiscoveryRequest<'a> {
                GitHubDiscoveryRequest {
                    location: self.placed.location(),
                    discovery,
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
        async fn unchanged_tips_reuse_one_tree_and_resets_replace_placement_and_ids()
        -> anyhow::Result<()> {
            let first = Revision::original()?;
            let moved = Revision {
                sha: TreeSha("b".repeat(40)),
                placed: PlacedNamespace::vault(
                    IdentityId::parse("idn_zyxwvutsrqp")?,
                    StoreId::parse("store_abcdefghijk")?,
                ),
                id: EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?,
            };
            let stub = FetchStub::install(vec![
                first.tip()?,
                first.route(&first.tree())?,
                first.tip()?,
                moved.tip()?,
                moved.route(&moved.tree())?,
                first.tip()?,
                first.route(&first.tree())?,
            ])?;
            let token = WasmFixture::secret("pat")?;
            let repository = GitHubRepository::prepared(&token, "owner/repo");
            let mut discovery = GitHubDiscovery::default();
            for revision in [&first, &first, &moved, &first] {
                let listing = repository.discover(first.request(&mut discovery)).await?;
                assert_eq!(
                    listing.placement,
                    VaultPlacement::Filed(revision.placed.clone())
                );
                assert_eq!(listing.ids, BTreeSet::from([revision.id.clone()]));
            }
            assert_eq!(stub.calls().len(), 7);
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
        async fn same_sha_cannot_reuse_another_repository_or_log() -> anyhow::Result<()> {
            let first = Revision::original()?;
            let stub = FetchStub::install(vec![
                first.tip()?,
                first.route(&first.tree())?,
                first.tip()?,
                first.route(&first.tree())?,
                first.tip()?,
                first.route(&first.tree())?,
            ])?;
            let token = WasmFixture::secret("pat")?;
            let repository = GitHubRepository::prepared(&token, "owner/repo");
            let other = GitHubRepository::prepared(&token, "other/repo");
            let mut discovery = GitHubDiscovery::default();
            repository.discover(first.request(&mut discovery)).await?;
            other.discover(first.request(&mut discovery)).await?;
            let identity = first.placed.identity().clone();
            let listing = other
                .discover(GitHubDiscoveryRequest {
                    location: &EventLogLocation::Identity(identity.clone()),
                    discovery: &mut discovery,
                })
                .await?;
            assert_eq!(
                listing.placement,
                VaultPlacement::Filed(PlacedNamespace::identity_log(identity))
            );
            assert!(listing.ids.is_empty());
            assert_eq!(stub.calls().len(), 6);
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
        async fn incomplete_or_ambiguous_replies_never_seed_a_warm_listing() -> anyhow::Result<()> {
            let first = Revision::original()?;
            let mut truncated = first.tree();
            truncated.truncated = true;
            let mut mismatch = first.tree();
            mismatch.metadata.sha = TreeSha("b".repeat(40));
            let mut ambiguous = first.tree();
            let other = PlacedNamespace::vault(
                IdentityId::parse("idn_zyxwvutsrqp")?,
                StoreId::parse("store_abcdefghijk")?,
            );
            ambiguous.tree.push(GitTreeEntry {
                path: other.event_path(&first.id),
                entry_type: "blob".to_owned(),
            });
            let stub = FetchStub::install(vec![
                first.tip()?,
                first.route(&first.tree())?,
                FetchRoute::failing("GET", "/commits?", 403),
                first.tip()?,
                first.route(&truncated)?,
                first.tip()?,
                first.route(&mismatch)?,
                first.tip()?,
                first.route(&ambiguous)?,
                first.tip()?,
                FetchRoute::failing("GET", "/git/trees/", 404),
                first.tip()?,
                first.route(&first.tree())?,
            ])?;
            let token = WasmFixture::secret("pat")?;
            let repository = GitHubRepository::prepared(&token, "owner/repo");
            let mut discovery = GitHubDiscovery::default();
            repository.discover(first.request(&mut discovery)).await?;
            for _ in 0..5 {
                assert!(
                    repository
                        .discover(first.request(&mut discovery))
                        .await
                        .is_err()
                );
                assert!(matches!(discovery, GitHubDiscovery::Cold));
            }
            let listing = repository.discover(first.request(&mut discovery)).await?;
            assert_eq!(listing.ids, BTreeSet::from([first.id]));
            assert_eq!(stub.calls().len(), 13);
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
        async fn empty_repository_does_not_hide_a_later_legacy_write() -> anyhow::Result<()> {
            let first = Revision::original()?;
            let empty = GitHubTreeConflict {
                message: "Git Repository is empty.".to_owned(),
            };
            let stub = FetchStub::install(vec![
                FetchRoute {
                    body: serde_json::to_string(&empty)?,
                    ..FetchRoute::failing("GET", "/commits?", 409)
                },
                first.tip()?,
                first.route(&first.tree())?,
            ])?;
            let token = WasmFixture::secret("pat")?;
            let repository = GitHubRepository::prepared(&token, "owner/repo");
            let mut discovery = GitHubDiscovery::default();
            let listing = repository.discover(first.request(&mut discovery)).await?;
            assert_eq!(listing.placement, VaultPlacement::Unfiled);
            assert!(listing.ids.is_empty());
            assert!(matches!(discovery, GitHubDiscovery::Cold));
            let listing = repository.discover(first.request(&mut discovery)).await?;
            assert_eq!(listing.ids, BTreeSet::from([first.id]));
            assert_eq!(stub.calls().len(), 3);
            Ok(())
        }
    }
}
