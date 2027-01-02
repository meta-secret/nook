//! GitHub additions can replace an existing path. Only add paths proven
//! absent at the guarded parent. Existing paths must match their pinned blob.
use super::super::{CheckedEventWrite, GitHubRepoResponse};
use super::{
    GitHubDiscovery, GitHubEventStore, GitHubRepository, GitHubRequest, GitHubStorageClient,
    GitSha, Inventory, NookError, ObservedListing, Revision, Scope,
};
use crate::storage::checked_event_write::ParsedLogEvent;
use crate::storage::provider_request::{InventoryError, ProviderRequestExt, ResponseError};
use crate::storage::remote_event::ConfirmedHistory;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use nook_core::VaultOperation;
use nook_core::{
    Base64EventDocument, EventId, EventLogLocation, EventStorageBytes, GitBlobChecksum,
    GitHubObject, VaultPlacement,
};
use nook_core::{GitHubRequest as Operation, ProtocolViolation};
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Write};

pub(crate) struct GitHubPublication<'a> {
    pub(crate) events: &'a [CheckedEventWrite<'a>],
    pub(crate) approved: &'a BTreeSet<EventId>,
    pub(crate) discovery: &'a mut GitHubDiscovery,
}

#[derive(Serialize)]
struct Addition {
    path: String,
    contents: Base64EventDocument,
    #[serde(skip)]
    boundary: CommitBoundary,
}
enum CommitBoundary {
    Independent,
    WithParent,
}

impl From<&CheckedEventWrite<'_>> for CommitBoundary {
    fn from(event: &CheckedEventWrite<'_>) -> Self {
        match event.parsed() {
            ParsedLogEvent::Vault(vault)
                if vault
                    .body
                    .operations
                    .iter()
                    .any(|op| matches!(op, VaultOperation::EpochCheckpoint { .. })) =>
            {
                Self::WithParent
            }
            ParsedLogEvent::Vault(_) | ParsedLogEvent::Keyring(_) => Self::Independent,
        }
    }
}
/// Count the serialized field without retaining another copy of an attachment.
#[derive(Default)]
struct CommitSize(usize);

impl Write for CommitSize {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 += data.len();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct CommitBatch<'a> {
    additions: &'a [Addition],
    remaining: &'a [Addition],
}

impl<'a> TryFrom<&'a [Addition]> for CommitBatch<'a> {
    type Error = NookError;

    // Native publication places a checkpoint directly after its trigger.
    // Never expose an intermediate commit with only the revocation.
    fn try_from(pending: &'a [Addition]) -> Result<Self, Self::Error> {
        let mut size = CommitSize::default();
        let mut count = 0;
        for file in pending.iter().take(200) {
            // The two JSON quotes count towards the existing 64-byte overhead.
            serde_json::to_writer(&mut size, &file.contents).map_err(NookError::JsonEncoding)?;
            size.0 += file.path.len() + 62;
            if size.0 > 16 * 1024 * 1024 {
                break;
            }
            count += 1;
        }
        while count > 0
            && pending
                .get(count)
                .is_some_and(|next| matches!(next.boundary, CommitBoundary::WithParent))
        {
            count -= 1;
        }
        if count == 0
            || pending
                .first()
                .is_none_or(|file| matches!(file.boundary, CommitBoundary::WithParent))
        {
            return Err(Operation::CommitCreate.protocol(ProtocolViolation::TransferBudgetExceeded));
        }
        let (additions, remaining) = pending.split_at(count);
        Ok(Self {
            additions,
            remaining,
        })
    }
}
/// Only an observed empty repository can use the contents endpoint. Every
/// other change is conditional on the last confirmed branch head.
enum BranchBase {
    Unborn,
    Pinned(Commit),
}

enum PublicationPlan<'a> {
    AlreadyPresent,
    Initialize {
        first: &'a Addition,
        remaining: &'a [Addition],
    },
    Append(PendingChanges<'a>),
}

struct PendingChanges<'a> {
    parent: Commit,
    remaining: &'a [Addition],
}

impl BranchBase {
    fn plan(self, additions: &[Addition]) -> Result<PublicationPlan<'_>, NookError> {
        let Some((first, remaining)) = additions.split_first() else {
            return Ok(PublicationPlan::AlreadyPresent);
        };
        match self {
            Self::Pinned(parent) => Ok(PublicationPlan::Append(PendingChanges {
                parent,
                remaining: additions,
            })),
            Self::Unborn
                if matches!(first.boundary, CommitBoundary::WithParent)
                    || remaining.first().is_some_and(|next| {
                        matches!(next.boundary, CommitBoundary::WithParent)
                    }) =>
            {
                Err(NookError::CloudInventoryConflict)
            }
            Self::Unborn => Ok(PublicationPlan::Initialize { first, remaining }),
        }
    }
}

