//! A restart cursor is a previously admitted inventory, not authorization.
//! Its only use is as a comparison base for the live default branch. The
//! manager seals it together with the matching Automerge inventory.
use super::{
    EventId, GitHubDiscovery, GitHubEventStore, GitHubRepository, GitSha, Inventory, NookError,
    ObservedListing, PlacedNamespace, Scope, Sha256Hex, VaultPlacement,
};
use crate::storage::ResumeEvidence;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Version {
    V1,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitHubCheckpoint {
    version: Version,
    target: Sha256Hex,
    commit: GitSha,
    tree: GitSha,
    // Ordered pairs permit strict duplicate rejection on decoding, unlike
    // a map deserializer which can silently replace an earlier value.
    entries: Vec<(EventId, GitSha)>,
}

impl Scope {
    fn checkpoint_target(&self, placed: &PlacedNamespace) -> Result<Sha256Hex, NookError> {
        if placed.location() != &self.location {
            return Err(NookError::CloudInventoryConflict);
        }
        // The endpoint selects the current default branch, not a cached
        // branch name. A rename cannot authorize another tree.
        let source = format!(
            "{}\ndefault-branch\n{}",
            self.repository.as_str().to_ascii_lowercase(),
            placed.root()
        );
        Ok(Sha256Hex::from_bytes(source.as_bytes()))
    }
}

impl GitHubDiscovery {
    pub(crate) fn revision(&self) -> ResumeEvidence<Sha256Hex> {
        match self {
            Self::Complete(observed)
                if !observed.inventory.blobs.is_empty()
                    && matches!(observed.inventory.placement, VaultPlacement::Filed(_)) =>
            {
                ResumeEvidence::Available(Sha256Hex::from_bytes(observed.commit.0.as_bytes()))
            }
            _ => ResumeEvidence::Cold,
        }
    }

    pub(crate) fn checkpoint(&self) -> Result<ResumeEvidence<GitHubCheckpoint>, NookError> {
        let Self::Complete(observed) = self else {
            return Ok(ResumeEvidence::Cold);
        };
        let VaultPlacement::Filed(placed) = &observed.inventory.placement else {
            return Ok(ResumeEvidence::Cold);
        };
        if observed.inventory.blobs.is_empty() {
            return Ok(ResumeEvidence::Cold);
        }
        Ok(ResumeEvidence::Available(GitHubCheckpoint {
            version: Version::V1,
            target: observed.scope.checkpoint_target(placed)?,
            commit: observed.commit.clone(),
            tree: observed.tree.clone(),
            entries: observed
                .inventory
                .blobs
                .iter()
                .map(|(id, sha)| (id.clone(), sha.clone()))
                .collect(),
        }))
    }

    pub(crate) fn restore(
        checkpoint: GitHubCheckpoint,
        store: &GitHubEventStore<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let scope = Scope::new(
            &GitHubRepository::prepared(store.token, store.repo),
            store.placed.location(),
        )?;
        if ids.is_empty()
            || checkpoint.target != scope.checkpoint_target(store.placed)?
            || !checkpoint.entries.iter().map(|(id, _)| id).eq(ids.iter())
        {
            return Err(NookError::CloudInventoryConflict);
        }
        // A restored cursor cannot be read, exported or published against
        // until discover() has authenticated the current branch head.
        Ok(Self::Stale(Box::new(ObservedListing {
            scope,
            commit: checkpoint.commit,
            tree: checkpoint.tree,
            inventory: Inventory {
                placement: VaultPlacement::Filed(store.placed.clone()),
                blobs: checkpoint.entries.into_iter().collect(),
            },
        })))
    }
}
