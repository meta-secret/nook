//! Cache an authenticated default-branch revision per namespace. Ordinary
//! changes use a pinned comparison. Only a cold start or an unprovable
//! comparison needs a complete tree, always pinned to the observed SHA.
mod checkpoint;
pub(crate) use checkpoint::{GitHubCheckpoint, GitHubCheckpointVersions};
mod compare;
mod publication;

use super::{
    EntryKind, FileMode, GitHubEventStore, GitHubRepository, GitHubTreeConflict, RemoteEventRead,
};
use crate::storage::checked_event_write::{
    CheckedEventWrite, CheckedEventWriteRequest, EventWriteProvider,
};
use crate::storage::github::{GitHubRequest, GitHubStorageClient};
use crate::storage::provider_request::{InventoryError, ProviderRequestExt, ResponseError};
use crate::{NookDatabase, NookError};
use compare::ComparisonResult;
use futures_util::{StreamExt, TryStreamExt, stream};
use nook_core::{
    CredentialGeneration, GitBlobChecksum, GitHubObject, GitObjectId as GitSha, LocalEventBytes,
};
use nook_core::{
    EventFile, EventId, EventLogLocation, EventPath, NamespaceError, PlacedNamespace, Sha256Hex,
    VaultPlacement,
};
use nook_core::{GitHubRequest as Operation, ProtocolViolation};
use nook_core::{GithubRepoName, LocalEventWrite};
pub(crate) use publication::GitHubPublication;
use reqwest::Response;
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::mem;

pub(crate) struct GitHubDiscoveryRequest<'a> {
    pub(crate) location: &'a EventLogLocation,
    pub(crate) discovery: &'a mut GitHubDiscovery,
}

#[derive(Clone)]
pub(crate) struct GitHubListing {
    pub(crate) placement: VaultPlacement,
    pub(crate) ids: BTreeSet<EventId>,
}

#[derive(Clone, Default)]
pub(crate) enum GitHubDiscovery {
    #[default]
    Cold,
    Empty(Box<Scope>),
    Complete(Box<ObservedListing>),
    Stale(Box<ObservedListing>),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    repository: Url,
    location: EventLogLocation,
    generation: CredentialGeneration,
}

impl Scope {
    fn new(
        repository: &GitHubRepository<'_>,
        location: &EventLogLocation,
    ) -> Result<Self, NookError> {
        const INVALID: NookError = NookError::CloudInventoryConflict;
        let (owner, name) = repository.path().split_once('/').ok_or(INVALID)?;
        if owner.is_empty()
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || GithubRepoName::parse(name)?.as_str() != name
        {
            return Err(INVALID);
        }
        let url = Url::parse(&format!(
            "https://api.github.com/repos/{}",
            repository.path()
        ))
        .map_err(|error| {
            Operation::RepositoryCheck.response_error(ResponseError::Repository(error))
        })?;
        Ok(Self {
            repository: url,
            location: location.clone(),
            generation: CredentialGeneration::from(repository.token),
        })
    }
}

#[derive(Clone)]
pub(crate) struct ObservedListing {
    scope: Scope,
    commit: GitSha,
    tree: GitSha,
    inventory: Inventory,
}

#[derive(Clone)]
struct Inventory {
    placement: VaultPlacement,
    blobs: BTreeMap<EventId, GitSha>,
}

impl From<&EventLogLocation> for Inventory {
    fn from(location: &EventLogLocation) -> Self {
        let placement = match location {
            EventLogLocation::Keyring(id) => {
                VaultPlacement::Filed(PlacedNamespace::from(id.clone()))
            }
            EventLogLocation::Vault(_) => VaultPlacement::Unfiled,
        };
        Self {
            placement,
            blobs: BTreeMap::new(),
        }
    }
}
impl From<&Inventory> for GitHubListing {
    fn from(inventory: &Inventory) -> Self {
        Self {
            placement: inventory.placement.clone(),
            ids: inventory.blobs.keys().cloned().collect(),
        }
    }
}

