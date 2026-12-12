//! A restart cursor is a previously admitted inventory, not authorization.
//! Its only use is as a comparison base for the live default branch. The
//! manager seals it together with the matching Automerge inventory.
use super::{
    EventId, GitHubDiscovery, GitHubEventStore, GitHubRepository, GitSha, Inventory, NookError,
    ObservedListing, PlacedNamespace, Scope, Sha256Hex, VaultPlacement,
};
use crate::storage::ResumeEvidence;
use nook_app_common::{
    Current, Initial, MigrationError, ObjectId, ObjectVersion, VersionFamily, Versioned,
    VersionedObject,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// The sealed JSON cursor has always used the string tag "version":"V1".
// Bind that tag to its payload without adding an envelope or rewriting the cursor.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version")]
pub(crate) enum GitHubCheckpointVersions {
    V1(GitHubCheckpointV1),
}

pub(crate) type GitHubCheckpoint = Current<GitHubCheckpointVersions>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitHubCheckpointV1 {
    target: Sha256Hex,
    commit: GitSha,
    tree: GitSha,
    // Ordered pairs permit strict duplicate rejection on decoding, unlike
    // a map deserializer which can silently replace an earlier value.
    entries: Vec<(EventId, GitSha)>,
}

impl Versioned for GitHubCheckpointV1 {
    type Family = GitHubCheckpointVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

impl VersionFamily for GitHubCheckpointVersions {
    type History = Initial<GitHubCheckpointV1>;
    const ID: ObjectId = ObjectId::GitHubCheckpoint;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(payload) => VersionedObject::version_of(payload),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(payload) = self;
        Ok(payload)
    }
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

    pub(crate) fn checkpoint(&self) -> Result<ResumeEvidence<GitHubCheckpointVersions>, NookError> {
        let Self::Complete(observed) = self else {
            return Ok(ResumeEvidence::Cold);
        };
        let VaultPlacement::Filed(placed) = &observed.inventory.placement else {
            return Ok(ResumeEvidence::Cold);
        };
        if observed.inventory.blobs.is_empty() {
            return Ok(ResumeEvidence::Cold);
        }
        let checkpoint = GitHubCheckpoint {
            target: observed.scope.checkpoint_target(placed)?,
            commit: observed.commit.clone(),
            tree: observed.tree.clone(),
            entries: observed
                .inventory
                .blobs
                .iter()
                .map(|(id, sha)| (id.clone(), sha.clone()))
                .collect(),
        };
        Ok(ResumeEvidence::Available(GitHubCheckpointVersions::V1(
            checkpoint,
        )))
    }

    pub(crate) fn restore(
        checkpoint: GitHubCheckpointVersions,
        store: &GitHubEventStore<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<Self, NookError> {
        let checkpoint = checkpoint
            .curr()
            .map_err(|_| NookError::CloudInventoryConflict)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use nook_core::{IdentityId, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn restart_requires_exact_membership_repository_placement_and_a_fresh_probe()
    -> anyhow::Result<()> {
        let token = WasmFixture::secret("pat")?;
        let repo = GitHubRepository::prepared(&token, "owner/repo");
        let id = EventId::from_sha256_hex(&"ad".repeat(32))?;
        let ids = BTreeSet::from([id.clone()]);
        let place = PlacedNamespace::vault(
            IdentityId::parse("idn_abcdefghijk")?,
            StoreId::parse("store_abcdefghijk")?,
        );
        let store = repo.store(&place);
        let current = GitHubDiscovery::Complete(Box::new(ObservedListing {
            scope: Scope::new(&repo, place.location())?,
            commit: GitSha("a".repeat(40)),
            tree: GitSha("b".repeat(40)),
            inventory: Inventory {
                placement: VaultPlacement::Filed(place.clone()),
                blobs: [(id.clone(), GitSha("c".repeat(40)))].into(),
            },
        }));
        let ResumeEvidence::Available(snapshot) = current.checkpoint()? else {
            anyhow::bail!("missing checkpoint")
        };
        let encoded = serde_json::to_string(&snapshot)?;
        assert!(!encoded.contains(token.expose()));
        assert!(!encoded.contains(Sha256Hex::from_bytes(token.expose().as_bytes()).as_str()));
        let restored = GitHubDiscovery::restore(serde_json::from_str(&encoded)?, &store, &ids)?;
        assert!(matches!(restored, GitHubDiscovery::Stale(_)));
        assert!(matches!(restored.checkpoint()?, ResumeEvidence::Cold));
        assert!(matches!(restored.revision(), ResumeEvidence::Cold));
        assert!(
            GitHubDiscovery::restore(
                snapshot.clone(),
                &store,
                &BTreeSet::from([EventId::from_sha256_hex(&"ae".repeat(32))?])
            )
            .is_err()
        );
        let moved = PlacedNamespace::vault(
            IdentityId::parse("idn_zyxwvutsrqp")?,
            StoreId::parse("store_abcdefghijk")?,
        );
        assert!(GitHubDiscovery::restore(snapshot.clone(), &repo.store(&moved), &ids).is_err());
        let other = GitHubRepository::prepared(&token, "different/repo");
        assert!(GitHubDiscovery::restore(snapshot.clone(), &other.store(&place), &ids).is_err());
        let mut duplicate = snapshot.curr()?;
        duplicate.entries.push((id, GitSha("f".repeat(40))));
        assert!(
            GitHubDiscovery::restore(GitHubCheckpointVersions::V1(duplicate), &store, &ids)
                .is_err()
        );
        Ok(())
    }

    #[derive(Serialize)]
    enum WireTag {
        V1,
        V0,
        Unknown,
    }

    // The original cursor serialized its tag as a unit variant beside its fields.
    #[derive(Serialize)]
    struct StoredCursor {
        version: WireTag,
        target: Sha256Hex,
        commit: GitSha,
        tree: GitSha,
        entries: Vec<(EventId, GitSha)>,
    }

    #[test]
    fn sealed_v1_cursor_keeps_its_wire_shape_and_rejects_unknown_tags() -> anyhow::Result<()> {
        let mut original = StoredCursor {
            version: WireTag::V1,
            target: Sha256Hex::from_bytes(b"owner/repo"),
            commit: GitSha("a".repeat(40)),
            tree: GitSha("b".repeat(40)),
            entries: vec![(
                EventId::from_sha256_hex(&"ad".repeat(32))?,
                GitSha("c".repeat(40)),
            )],
        };
        let encoded = serde_json::to_vec(&original)?;
        let decoded: GitHubCheckpointVersions = serde_json::from_slice(&encoded)?;
        assert_eq!(decoded.version(), ObjectVersion::new(1));
        assert_eq!(serde_json::to_vec(&decoded)?, encoded);
        let current = decoded.curr()?;
        assert!(current.target == original.target);
        assert!(current.commit == original.commit);
        assert!(current.tree == original.tree);
        assert!(current.entries == original.entries);

        for tag in [WireTag::V0, WireTag::Unknown] {
            original.version = tag;
            let invalid = serde_json::to_vec(&original)?;
            assert!(serde_json::from_slice::<GitHubCheckpointVersions>(&invalid).is_err());
        }
        Ok(())
    }
}
