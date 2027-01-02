//! Device-encrypted restart material is a starting position for one live
//! provider query. It cannot add events to either signed graph.
use crate::manager::ManagerError;
use crate::storage::cloud_floor::{CloudCheckpoint, CloudFloor, Cursor, Restart};
use crate::storage::drive_events::DriveDiscovery;
use crate::storage::github_events::GitHubDiscovery;
use crate::storage::icloud::ICloudDiscovery;
use crate::storage::{DriveResume, GitHubResume, ICloudResume, ResumeRevision};
use crate::{NookDatabase, NookError};
use nook_core::{
    AppKey, CloudInventory, CloudInventorySave, EventId, EventLogLocation, KeyringControlState,
    Sha256Hex, VaultMetaGraphProjection, VaultMetaState,
};
use std::collections::BTreeSet;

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
        self.floor
            .checkpoint(CloudCheckpoint::Record {
                device,
                ids: self.ids,
                checkpoint: Box::new(checkpoint),
            })
            .await?;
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
                    Err(error)
                        if matches!(
                            nook_core::NookFailure::from(&error),
                            nook_core::NookFailure::LocalStore(
                                nook_core::LocalStoreFailure::Transaction
                            )
                        ) =>
                    {
                        // A missing indexed body requires ordinary authenticated
                        // repair. Never restore a cursor over a partial log.
                        let inventory =
                            match crate::storage::event_db::VaultEventPersistence::from(id)
                                .inventory()
                                .await
                            {
                                Ok(inventory) => inventory,
                                Err(inventory) => {
                                    return Err(ManagerError::ResumeInventory {
                                        inventory: Box::new(inventory),
                                        read: Box::new(error),
                                    }
                                    .into());
                                }
                            };
                        if !self.ids.iter().all(|id| inventory.bodies.contains_key(id)) {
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
                VaultMetaGraphProjection::from(&graph).materialize(&mut state)?;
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
    use crate::test_fixtures::FixtureFailure;
    use crate::{EventDbRemoveEventFixture, NookVaultManager};
    use anyhow::Context as _;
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
            .map_err(FixtureFailure::from)
            .context("clean fixture")?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect fixture")?;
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
        let unrelated = AppKey::generate();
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
            .map_err(FixtureFailure::from)
            .context("clear fixture")?;
        Ok(())
    }
}