struct ListedFile<'a> {
    file: File,
    location: &'a EventLogLocation,
}

impl Inventory {
    #[must_use = "the updated inventory must include every accepted file"]
    fn with_file(mut self, listed: ListedFile<'_>) -> Result<Self, NookError> {
        let ListedFile { file, location } = listed;
        let candidate = match EventPath::try_from(file.path.as_str()) {
            Ok(EventPath::File(candidate)) if candidate.namespace.location() == location => {
                candidate
            }
            Ok(EventPath::OutsideNamespace | EventPath::File(_))
            | Err(NamespaceError::Keyring(_) | NamespaceError::Store(_)) => return Ok(self),
        };
        let id = match EventFile::from(&candidate) {
            EventFile::Event(id) => id,
            EventFile::Other | EventFile::InvalidDigest(_) => return Ok(self),
        };
        let placed = candidate.namespace;
        match file.mode {
            FileMode::Regular | FileMode::Executable => {}
            FileMode::Other => return Err(NookError::CloudInventoryConflict),
        }
        match file.kind {
            EntryKind::Blob if file.path == placed.event_path(&id) => {}
            EntryKind::Blob | EntryKind::Tree | EntryKind::Commit => {
                return Err(NookError::CloudInventoryConflict);
            }
        }
        match &self.placement {
            VaultPlacement::Filed(old) if old != &placed => {
                return Err(NookError::CloudInventoryConflict);
            }
            VaultPlacement::Unfiled | VaultPlacement::Filed(_) => {}
        }
        match self.blobs.insert(id, file.sha) {
            Some(_) => Err(NookError::CloudInventoryConflict),
            None => {
                self.placement = VaultPlacement::Filed(placed);
                Ok(self)
            }
        }
    }

    // A newly advertised name may already exist locally (another provider
    // or a pending upload). The manager would otherwise skip its read.
    async fn verify_intersections(
        &self,
        repo: &GitHubRepository<'_>,
        prior: Option<&ObservedListing>,
    ) -> Result<(), NookError> {
        let VaultPlacement::Filed(placed) = &self.placement else {
            return Ok(());
        };
        let store = &repo.store(placed);
        let added = self
            .blobs
            .iter()
            .filter(|(id, _)| prior.is_none_or(|old| !old.inventory.blobs.contains_key(*id)));
        stream::iter(added)
            .map(|(id, sha)| async move {
                if let LocalEventBytes::Stored(bytes) =
                    NookDatabase::local_event_bytes(placed.location(), id).await?
                    && GitSha::from(GitBlobChecksum::from(&bytes)) != *sha
                {
                    let local = CheckedEventWrite::try_from(CheckedEventWriteRequest {
                        bytes: Cow::Owned(bytes),
                        event_id: id,
                        location: placed.location(),
                        provider: EventWriteProvider::GitHub,
                    })?;
                    if local
                        .compare(&store.blob(sha).await?)
                        .map_err(InventoryError::Event)?
                        == nook_core::EventCopyComparison::Diverged
                    {
                        return Err(NookError::CloudInventoryConflict);
                    }
                }
                Ok::<(), NookError>(())
            })
            .buffer_unordered(8)
            .try_for_each(|()| async { Ok(()) })
            .await
    }

