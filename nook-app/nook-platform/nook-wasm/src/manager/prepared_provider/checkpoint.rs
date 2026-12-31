//! Device-encrypted restart material is a starting position for one live
//! provider query. It cannot add events to either signed graph.
use crate::storage::cloud_floor::{CloudCheckpoint, CloudFloor};
use crate::storage::drive_events::{DriveCheckpoint, DriveDiscovery};
use crate::storage::github_events::{GitHubCheckpointVersions, GitHubDiscovery};
use crate::storage::icloud::{ICloudCheckpoint, ICloudDiscovery};
use crate::storage::{DriveResume, GitHubResume, ICloudResume, ResumeRevision};
use crate::{NookDatabase, NookError};
use nook_core::{
    AppKey, CloudInventory, CloudInventoryCheckpoint, CloudInventorySave, EventId,
    EventLogLocation, KeyringControlState, Sha256Hex, VaultMetaGraphProjection, VaultMetaState,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restart {
    pub(super) membership: CloudInventoryCheckpoint,
    pub(super) cursor: Cursor,
    pub(super) revision: Sha256Hex,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Cursor {
    Github {
        account: Sha256Hex,
        state: GitHubCheckpointVersions,
    },
    Drive {
        account: Sha256Hex,
        state: DriveCheckpoint,
    },
    ICloud(ICloudCheckpoint),
}

pub(super) enum Feed<'a> {
    Github(&'a Sha256Hex, &'a GitHubDiscovery),
    Drive(&'a Sha256Hex, &'a DriveDiscovery),
    ICloud(&'a ICloudDiscovery),
}

enum CapturedCursor {
    Cold,
    Available(Cursor),
}

impl Feed<'_> {
    fn revision(&self) -> ResumeRevision {
        match self {
            Self::Github(_, feed) => feed.revision(),
            Self::Drive(_, feed) => feed.revision(),
            Self::ICloud(feed) => feed.revision(),
        }
    }

    fn capture(&self) -> Result<CapturedCursor, NookError> {
        let cursor = match self {
            Self::Github(account, feed) => {
                let GitHubResume::Available(state) = feed.checkpoint()? else {
                    return Ok(CapturedCursor::Cold);
                };
                Cursor::Github {
                    account: (*account).clone(),
                    state,
                }
            }
            Self::Drive(account, feed) => {
                let DriveResume::Available(state) = feed.checkpoint()? else {
                    return Ok(CapturedCursor::Cold);
                };
                Cursor::Drive {
                    account: (*account).clone(),
                    state,
                }
            }
            Self::ICloud(feed) => {
                let ICloudResume::Available(state) = feed.checkpoint()? else {
                    return Ok(CapturedCursor::Cold);
                };
                Cursor::ICloud(state)
            }
        };
        Ok(CapturedCursor::Available(cursor))
    }
}

pub(super) enum CheckpointAction<'a> {
    FloorOnly,
    Record { device: &'a AppKey, feed: Feed<'a> },
}

pub(super) enum Origin {
    Discovered,
    Published,
}

pub(super) struct Receipt<'a> {
    pub(super) floor: &'a CloudFloor,
    pub(super) membership: &'a CloudInventory,
    pub(super) ids: &'a BTreeSet<EventId>,
    pub(super) origin: Origin,
}

impl Receipt<'_> {
    async fn floor_only(&self) -> Result<ResumeRevision, NookError> {
        match self.origin {
            Origin::Discovered => self.floor.admit(self.ids).await?,
            Origin::Published => self.floor.published(self.ids).await?,
        }
        Ok(ResumeRevision::Cold)
    }

    pub(super) async fn confirm(
        &self,
        action: CheckpointAction<'_>,
        previous: &ResumeRevision,
    ) -> Result<ResumeRevision, NookError> {
        let CheckpointAction::Record { device, feed } = action else {
            return self.floor_only().await;
        };
        let ResumeRevision::Available(revision) = feed.revision() else {
            self.floor.omit_checkpoint(self.ids).await?;
            return Ok(ResumeRevision::Cold);
        };
        if matches!(self.origin, Origin::Discovered)
            && matches!(previous,ResumeRevision::Available(known) if *known==revision)
        {
            self.floor.admit_unchanged(self.ids).await?;
            return Ok(ResumeRevision::Available(revision));
        }
        let CloudInventorySave::Ready(membership) = self.membership.bounded_checkpoint()? else {
            tracing::warn!(
                "Cloud inventory exceeds the restart cache limit; a fresh inventory is required on restart."
            );
            self.floor.omit_checkpoint(self.ids).await?;
            return Ok(ResumeRevision::Available(revision));
        };
        let CapturedCursor::Available(cursor) = feed.capture()? else {
            self.floor.omit_checkpoint(self.ids).await?;
            return Ok(ResumeRevision::Cold);
        };
        let checkpoint = Restart {
            membership,
            cursor,
            revision: revision.clone(),
        };
        let record = CloudCheckpoint {
            device,
            ids: self.ids,
            checkpoint: &checkpoint,
        };
        match self.origin {
            Origin::Discovered => self.floor.admit_checkpoint(record).await?,
            Origin::Published => self.floor.published_checkpoint(record).await?,
        }
        Ok(ResumeRevision::Available(revision))
    }
}