#[derive(Serialize)]
struct Bootstrap<'a> {
    message: &'static str,
    content: &'a Base64EventDocument,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct Created {
    commit: InitialCommit,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct InitialCommit {
    sha: GitSha,
    tree: Revision,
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
#[cfg_attr(test, derive(Serialize))]
struct Answer {
    #[serde(default)]
    errors: Vec<ApiError>,
    data: Option<Data>,
}
#[derive(Deserialize, strum::EnumString)]
#[cfg_attr(test, derive(Serialize))]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(from = "String", rename_all = "SCREAMING_SNAKE_CASE")]
enum CommitRefusal {
    Unprocessable,
    StaleData,
    Conflict,
    Other,
}

impl From<String> for CommitRefusal {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Other)
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct ApiError {
    #[serde(rename = "type")]
    kind: Option<CommitRefusal>,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
#[serde(rename_all = "camelCase")]
struct Data {
    create_commit_on_branch: Option<ResultCommit>,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct ResultCommit {
    commit: Commit,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct Commit {
    oid: GitSha,
    tree: Tree,
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct Tree {
    oid: GitSha,
}
#[derive(Deserialize, strum::EnumString)]
#[cfg_attr(test, derive(Serialize))]
#[strum(serialize_all = "lowercase")]
#[serde(from = "String", rename_all = "lowercase")]
enum BlobEncoding {
    Base64,
    Other,
}

impl From<String> for BlobEncoding {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Other)
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct Blob {
    sha: GitSha,
    encoding: BlobEncoding,
    content: String,
}

impl Answer {
    fn confirmed(self, parent: &GitSha) -> Result<Commit, NookError> {
        if !self.errors.is_empty() {
            if self.errors.iter().all(|error| {
                matches!(
                    error.kind.as_ref(),
                    Some(
                        CommitRefusal::Unprocessable
                            | CommitRefusal::StaleData
                            | CommitRefusal::Conflict
                    )
                )
            }) {
                return Err(NookError::CloudInventoryConflict);
            }
            return Err(Operation::CommitCreate.protocol(ProtocolViolation::BranchUpdateRefused));
        }
        let Some(result) = self.data.and_then(|data| data.create_commit_on_branch) else {
            return Err(NookError::CloudInventoryConflict);
        };
        if &result.commit.oid == parent || result.commit.oid == result.commit.tree.oid {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(result.commit)
    }
}

struct PinnedPublication<'a> {
    inventory: &'a Inventory,
    request: &'a GitHubPublication<'a>,
}

impl GitHubEventStore<'_> {
    const MESSAGE: &'static str = "Append encrypted Nook events";
    const MUTATION: &'static str = "mutation Append($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid tree { oid } } } }";

    async fn create_root(&self, first: &Addition) -> Result<Commit, NookError> {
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
            .await
            .map_err(|error| Operation::FileWrite.transport(error))?;
        match response.status() {
            StatusCode::CREATED => {
                let created: Created = Operation::FileWrite.decode(response).await?;
                if !created.commit.parents.is_empty() {
                    return Err(NookError::CloudInventoryConflict);
                }
                Ok(Commit {
                    oid: created.commit.sha,
                    tree: Tree {
                        oid: created.commit.tree.sha,
                    },
                })
            }
            status => Err(Operation::FileWrite.answered(status)),
        }
    }

    async fn commit(&self, input: CommitInput<'_>) -> Result<Commit, NookError> {
        let parent = input.expected_head_oid;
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
            .await
            .map_err(|error| Operation::CommitCreate.transport(error))?;
        match response.status() {
            StatusCode::OK => Operation::CommitCreate
                .decode::<Answer>(response)
                .await?
                .confirmed(parent),
            status => Err(Operation::CommitCreate.answered(status)),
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
            .await
            .map_err(|error| Operation::RepositoryCheck.transport(error))?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(Operation::RepositoryCheck.answered(status));
        }
        let branch = Operation::RepositoryCheck
            .decode::<GitHubRepoResponse>(response)
            .await?
            .default_branch;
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

    async fn additions(&self, request: PinnedPublication<'_>) -> Result<Vec<Addition>, NookError> {
        let PinnedPublication { inventory, request } = request;
        if matches!(&inventory.placement,VaultPlacement::Filed(placed) if placed!=self.placed)
            || !inventory.blobs.keys().eq(request.approved.iter())
        {
            return Err(NookError::CloudInventoryConflict);
        }
        let mut additions = Vec::new();
        let mut seen = BTreeSet::new();
        for event in request.events {
            let id = event.event_id();
            match event.location() {
                location if location == self.placed.location() && seen.insert(id) => {}
                EventLogLocation::Vault(_) | EventLogLocation::Keyring(_) => {
                    return Err(NookError::CloudInventoryConflict);
                }
            }
            if let Some(sha) = inventory.blobs.get(id) {
                if event
                    .compare(&self.blob(sha).await?)
                    .map_err(InventoryError::Event)?
                    == nook_core::EventCopyComparison::Diverged
                {
                    return Err(NookError::CloudInventoryConflict);
                }
            } else {
                additions.push(Addition {
                    // The checked write already binds this ID to its body
                    // and location. Only render it at publication.
                    path: self.placed.event_path(id),
                    contents: event.storage().into(),
                    boundary: event.into(),
                });
            }
        }
        Ok(additions)
    }

    pub(crate) async fn publish_events(
        &self,
        request: GitHubPublication<'_>,
    ) -> Result<ConfirmedHistory, NookError> {
        let confirmation = self.pending_publication(&request);
        let scope = Scope::new(
            &GitHubRepository::prepared(self.token, self.repo),
            self.placed.location(),
        )?;
        let empty = Inventory::from(&scope.location);
        let (inventory, head) = match &*request.discovery {
            GitHubDiscovery::Complete(old) if old.scope == scope => (
                &old.inventory,
                BranchBase::Pinned(Commit {
                    oid: old.commit.clone(),
                    tree: Tree {
                        oid: old.tree.clone(),
                    },
                }),
            ),
            GitHubDiscovery::Empty(saved) if **saved == scope => (&empty, BranchBase::Unborn),
            _ => return Err(NookError::CloudInventoryConflict),
        };
        let additions = self
            .additions(PinnedPublication {
                inventory,
                request: &request,
            })
            .await?;
        let pending = match head.plan(&additions)? {
            PublicationPlan::AlreadyPresent => {
                return confirmation.confirm(inventory.blobs.keys().cloned().collect());
            }
            PublicationPlan::Initialize { first, remaining } => PendingChanges {
                parent: self.create_root(first).await?,
                remaining,
            },
            PublicationPlan::Append(pending) => pending,
        };
        let PendingChanges {
            mut parent,
            mut remaining,
        } = pending;
        if !remaining.is_empty() {
            let name = self.default_branch(&scope).await?;
            while !remaining.is_empty() {
                let batch = CommitBatch::try_from(remaining)?;
                parent = self
                    .commit(CommitInput {
                        branch: Branch {
                            repository_name_with_owner: self.repo,
                            branch_name: &name,
                        },
                        expected_head_oid: &parent.oid,
                        file_changes: Changes {
                            additions: batch.additions,
                        },
                        message: Message {
                            headline: Self::MESSAGE,
                        },
                    })
                    .await?;
                remaining = batch.remaining;
            }
        }
        // Advance only after every conditional commit was confirmed. Never
        // predict a branch tip for a partial or ambiguous publication.
        let mut blobs = inventory.blobs.clone();
        for event in request.events {
            blobs
                .entry(event.event_id().clone())
                .or_insert_with(|| GitBlobChecksum::from(event.storage()).into());
        }
        let confirmed = confirmation.confirm(blobs.keys().cloned().collect())?;
        *request.discovery = GitHubDiscovery::Complete(Box::new(ObservedListing {
            scope,
            commit: parent.oid,
            tree: parent.tree.oid,
            inventory: Inventory {
                placement: VaultPlacement::Filed(self.placed.clone()),
                blobs,
            },
        }));
        Ok(confirmed)
    }
    pub(super) async fn blob(&self, sha: &GitSha) -> Result<EventStorageBytes, NookError> {
        let repository = Url::parse(&format!("https://api.github.com/repos/{}", self.repo))
            .map_err(|error| {
                Operation::RepositoryCheck.response_error(ResponseError::Repository(error))
            })?;
        let url = GitHubObject::Blob(sha)
            .endpoint(&repository)
            .map_err(InventoryError::Endpoint)?;
        let response = GitHubStorageClient::new(self.token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: url.as_str(),
            })
            .send()
            .await
            .map_err(|error| Operation::BlobRead.transport(error))?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(Operation::BlobRead.answered(status));
        }
        let blob: Blob = GitHubRepository::bounded(Operation::BlobRead, response).await?;
        if blob.sha != *sha || !matches!(blob.encoding, BlobEncoding::Base64) {
            return Err(NookError::CloudInventoryConflict);
        }
        let bytes: EventStorageBytes = STANDARD
            .decode(blob.content.replace(['\r', '\n'], ""))
            .map_err(|error| Operation::BlobRead.response_error(error))?
            .into();
        if GitSha::from(GitBlobChecksum::from(&bytes)) != *sha {
            return Err(NookError::CloudInventoryConflict);
        }
        Ok(bytes)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::super::{BranchCommit, GitCommit, GitHubDiscoveryRequest};
    use super::*;
    use crate::storage::checked_event_write::tests::EventFixture;
    use crate::storage::fetch_stub::{FetchRoute, FetchStub};
    use crate::storage::{GitHubResume, ResumeRevision};
    use nook_core::ProviderSecretText;
    use nook_core::{
        CloudInventory, CloudInventoryUpdate, KeyringId, PlacedNamespace, Sha256Hex, StoreId,
    };
    use nook_core::{NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest};
    use std::collections::BTreeMap;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Workspace {
        placed: PlacedNamespace,
        event: EventFixture,
    }

    impl Workspace {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                placed: PlacedNamespace::vault(
                    KeyringId::parse("idn_abcdefghijk")?,
                    StoreId::parse("store_testtoken11")?,
                ),
                event: EventFixture::new()?,
            })
        }

        fn observed(
            &self,
            repo: &GitHubRepository<'_>,
            blobs: BTreeMap<EventId, GitSha>,
        ) -> anyhow::Result<GitHubDiscovery> {
            Ok(GitHubDiscovery::Complete(Box::new(ObservedListing {
                scope: Scope::new(repo, self.placed.location())?,
                commit: GitSha::try_from("a".repeat(40))?,
                tree: GitSha::try_from("b".repeat(40))?,
                inventory: Inventory {
                    placement: VaultPlacement::Filed(self.placed.clone()),
                    blobs,
                },
            })))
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
    async fn an_existing_event_is_compared_at_the_pinned_blob_and_never_replaced()
    -> anyhow::Result<()> {
        let work = Workspace::new()?;
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let sha = GitSha::from(GitBlobChecksum::from(&EventStorageBytes::from(
            work.event.bytes.clone(),
        )));
        let mut discovery =
            work.observed(&repo, [(work.event.event_id.clone(), sha.clone())].into())?;
        let approved = BTreeSet::from([work.event.event_id.clone()]);
        let route = |bytes: &[u8]| -> anyhow::Result<FetchRoute> {
            Ok(FetchRoute::ok(
                "GET",
                GitHubObject::Blob(&sha)
                    .endpoint(&Url::parse("https://api.github.com")?)?
                    .path(),
                &serde_json::to_string(&Blob {
                    sha: sha.clone(),
                    encoding: BlobEncoding::Base64,
                    content: STANDARD.encode(bytes),
                })?,
            ))
        };
        let stub = FetchStub::install(vec![route(b"wrong")?, route(&work.event.bytes)?])?;
        let events = [work.event.checked(work.placed.location())?];
        let store = repo.store(&work.placed);
        assert!(matches!(
            store
                .publish_events(GitHubPublication {
                    events: &events,
                    approved: &approved,
                    discovery: &mut discovery
                })
                .await,
            Err(NookError::CloudInventoryConflict)
        ));
        let confirmed = store
            .publish_events(GitHubPublication {
                events: &events,
                approved: &approved,
                discovery: &mut discovery,
            })
            .await?;
        let elsewhere = PlacedNamespace::vault(
            KeyringId::parse("idn_abcdefghijl")?,
            StoreId::parse("store_testtoken11")?,
        );
        let unrelated = CloudInventory::default().observe(CloudInventoryUpdate {
            scope: &Sha256Hex::from_bytes(b"github:owner/repo:"),
            placement: &elsewhere,
            ids: &approved,
        })?;
        let Err(conflict) = confirmed.reconcile(unrelated) else {
            anyhow::bail!("unrelated inventory was reconciled")
        };
        assert!(conflict.is_publication_conflict());
        assert_eq!(
            NookFailure::from(&conflict),
            NookFailure::Vault(nook_core::VaultFailure::CloudInventoryConflict)
        );
        assert_eq!(stub.calls().len(), 2);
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
    async fn stale_branch_and_wrong_authorization_cannot_fall_back_to_a_contents_write()
    -> anyhow::Result<()> {
        let work = Workspace::new()?;
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let mut discovery = work.observed(&repo, BTreeMap::new())?;
        let refused = Answer {
            errors: vec![ApiError {
                kind: Some(CommitRefusal::Unprocessable),
            }],
            data: None,
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "/repos/owner/repo?_=",
                &serde_json::to_string(&GitHubRepoResponse {
                    default_branch: "main".into(),
                })?,
            ),
            FetchRoute::ok("POST", "/graphql", &serde_json::to_string(&refused)?),
        ])?;
        let events = [work.event.checked(work.placed.location())?];
        let replacement = ProviderSecretText::try_from("different".to_owned())?;
        let other = GitHubRepository::prepared(&replacement, "owner/repo");
        for candidate in [&other, &repo] {
            assert!(matches!(
                candidate
                    .store(&work.placed)
                    .publish_events(GitHubPublication {
                        events: &events,
                        approved: &BTreeSet::new(),
                        discovery: &mut discovery
                    })
                    .await,
                Err(NookError::CloudInventoryConflict)
            ));
        }
        assert_eq!(stub.calls().len(), 2);
        assert_eq!(
            stub.calls().last().map(String::as_str),
            Some("POST https://api.github.com/graphql")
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
    fn commit_splits_keep_epoch_pairs_together() -> anyhow::Result<()> {
        let mut changes = (0..201)
            .map(|i| Addition {
                path: i.to_string(),
                contents: Base64EventDocument::from(&EventStorageBytes::from(Vec::new())),
                boundary: CommitBoundary::Independent,
            })
            .collect::<Vec<_>>();
        changes
            .last_mut()
            .ok_or_else(|| anyhow::anyhow!("missing addition"))?
            .boundary = CommitBoundary::WithParent;
        let CommitBatch {
            additions: first,
            remaining: last,
        } = CommitBatch::try_from(changes.as_slice())?;
        assert_eq!(first.len(), 199);
        assert_eq!(CommitBatch::try_from(last)?.additions.len(), 2);
        assert!(
            CommitBatch::try_from(
                last.get(1..)
                    .ok_or_else(|| anyhow::anyhow!("missing checkpoint"))?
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
    async fn immediate_restart_after_a_guarded_save_requires_only_a_tip_probe() -> anyhow::Result<()>
    {
        let work = Workspace::new()?;
        let token = ProviderSecretText::try_from("pat".to_owned())?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let store = repo.store(&work.placed);
        let mut discovery = work.observed(&repo, BTreeMap::new())?;
        let head = GitSha::try_from("c".repeat(40))?;
        let tree = GitSha::try_from("d".repeat(40))?;
        let answer = Answer {
            errors: Vec::new(),
            data: Some(Data {
                create_commit_on_branch: Some(ResultCommit {
                    commit: Commit {
                        oid: head.clone(),
                        tree: Tree { oid: tree.clone() },
                    },
                }),
            }),
        };
        let observed = BranchCommit {
            sha: head,
            commit: GitCommit {
                tree: Revision { sha: tree },
            },
        };
        let stub = FetchStub::install(vec![
            FetchRoute::ok(
                "GET",
                "/repos/owner/repo?_=",
                &serde_json::to_string(&GitHubRepoResponse {
                    default_branch: "renamed".into(),
                })?,
            ),
            FetchRoute::ok("POST", "/graphql", &serde_json::to_string(&answer)?),
            FetchRoute::failing("GET", "/commits?", 401),
            FetchRoute::ok("GET", "/commits?", &serde_json::to_string(&[observed])?),
        ])?;
        store
            .publish_events(GitHubPublication {
                events: &[work.event.checked(work.placed.location())?],
                approved: &BTreeSet::new(),
                discovery: &mut discovery,
            })
            .await?;
        let ids = BTreeSet::from([work.event.event_id.clone()]);
        let GitHubResume::Available(cursor) = discovery.checkpoint()? else {
            anyhow::bail!("missing publication cursor")
        };
        let mut restarted = GitHubDiscovery::restore(cursor, &store, &ids)?;
        assert!(restarted.read(&store, &work.event.event_id).await.is_err());
        let Err(rejection) = repo
            .discover(GitHubDiscoveryRequest {
                location: work.placed.location(),
                discovery: &mut restarted,
            })
            .await
        else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::DefaultBranch),
                cause: ProviderFailureCause::Answered(StatusCode::UNAUTHORIZED.into()),
            })
        );
        assert!(matches!(restarted.revision(), ResumeRevision::Cold));
        let current = repo
            .discover(GitHubDiscoveryRequest {
                location: work.placed.location(),
                discovery: &mut restarted,
            })
            .await?;
        assert_eq!(current.ids, ids);
        assert!(restarted.revision() == discovery.revision());
        assert_eq!(stub.calls().len(), 4);
        Ok(())
    }
}