    fn check(&self, prior: &Self) -> Result<(), NookError> {
        if prior
            .blobs
            .iter()
            .any(|(id, sha)| self.blobs.get(id) != Some(sha))
            || matches!(&prior.placement, VaultPlacement::Filed(_))
                && self.placement != prior.placement
        {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct BranchCommit {
    sha: GitSha,
    commit: GitCommit,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitCommit {
    tree: Revision,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct Revision {
    sha: GitSha,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct PinnedTree {
    sha: GitSha,
    tree: Vec<File>,
    truncated: bool,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct File {
    mode: FileMode,
    path: String,
    sha: GitSha,
    #[serde(rename = "type")]
    kind: EntryKind,
}

enum DefaultBranch {
    Empty,
    Tip(BranchCommit),
}

impl DefaultBranch {
    fn decode(status: StatusCode, text: &str) -> Result<Self, NookError> {
        match status {
            StatusCode::OK => {
                let [head]: [BranchCommit; 1] = serde_json::from_str(text)
                    .map_err(|error| Operation::DefaultBranch.response_error(error))?;
                Ok(Self::Tip(head))
            }
            StatusCode::CONFLICT => {
                GitHubTreeConflict::confirm_empty(text, Operation::DefaultBranch)?;
                Ok(Self::Empty)
            }
            StatusCode::NOT_FOUND => Err(Operation::RepositoryCheck.answered(status)),
            _ => Err(Operation::DefaultBranch.answered(status)),
        }
    }
}

impl GitHubRepository<'_> {
    async fn bounded<T: DeserializeOwned>(
        operation: Operation,
        response: Response,
    ) -> Result<T, NookError> {
        const MAX_RESPONSE: usize = 24 * 1024 * 1024;
        let mut body = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream
            .try_next()
            .await
            .map_err(|error| operation.response_error(error))?
        {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                return Err(operation.protocol(ProtocolViolation::TransferBudgetExceeded));
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|error| operation.response_error(error))
    }

    async fn pinned(&self, scope: &Scope, tree: &GitSha) -> Result<Inventory, NookError> {
        let url = GitHubObject::RecursiveTree(tree)
            .endpoint(&scope.repository)
            .map_err(InventoryError::Endpoint)?;
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: url.as_str(),
            })
            .send()
            .await
            .map_err(|error| Operation::TreeRead.transport(error))?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(Operation::TreeRead.answered(status));
        }
        let pinned: PinnedTree = Self::bounded(Operation::TreeRead, response).await?;
        if pinned.sha != *tree || pinned.truncated {
            return Err(NookError::CloudInventoryConflict);
        }
        let mut inventory = Inventory::from(&scope.location);
        for file in pinned.tree {
            inventory = inventory.with_file(ListedFile {
                file,
                location: &scope.location,
            })?;
        }
        Ok(inventory)
    }

    pub(crate) async fn discover(
        &self,
        request: GitHubDiscoveryRequest<'_>,
    ) -> Result<GitHubListing, NookError> {
        let GitHubDiscoveryRequest {
            location,
            discovery,
        } = request;
        *discovery = match mem::take(discovery) {
            GitHubDiscovery::Complete(old) | GitHubDiscovery::Stale(old) => {
                GitHubDiscovery::Stale(old)
            }
            _ => GitHubDiscovery::Cold,
        };
        let scope = Scope::new(self, location)?;
        let url = GitHubStorageClient::github_cache_bust_url(&format!(
            "{}/commits?per_page=1",
            scope.repository
        ));
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: &url,
            })
            .send()
            .await
            .map_err(|error| Operation::DefaultBranch.transport(error))?;
        let prior = match &*discovery {
            GitHubDiscovery::Stale(old) if old.scope == scope => Some(old.as_ref()),
            _ => None,
        };
        let DefaultBranch::Tip(head) = DefaultBranch::decode(
            response.status(),
            &Operation::DefaultBranch.response_text(response).await?,
        )?
        else {
            if prior.is_some() {
                return Err(NookError::CloudInventoryConflict);
            }
            *discovery = GitHubDiscovery::Empty(Box::new(scope));
            return Ok(GitHubListing::from(&Inventory::from(location)));
        };
        let tree = head.commit.tree.sha;
        let inventory = match prior {
            Some(old) if old.tree == tree => old.inventory.clone(),
            Some(old) if old.commit == head.sha => return Err(NookError::CloudInventoryConflict),
            Some(old) => match self.compare(old, &head.sha).await? {
                ComparisonResult::Applied(updated) => updated,
                ComparisonResult::Reconcile => {
                    let current = self.pinned(&scope, &tree).await?;
                    current.check(&old.inventory)?;
                    current
                }
            },
            None => self.pinned(&scope, &tree).await?,
        };
        if prior.is_none_or(|old| old.tree != tree) {
            inventory.verify_intersections(self, prior).await?;
        }
        let listing = GitHubListing::from(&inventory);
        *discovery = GitHubDiscovery::Complete(Box::new(ObservedListing {
            scope,
            commit: head.sha,
            tree,
            inventory,
        }));
        Ok(listing)
    }
}

impl GitHubDiscovery {
    pub(crate) async fn read(
        &self,
        store: &GitHubEventStore<'_>,
        id: &EventId,
    ) -> Result<RemoteEventRead, NookError> {
        let Self::Complete(observed) = self else {
            return Err(NookError::CloudInventoryConflict);
        };
        if observed.scope
            != Scope::new(
                &GitHubRepository::prepared(store.token, store.repo),
                store.placed.location(),
            )?
            || !matches!(&observed.inventory.placement,VaultPlacement::Filed(placed) if placed==store.placed)
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let sha = observed
            .inventory
            .blobs
            .get(id)
            .ok_or(NookError::CloudInventoryConflict)?;
        Ok(RemoteEventRead::Retrieved(store.blob(sha).await?))
    }

