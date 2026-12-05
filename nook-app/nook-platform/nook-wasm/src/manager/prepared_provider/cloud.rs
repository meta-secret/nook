//! Native change feeds propose a complete inventory. Only signed graph
//! admission or a confirmed create can advance the durable rollback floor.
use super::{PreparedRemote, RemoteProvider};
use crate::NookError;
use crate::storage::cloud_floor::CloudFloor;
use crate::storage::icloud::ICloudLocation;
use nook_core::{
    CloudInventory, CloudInventoryUpdate, EventId, EventLogLocation, PlacedNamespace, Sha256Hex,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

impl PreparedRemote {
    pub(in crate::manager) fn floor_ref(&self) -> Result<String, NookError> {
        match &self.provider {
            RemoteProvider::Github(github) => Ok(format!(
                "github:{}:",
                github.repository.as_str().to_ascii_lowercase()
            )),
            RemoteProvider::ICloud(icloud) => ICloudLocation {
                token: &icloud.token,
                share: Cow::Borrowed(&icloud.share),
            }
            .floor_ref(),
            RemoteProvider::GoogleDrive(_) => Ok(self.cache_ref().as_str().to_owned()),
            RemoteProvider::S3(_) => Err(NookError::Database("S3 uses publisher tips.".to_owned())),
        }
    }
}

#[derive(Default)]
pub(super) struct NativeInventories {
    logs: BTreeMap<(String, EventLogLocation), NativeLog>,
}

#[derive(Default)]
pub(super) struct NativeLog {
    admitted: CloudInventory,
    staged: Option<CloudInventory>,
    floor: Option<CloudFloor>,
}

#[derive(Clone, Copy)]
pub(super) struct NativeScope<'a> {
    pub(super) target: &'a str,
    pub(super) placed: &'a PlacedNamespace,
}

impl NativeInventories {
    pub(super) fn log(&mut self, target: &str, location: &EventLogLocation) -> &mut NativeLog {
        self.logs
            .entry((target.to_owned(), location.clone()))
            .or_default()
    }

    pub(super) fn retire(&mut self, target: String, location: &EventLogLocation) {
        self.logs.remove(&(target, location.clone()));
    }
}

impl NativeLog {
    pub(super) async fn unfiled(
        &mut self,
        target: &str,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        self.staged = None;
        self.admitted.require_empty()?;
        CloudFloor::require_unfiled(target, location).await
    }

    fn floor(&mut self, scope: NativeScope<'_>) -> Result<&CloudFloor, NookError> {
        let floor = self
            .floor
            .get_or_insert_with(|| CloudFloor::new(scope.target, scope.placed));
        if !floor.matches(scope.target, scope.placed) {
            return Err(NookError::Database(
                "Cloud namespace placement changed.".to_owned(),
            ));
        }
        Ok(floor)
    }

    pub(super) async fn observe(
        &mut self,
        scope: NativeScope<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<BTreeSet<EventId>, NookError> {
        self.staged = None;
        let next = self.admitted.observe(CloudInventoryUpdate {
            scope: &Sha256Hex::from_bytes(scope.target.as_bytes()),
            placement: scope.placed,
            ids,
        })?;
        self.floor(scope)?.check(ids).await?;
        let observed = next.event_ids();
        self.staged = Some(next);
        Ok(observed)
    }

    pub(super) async fn admit(
        &mut self,
        scope: NativeScope<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        let staged = self
            .staged
            .take()
            .ok_or(NookError::CloudInventoryConflict)?;
        if staged.event_ids() != *ids {
            return Err(NookError::CloudInventoryConflict);
        }
        self.floor(scope)?.admit(ids).await?;
        self.admitted = staged;
        Ok(())
    }

    pub(super) async fn prepare(
        &mut self,
        scope: NativeScope<'_>,
        approved: &BTreeSet<EventId>,
        batch: &BTreeSet<EventId>,
    ) -> Result<CloudInventory, NookError> {
        let base = if self.admitted.event_ids() == *approved {
            self.floor(scope)?.check(approved).await?;
            &self.admitted
        } else {
            // Only a verified interrupted epoch pair reaches publication without
            // prior admission. Its visible half is never itself a new floor.
            self.floor(scope)?.require_prior(approved).await?;
            let staged = self
                .staged
                .as_ref()
                .ok_or(NookError::CloudInventoryConflict)?;
            if staged.event_ids() != *approved {
                return Err(NookError::CloudInventoryConflict);
            }
            staged
        };
        Ok(base.append(CloudInventoryUpdate {
            scope: &Sha256Hex::from_bytes(scope.target.as_bytes()),
            placement: scope.placed,
            ids: batch,
        })?)
    }

    pub(super) async fn published(&mut self, next: CloudInventory) -> Result<(), NookError> {
        let floor = self
            .floor
            .as_ref()
            .ok_or(NookError::CloudInventoryConflict)?;
        floor.published(&next.event_ids()).await?;
        self.admitted = next;
        self.staged = None;
        Ok(())
    }
}
