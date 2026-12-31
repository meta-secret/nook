//! A receipt can seed only a cold feed, and only for its original account.
//! The feed remains unreadable until the next live provider response.
use super::super::checkpoint::{Cursor, Feed, LocalCoverage, Restart};
use super::{AuthorizedScope, LogInventories, PreparedRemote, PullDiscovery, RemoteProvider};
use super::{NativeScope, ProviderCacheRef, ProviderFloorRef};
use crate::NookError;
use crate::storage::ResumeEvidence;
use crate::storage::cloud_floor::{CloudFloor, CloudResume, Restored};
use crate::storage::drive_events::DriveDiscovery;
use crate::storage::github_events::{GitHubDiscovery, GitHubEventStore};
use crate::storage::icloud::ICloudDiscovery;
use nook_core::{
    AppKey, CloudInventory, CloudInventoryUpdate, EventId, PlacedNamespace, Sha256Hex,
};
use std::collections::BTreeSet;

#[derive(PartialEq, Eq)]
pub(super) struct LiveSession {
    // A process-only token generation. It never enters a serialized DTO.
    generation: Sha256Hex,
    principal: Sha256Hex,
    recipient: ResumeEvidence<Sha256Hex>,
}

impl PreparedRemote {
    fn live_session(&self, device: &ResumeEvidence<AppKey>) -> Result<LiveSession, NookError> {
        let (token, principal) = match &self.provider {
            RemoteProvider::Github(provider) => (&provider.token, provider.account.clone()),
            RemoteProvider::GoogleDrive(provider) => (&provider.token, provider.account.clone()),
            // The CloudKit adapter verifies the authenticated caller before
            // resuming a zone token, even for identical private target names.
            RemoteProvider::ICloud(provider) => (
                &provider.token,
                Sha256Hex::from_bytes(ProviderFloorRef::try_from(self)?.target.as_bytes()),
            ),
            RemoteProvider::S3(_) => return Err(NookError::CloudInventoryConflict),
        };
        let recipient = match device {
            ResumeEvidence::Cold => ResumeEvidence::Cold,
            ResumeEvidence::Available(app) => {
                ResumeEvidence::Available(Sha256Hex::from_bytes(app.app_id().as_str().as_bytes()))
            }
        };
        Ok(LiveSession {
            generation: Sha256Hex::from_bytes(token.expose().as_bytes()),
            principal,
            recipient,
        })
    }

    pub(super) async fn begin_discovery(
        &self,
        request: &mut PullDiscovery<'_>,
    ) -> Result<(), NookError> {
        if matches!(self.provider, RemoteProvider::S3(_)) {
            return Ok(());
        }
        let ProviderFloorRef { target } = ProviderFloorRef::try_from(self)?;
        let location = request.location;
        let state = request.inventories.native.log(&target, location);
        let interrupted = state.begin();
        let log = request
            .inventories
            .logs
            .entry(location.clone())
            .or_default();
        let provider = ProviderCacheRef::from(self);
        let session = self.live_session(&request.device)?;
        if !interrupted && log.sessions.get(&provider) == Some(&session) {
            return Ok(());
        }
        state.reset_guard();
        log.github.remove(&provider);
        log.drive.remove(&provider);
        log.icloud.remove(&provider);
        let generation = session.generation.clone();
        log.sessions.insert(provider, session);
        let ResumeEvidence::Available(device) = &request.device else {
            return Ok(());
        };
        if interrupted {
            state.guard(CloudFloor::guard_at(&target, location).await?);
            return Ok(());
        }
        let CloudResume { guard, restored } =
            CloudFloor::open_at::<Restart>(&target, location, device).await?;
        state.guard(guard);
        let ResumeEvidence::Available(snapshot) = restored else {
            return Ok(());
        };
        if snapshot.placed.location() != location
            || !(LocalCoverage {
                device,
                ids: &snapshot.ids,
            })
            .covers(location)
            .await?
        {
            return Ok(());
        }
        let Restored {
            placed,
            ids,
            checkpoint,
        } = snapshot;
        state.validate_resume(
            NativeScope {
                target: &target,
                placed: &placed,
            },
            &ids,
        )?;
        let expected = CloudInventoryUpdate {
            scope: &Sha256Hex::from_bytes(target.as_bytes()),
            placement: &placed,
            ids: &ids,
        };
        let Ok(membership) = CloudInventory::restore(checkpoint.membership, expected) else {
            return Ok(());
        };
        let candidate = CursorRestore {
            remote: self,
            placed: &placed,
            ids: &ids,
            generation,
        };
        if log.install(candidate, checkpoint.cursor).is_ok() {
            // This is the already admitted lower bound. The fresh feed must
            // still include it, and local graph admission runs again.
            state.resume(membership, checkpoint.revision);
        }
        Ok(())
    }
}

struct CursorRestore<'a> {
    remote: &'a PreparedRemote,
    placed: &'a PlacedNamespace,
    ids: &'a BTreeSet<EventId>,
    generation: Sha256Hex,
}

impl LogInventories {
    fn install(&mut self, request: CursorRestore<'_>, cursor: Cursor) -> Result<(), NookError> {
        let CursorRestore {
            remote,
            placed,
            ids,
            generation,
        } = request;
        let provider = ProviderCacheRef::from(remote);
        match (&remote.provider, cursor) {
            (RemoteProvider::Github(github), Cursor::Github { account, state })
                if account == github.account =>
            {
                let store = GitHubEventStore {
                    token: &github.token,
                    repo: (&github.repository).into(),
                    placed,
                };
                let inventory = GitHubDiscovery::restore(state, &store, ids)?;
                self.github.insert(
                    provider,
                    AuthorizedScope {
                        generation,
                        inventory,
                    },
                );
            }
            (RemoteProvider::GoogleDrive(drive), Cursor::Drive { account, state })
                if account == drive.account =>
            {
                let inventory = DriveDiscovery::restore(state, placed, ids)?;
                self.drive.insert(
                    provider,
                    AuthorizedScope {
                        generation,
                        inventory,
                    },
                );
            }
            (RemoteProvider::ICloud(_), Cursor::ICloud(state)) => {
                let inventory = ICloudDiscovery::restore(state, placed, ids)?;
                self.icloud.insert(
                    provider,
                    AuthorizedScope {
                        generation,
                        inventory,
                    },
                );
            }
            _ => return Err(NookError::CloudInventoryConflict),
        }
        Ok(())
    }

    pub(super) fn feed<'a>(&'a self, remote: &'a PreparedRemote) -> Result<Feed<'a>, NookError> {
        let provider = ProviderCacheRef::from(remote);
        let conflict = NookError::CloudInventoryConflict;
        Ok(match &remote.provider {
            RemoteProvider::Github(github) => Feed::Github(
                &github.account,
                &self.github.get(&provider).ok_or(conflict)?.inventory,
            ),
            RemoteProvider::GoogleDrive(drive) => Feed::Drive(
                &drive.account,
                &self.drive.get(&provider).ok_or(conflict)?.inventory,
            ),
            RemoteProvider::ICloud(_) => {
                Feed::ICloud(&self.icloud.get(&provider).ok_or(conflict)?.inventory)
            }
            RemoteProvider::S3(_) => return Err(conflict),
        })
    }
}