    pub(super) async fn read_all(
        &self,
        store: &GitHubEventStore<'_>,
    ) -> Result<Vec<LocalEventWrite>, NookError> {
        let Self::Complete(observed) = self else {
            return Err(NookError::CloudInventoryConflict);
        };
        if !matches!(&observed.inventory.placement,VaultPlacement::Filed(placed) if placed==store.placed)
        {
            return Err(NookError::CloudInventoryConflict);
        }
        stream::iter(&observed.inventory.blobs)
            .map(|(id, sha)| async move {
                Ok::<_, NookError>(LocalEventWrite {
                    event_id: id.clone(),
                    bytes: store.blob(sha).await?,
                })
            })
            .buffered(8)
            .try_collect()
            .await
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
    fn default_branch_requires_one_full_object_id() -> anyhow::Result<()> {
        for invalid in [
            "main".to_owned(),
            "x".repeat(40),
            "a".repeat(39),
            "../".repeat(14),
        ] {
            assert!(matches!(
                GitSha::try_from(invalid.clone()),
                Err(nook_core::InvalidGitObjectId)
            ));
            assert!(serde_json::from_str::<GitSha>(&serde_json::to_string(&invalid)?).is_err());
        }
        for body in ["[]", "[{}]", "not-json"] {
            assert!(DefaultBranch::decode(StatusCode::OK, body).is_err());
        }
        let Err(conflict) = DefaultBranch::decode(StatusCode::CONFLICT, "{}") else {
            anyhow::bail!("malformed conflict response was accepted")
        };
        assert_eq!(
            NookFailure::from(&conflict),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::DefaultBranch),
                cause: ProviderFailureCause::Answered(StatusCode::CONFLICT.into()),
            })
        );
        let Err(rejection) = DefaultBranch::decode(StatusCode::UNAUTHORIZED, "") else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::DefaultBranch),
                cause: ProviderFailureCause::Answered(StatusCode::UNAUTHORIZED.into()),
            })
        );
        Ok(())
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-wasm-tests"))]
    mod browser {
        use super::*;
        use crate::storage::GitHubResume;
        use crate::storage::fetch_stub::{FetchRoute, FetchStub};
        use crate::storage::github_events::TreeConflict;
        use nook_core::ProviderSecretText;
        use nook_core::{KeyringId, StoreId};

        #[derive(Clone, Copy)]
        struct TreeRoute<'a> {
            repository: &'a str,
            reply: &'a PinnedTree,
        }

        struct Revision {
            sha: GitSha,
            placed: PlacedNamespace,
            id: EventId,
        }

        impl Revision {
            const PRIMARY: &str = "owner/repo";
            const OTHER: &str = "other/repo";

            fn original() -> anyhow::Result<Self> {
                Ok(Self {
                    sha: GitSha::try_from("a".repeat(40))?,
                    placed: PlacedNamespace::vault(
                        KeyringId::parse("idn_abcdefghijk")?,
                        StoreId::parse("store_abcdefghijk")?,
                    ),
                    id: EventId::parse("sha256u:ej6ZESIzRFVmd4iZqrvM3e7_ABEiM0RVZneImaq7zN0")?,
                })
            }
        }
        impl TryFrom<&Revision> for FetchRoute {
            type Error = serde_json::Error;
            fn try_from(revision: &Revision) -> Result<Self, Self::Error> {
                let head = BranchCommit {
                    sha: revision.sha.clone(),
                    commit: GitCommit {
                        tree: super::super::Revision {
                            sha: revision.sha.clone(),
                        },
                    },
                };
                Ok(FetchRoute::ok(
                    "GET",
                    "/commits?per_page=1&_=",
                    &serde_json::to_string(&[head])?,
                ))
            }
        }
        impl TryFrom<&Revision> for PinnedTree {
            type Error = <GitSha as TryFrom<String>>::Error;
            fn try_from(revision: &Revision) -> Result<Self, Self::Error> {
                Ok(Self {
                    sha: revision.sha.clone(),
                    tree: vec![File {
                        path: revision.placed.event_path(&revision.id),
                        kind: EntryKind::Blob,
                        sha: GitSha::try_from("f".repeat(40))?,
                        mode: FileMode::Regular,
                    }],
                    truncated: false,
                })
            }
        }
        impl Revision {
            fn route(&self, route: TreeRoute<'_>) -> anyhow::Result<FetchRoute> {
                let TreeRoute { repository, reply } = route;
                let root = Url::parse(&format!("https://api.github.com/repos/{repository}"))?;
                Ok(FetchRoute::ok(
                    "GET",
                    GitHubObject::RecursiveTree(&self.sha)
                        .endpoint(&root)?
                        .as_str(),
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
        async fn unchanged_tips_reuse_one_tree_and_repeated_resets_cannot_replace_placement()
        -> anyhow::Result<()> {
            let first = Revision::original()?;
            let moved = Revision {
                sha: GitSha::try_from("b".repeat(40))?,
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_zyxwvutsrqp")?,
                    StoreId::parse("store_abcdefghijk")?,
                ),
                id: EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?,
            };
            let stub = FetchStub::install(vec![
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
                FetchRoute::try_from(&first)?,
                FetchRoute::try_from(&moved)?,
                FetchRoute::failing("GET", "/compare/", 404),
                moved.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&moved)?,
                })?,
                FetchRoute::try_from(&moved)?,
                FetchRoute::failing("GET", "/compare/", 404),
                moved.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&moved)?,
                })?,
            ])?;
            let token = ProviderSecretText::try_from("pat".to_owned())?;
            let repository = GitHubRepository::prepared(&token, Revision::PRIMARY);
            let mut discovery = GitHubDiscovery::default();
            for revision in [&first, &first] {
                let listing = repository.discover(first.request(&mut discovery)).await?;
                assert_eq!(
                    listing.placement,
                    VaultPlacement::Filed(revision.placed.clone())
                );
                assert_eq!(listing.ids, BTreeSet::from([revision.id.clone()]));
                let GitHubResume::Available(base) = discovery.checkpoint()? else {
                    anyhow::bail!("missing restart base")
                };
                discovery =
                    GitHubDiscovery::restore(base, &repository.store(&first.placed), &listing.ids)?;
            }
            for _ in 0..2 {
                assert!(matches!(
                    repository.discover(first.request(&mut discovery)).await,
                    Err(NookError::CloudInventoryConflict)
                ));
                assert!(matches!(discovery, GitHubDiscovery::Stale(_)));
            }
            assert_eq!(stub.calls().len(), 9);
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
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::OTHER,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::OTHER,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
            ])?;
            let token = ProviderSecretText::try_from("pat".to_owned())?;
            let repository = GitHubRepository::prepared(&token, Revision::PRIMARY);
            let other = GitHubRepository::prepared(&token, Revision::OTHER);
            let mut discovery = GitHubDiscovery::default();
            repository.discover(first.request(&mut discovery)).await?;
            other.discover(first.request(&mut discovery)).await?;
            let keyring = first.placed.keyring().clone();
            let listing = other
                .discover(GitHubDiscoveryRequest {
                    location: &EventLogLocation::Keyring(keyring.clone()),
                    discovery: &mut discovery,
                })
                .await?;
            assert_eq!(
                listing.placement,
                VaultPlacement::Filed(PlacedNamespace::from(keyring))
            );
            assert!(listing.ids.is_empty());
            let calls = stub.calls();
            assert_eq!(calls.len(), 6);
            for (pair, path) in
                calls
                    .chunks_exact(2)
                    .zip([Revision::PRIMARY, Revision::OTHER, Revision::OTHER])
            {
                let [tip, tree] = pair else {
                    anyhow::bail!("expected a tip and its pinned tree")
                };
                let prefix = format!("GET https://api.github.com/repos/{path}");
                assert!(tip.starts_with(&format!("{prefix}/commits?per_page=1&_=")));
                assert_eq!(
                    tree,
                    &format!("{prefix}/git/trees/{}?recursive=1", "a".repeat(40))
                );
            }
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
            let mut truncated = PinnedTree::try_from(&first)?;
            truncated.truncated = true;
            let mut mismatch = PinnedTree::try_from(&first)?;
            mismatch.sha = GitSha::try_from("b".repeat(40))?;
            let mut ambiguous = PinnedTree::try_from(&first)?;
            let other = PlacedNamespace::vault(
                KeyringId::parse("idn_zyxwvutsrqp")?,
                StoreId::parse("store_abcdefghijk")?,
            );
            ambiguous.tree.push(File {
                path: other.event_path(&first.id),
                kind: EntryKind::Blob,
                sha: GitSha::try_from("f".repeat(40))?,
                mode: FileMode::Regular,
            });
            let stub = FetchStub::install(vec![
                FetchRoute::failing("GET", "/commits?", 403),
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &truncated,
                })?,
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &mismatch,
                })?,
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &ambiguous,
                })?,
                FetchRoute::try_from(&first)?,
                FetchRoute::failing("GET", "/git/trees/", 404),
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
            ])?;
            let token = ProviderSecretText::try_from("pat".to_owned())?;
            let repository = GitHubRepository::prepared(&token, Revision::PRIMARY);
            let mut discovery = GitHubDiscovery::default();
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
            assert_eq!(stub.calls().len(), 11);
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
                message: TreeConflict::EmptyRepository,
            };
            let stub = FetchStub::install(vec![
                FetchRoute {
                    body: serde_json::to_string(&empty)?,
                    ..FetchRoute::failing("GET", "/commits?", 409)
                },
                FetchRoute::try_from(&first)?,
                first.route(TreeRoute {
                    repository: Revision::PRIMARY,
                    reply: &PinnedTree::try_from(&first)?,
                })?,
            ])?;
            let token = ProviderSecretText::try_from("pat".to_owned())?;
            let repository = GitHubRepository::prepared(&token, Revision::PRIMARY);
            let mut discovery = GitHubDiscovery::default();
            let listing = repository.discover(first.request(&mut discovery)).await?;
            assert_eq!(listing.placement, VaultPlacement::Unfiled);
            assert!(listing.ids.is_empty());
            assert!(matches!(discovery, GitHubDiscovery::Empty(_)));
            let listing = repository.discover(first.request(&mut discovery)).await?;
            assert_eq!(listing.ids, BTreeSet::from([first.id]));
            assert_eq!(stub.calls().len(), 3);
            Ok(())
        }
    }
}
