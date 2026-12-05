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
use std::mem;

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
    in_flight: bool,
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
    // A dropped or failed operation can leave an advanced native cursor
    // without signed admission. Never reuse that cursor as a known copy.
    pub(super) fn begin(&mut self) -> bool {
        self.staged = None;
        mem::replace(&mut self.in_flight, true)
    }

    pub(super) async fn unfiled(
        &mut self,
        target: &str,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        self.staged = None;
        self.admitted.require_empty()?;
        CloudFloor::require_unfiled(target, location).await?;
        self.in_flight = false;
        Ok(())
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
        self.in_flight = !ids.is_empty();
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
        self.in_flight = false;
        Ok(())
    }

    pub(super) async fn prepare(
        &mut self,
        scope: NativeScope<'_>,
        approved: &BTreeSet<EventId>,
        batch: &BTreeSet<EventId>,
    ) -> Result<CloudInventory, NookError> {
        self.in_flight = true;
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
        self.in_flight = false;
        self.staged = None;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{IdentityId, StoreId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn staged_observations_never_authorize_a_restart_or_advance_the_floor()
    -> anyhow::Result<()> {
        let placed = PlacedNamespace::vault(IdentityId::generate()?, StoreId::generate()?);
        let scope = NativeScope {
            target: "github:owner/test:",
            placed: &placed,
        };
        let ids = BTreeSet::from([EventId::from_sha256_hex(&"42".repeat(32))?]);
        let batch = BTreeSet::from([EventId::from_sha256_hex(&"da".repeat(32))?]);
        let complete = ids.union(&batch).cloned().collect::<BTreeSet<_>>();
        let mut log = NativeLog::default();
        assert!(!log.begin());
        assert_eq!(log.observe(scope, &ids).await?, ids);
        assert!(log.prepare(scope, &ids, &batch).await.is_err());
        // Interrupted after discovery: the next operation must discard its cursor.
        assert!(log.begin());
        assert!(log.admit(scope, &ids).await.is_err());
        CloudFloor::require_unfiled(scope.target, placed.location()).await?;
        log.observe(scope, &ids).await?;
        log.admit(scope, &ids).await?;
        assert!(!log.begin());
        let candidate = log.prepare(scope, &ids, &batch).await?;
        assert_eq!(candidate.event_ids(), complete);
        // The confirmed first batch, but not the staged addition, survived.
        let mut restarted = NativeLog::default();
        assert!(
            restarted
                .unfiled(scope.target, placed.location())
                .await
                .is_err()
        );
        restarted.observe(scope, &ids).await?;
        restarted.admit(scope, &ids).await?;
        log.published(candidate).await?;
        assert!(restarted.observe(scope, &ids).await.is_err());
        assert!(restarted.prepare(scope, &ids, &batch).await.is_err());
        restarted.observe(scope, &complete).await?;
        restarted.admit(scope, &complete).await?;
        assert_eq!(restarted.admitted.event_ids(), complete);
        Ok(())
    }
}
