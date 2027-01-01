//! Native change feeds propose a complete inventory. Only signed graph
//! admission or a confirmed create can advance the durable rollback floor.
use super::checkpoint::{CheckpointAction, Origin, Receipt};
use super::{PreparedRemote, ProviderCacheRef, RemoteProvider};
use crate::NookError;
use crate::storage::ResumeRevision;
use crate::storage::cloud_floor::{CloudFloor, CloudGuard};
use crate::storage::icloud::{ICloudFloorRef, ICloudLocation};
use nook_core::{
    CloudInventory, CloudInventoryUpdate, EventId, EventLogLocation, PlacedNamespace, Sha256Hex,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::mem;

/// The durable rollback floor uses a case-insensitive GitHub repository name.
pub(in crate::manager) struct ProviderFloorRef {
    pub(in crate::manager) target: String,
}

impl TryFrom<&PreparedRemote> for ProviderFloorRef {
    type Error = NookError;

    fn try_from(remote: &PreparedRemote) -> Result<Self, Self::Error> {
        let target = match &remote.provider {
            RemoteProvider::Github(github) => format!(
                "github:{}:",
                <&str>::from(&github.repository).to_ascii_lowercase()
            ),
            RemoteProvider::ICloud(icloud) => {
                ICloudFloorRef::try_from(&ICloudLocation {
                    token: &icloud.token,
                    share: Cow::Borrowed(&icloud.share),
                })?
                .target
            }
            RemoteProvider::GoogleDrive(_) => {
                let ProviderCacheRef(name) = ProviderCacheRef::from(remote);
                name
            }
            RemoteProvider::S3(_) => {
                return Err(NookError::Database("S3 uses publisher tips.".to_owned()));
            }
        };
        Ok(Self { target })
    }
}

#[derive(Default)]
pub(super) struct NativeInventories {
    logs: BTreeMap<(String, EventLogLocation), NativeLog>,
}

#[derive(Default)]
pub(super) struct NativeLog {
    admitted: CloudInventory,
    observation: NativeObservation,
    floor: FloorState,
    revision: ResumeRevision,
}

/// Empty observations are admissible but do not leave a cursor in flight.
#[derive(Default)]
enum NativeObservation {
    #[default]
    Idle,
    InFlight,
    Empty(CloudInventory),
    AwaitingAdmission(CloudInventory),
}

impl NativeObservation {
    fn abandon(self) -> Self {
        match self {
            Self::Idle | Self::Empty(_) => Self::Idle,
            Self::InFlight | Self::AwaitingAdmission(_) => Self::InFlight,
        }
    }

    fn preparing(self) -> Self {
        match self {
            Self::Idle | Self::InFlight => Self::InFlight,
            Self::Empty(inventory) | Self::AwaitingAdmission(inventory) => {
                Self::AwaitingAdmission(inventory)
            }
        }
    }
}

#[derive(Default)]
enum FloorState {
    #[default]
    Cold,
    Guarded(CloudGuard),
    Mounted(CloudFloor),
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
        matches!(
            mem::replace(&mut self.observation, NativeObservation::InFlight),
            NativeObservation::InFlight | NativeObservation::AwaitingAdmission(_)
        )
    }

    pub(super) async fn unfiled(
        &mut self,
        target: &str,
        location: &EventLogLocation,
    ) -> Result<(), NookError> {
        self.observation = mem::take(&mut self.observation).abandon();
        self.admitted.require_empty()?;
        CloudFloor::require_unfiled(target, location).await?;
        self.observation = NativeObservation::Idle;
        Ok(())
    }

    pub(super) fn guard(&mut self, guard: CloudGuard) {
        self.floor = FloorState::Guarded(guard);
        self.revision = ResumeRevision::Cold;
    }

    /// A prior process may have sealed less history than this manager has
    /// already admitted. Credential renewal must never weaken that bound.
    pub(super) fn validate_resume(
        &self,
        scope: NativeScope<'_>,
        ids: &BTreeSet<EventId>,
    ) -> Result<(), NookError> {
        if self.admitted.require_empty().is_err() {
            self.admitted.observe(CloudInventoryUpdate {
                scope: &Sha256Hex::from_bytes(scope.target.as_bytes()),
                placement: scope.placed,
                ids,
            })?;
        }
        Ok(())
    }

    pub(super) fn resume(&mut self, membership: CloudInventory, revision: Sha256Hex) {
        self.admitted = membership;
        self.revision = ResumeRevision::Available(revision);
    }

    pub(super) fn reset_guard(&mut self) {
        self.floor = FloorState::Cold;
        self.revision = ResumeRevision::Cold;
    }

    fn floor(&mut self, scope: NativeScope<'_>) -> Result<&CloudFloor, NookError> {
        if !matches!(self.floor, FloorState::Mounted(_)) {
            self.floor = FloorState::Mounted(match mem::take(&mut self.floor) {
                FloorState::Guarded(guard) => {
                    CloudFloor::with_guard(scope.target, scope.placed, guard)
                }
                FloorState::Cold => CloudFloor::new(scope.target, scope.placed),
                FloorState::Mounted(floor) => floor,
            });
        }
        let FloorState::Mounted(floor) = &self.floor else {
            return Err(NookError::CloudInventoryConflict);
        };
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
        self.observation = mem::take(&mut self.observation).abandon();
        let next = self.admitted.observe(CloudInventoryUpdate {
            scope: &Sha256Hex::from_bytes(scope.target.as_bytes()),
            placement: scope.placed,
            ids,
        })?;
        self.floor(scope)?.check(ids).await?;
        let observed = next.event_ids();
        self.observation = if ids.is_empty() {
            NativeObservation::Empty(next)
        } else {
            NativeObservation::AwaitingAdmission(next)
        };
        Ok(observed)
    }

    pub(super) async fn admit(
        &mut self,
        scope: NativeScope<'_>,
        ids: &BTreeSet<EventId>,
        action: CheckpointAction<'_>,
    ) -> Result<(), NookError> {
        let staged = match mem::take(&mut self.observation) {
            NativeObservation::Empty(inventory) => inventory,
            NativeObservation::AwaitingAdmission(inventory) => {
                self.observation = NativeObservation::InFlight;
                inventory
            }
            NativeObservation::Idle => return Err(NookError::CloudInventoryConflict),
            NativeObservation::InFlight => {
                self.observation = NativeObservation::InFlight;
                return Err(NookError::CloudInventoryConflict);
            }
        };
        if staged.event_ids() != *ids {
            return Err(NookError::CloudInventoryConflict);
        }
        let previous = if self.admitted.event_ids() == *ids {
            self.revision.clone()
        } else {
            ResumeRevision::Cold
        };
        let confirmation = Receipt {
            floor: self.floor(scope)?,
            ids,
            membership: &staged,
            origin: Origin::Discovered,
        };
        self.revision = confirmation.confirm(action, &previous).await?;
        self.admitted = staged;
        self.observation = NativeObservation::Idle;
        Ok(())
    }

    pub(super) async fn prepare(
        &mut self,
        scope: NativeScope<'_>,
        approved: &BTreeSet<EventId>,
        batch: &BTreeSet<EventId>,
    ) -> Result<CloudInventory, NookError> {
        self.observation = mem::take(&mut self.observation).preparing();
        let base = if self.admitted.event_ids() == *approved {
            self.floor(scope)?.check(approved).await?;
            &self.admitted
        } else {
            // Only a verified interrupted epoch pair reaches publication without
            // prior admission. Its visible half is never itself a new floor.
            self.floor(scope)?.require_prior(approved).await?;
            let NativeObservation::AwaitingAdmission(staged) = &self.observation else {
                return Err(NookError::CloudInventoryConflict);
            };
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

    pub(super) async fn published(
        &mut self,
        next: CloudInventory,
        action: CheckpointAction<'_>,
    ) -> Result<(), NookError> {
        let FloorState::Mounted(floor) = &self.floor else {
            return Err(NookError::CloudInventoryConflict);
        };
        let ids = next.event_ids();
        let confirmation = Receipt {
            floor,
            ids: &ids,
            membership: &next,
            origin: Origin::Published,
        };
        self.revision = confirmation.confirm(action, &self.revision).await?;
        self.admitted = next;
        self.observation = NativeObservation::Idle;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{KeyringId, StoreId};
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
        let placed = PlacedNamespace::vault(KeyringId::generate()?, StoreId::generate()?);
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
        assert!(
            log.admit(scope, &ids, CheckpointAction::FloorOnly)
                .await
                .is_err()
        );
        CloudFloor::require_unfiled(scope.target, placed.location()).await?;
        log.observe(scope, &ids).await?;
        log.admit(scope, &ids, CheckpointAction::FloorOnly).await?;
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
        restarted
            .admit(scope, &ids, CheckpointAction::FloorOnly)
            .await?;
        log.published(candidate, CheckpointAction::FloorOnly)
            .await?;
        log.reset_guard();
        assert!(log.validate_resume(scope, &ids).is_err());
        log.validate_resume(scope, &complete)?;
        assert_eq!(log.admitted.event_ids(), complete);
        assert!(restarted.observe(scope, &ids).await.is_err());
        assert!(restarted.prepare(scope, &ids, &batch).await.is_err());
        restarted.observe(scope, &complete).await?;
        restarted
            .admit(scope, &complete, CheckpointAction::FloorOnly)
            .await?;
        assert_eq!(restarted.admitted.event_ids(), complete);
        Ok(())
    }
}