pub(super) struct LocalCoverage<'a> {
    pub(super) device: &'a AppKey,
    pub(super) ids: &'a BTreeSet<EventId>,
}

impl LocalCoverage<'_> {
    pub(super) async fn covers(&self, location: &EventLogLocation) -> Result<bool, NookError> {
        if self.ids.is_empty() {
            return Ok(false);
        }
        match location {
            EventLogLocation::Keyring(id) => {
                let log = NookDatabase::load_keyring_log(id).await?;
                if log.validate_manifest(self.ids).is_err() {
                    return Ok(false);
                }
                log.validate_manifest(&log.event_ids().into_iter().collect())?;
                let state = KeyringControlState::project(&log)?;
                Ok(!state.revoked.contains(self.device.app_id())
                    && state
                        .member(self.device.app_id())
                        .is_some_and(|m| m.keys.encryption_public_key == self.device.public_key()))
            }
            EventLogLocation::Vault(id) => {
                let local = match NookDatabase::load_local_event_store_strict(id.as_str()).await {
                    Ok(local) => local,
                    Err(error @ NookError::IndexedDb(_)) => {
                        // A missing indexed body requires ordinary authenticated
                        // repair. Never restore a cursor over a partial log.
                        let inventory =
                            crate::storage::event_db::VaultEventPersistence::new(id.as_str())
                                .inventory()
                                .await?;
                        if !self.ids.is_subset(&inventory.available()) {
                            return Ok(false);
                        }
                        return Err(error);
                    }
                    Err(error) => return Err(error),
                };
                let ids = local.event_ids().into_iter().collect();
                if !self.ids.is_subset(&ids) {
                    return Ok(false);
                }
                let graph = local.load_graph(id.as_str())?;
                graph.validate_manifest(&ids)?;
                if graph.validate_manifest(self.ids).is_err() {
                    return Ok(false);
                }
                let roster = graph.authorized_roster()?;
                if roster.revoked.contains(self.device.app_id()) {
                    return Ok(false);
                }
                if roster.members.iter().any(|m| {
                    &m.device_id == self.device.app_id()
                        && m.encryption_public_key == self.device.public_key()
                }) {
                    return Ok(true);
                }
                let mut state = VaultMetaState::default();
                VaultMetaGraphProjection::new(&graph).materialize(&mut state)?;
                Ok(state
                    .sentinel_participants
                    .get(self.device.app_id())
                    .is_some_and(|m| m.encryption_public_key == self.device.public_key()))
            }
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::{EventDbRemoveEventFixture, NookVaultManager};
    use nook_core::StoreId;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn vault_resume_needs_an_authorized_key_and_every_admitted_signed_body()
    -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|_| anyhow::anyhow!("clean fixture"))?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|_| anyhow::anyhow!("protect fixture"))?;
        let device = manager.device_identity()?;
        manager.initialize_genesis_vault(&device)?;
        let id = StoreId::generate()?;
        manager.vault.store_id = id.to_string();
        manager.bootstrap_event_log_genesis().await?;
        let store = NookDatabase::load_local_event_store_strict(id.as_str()).await?;
        let ids = store.event_ids().into_iter().collect::<BTreeSet<_>>();
        let location = EventLogLocation::Vault(id.clone());
        let coverage = LocalCoverage {
            device: &device,
            ids: &ids,
        };
        assert!(coverage.covers(&location).await?);
        let unrelated = AppKey::generate()?;
        assert!(
            !LocalCoverage {
                device: &unrelated,
                ids: &ids
            }
            .covers(&location)
            .await?
        );
        let first = ids
            .first()
            .ok_or_else(|| anyhow::anyhow!("expected genesis"))?;
        NookDatabase::remove_event_fixture(EventDbRemoveEventFixture {
            store_id: id.as_str(),
            event_id: first.as_str(),
        })
        .await?;
        assert!(!coverage.covers(&location).await?);
        manager
            .delete_local_browser_data()
            .await
            .map_err(|_| anyhow::anyhow!("clear fixture"))?;
        Ok(())
    }
}
