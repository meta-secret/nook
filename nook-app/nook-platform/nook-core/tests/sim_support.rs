//! Deterministic multi-device simulation kit built on the event-log harness.
//!
//! `nook-core` is fully synchronous, so "deterministic simulation" here means an
//! explicit, step-driven model: devices append signed events, push their outbox
//! into shared provider buckets, and pull remote events back — all driven by
//! ordinary function calls with no wall clock, no async runtime, and no I/O.
//! A [`Timeline`] can replay a fixed sequence of steps or exhaustively try every
//! permutation of a set of order-independent steps and assert an invariant holds
//! after each, turning the wall-clock races that make e2e tests flaky into
//! reproducible, millisecond-fast checks.

#![allow(dead_code)]
#![allow(
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::return_self_not_must_use,
    clippy::result_large_err,
    clippy::unnecessary_wraps
)]

#[path = "event_log_harness.rs"]
pub mod harness;

use std::collections::BTreeSet;

use harness::{EventLogDevice, ProviderBuckets, push_device_outbox, union_device_from_providers};
use nook_core::{
    AppId, AppKey, JoinRequest, LocalEventStore, VaultError, VaultMetaGraphProjection,
    VaultMetaState, VaultOperation, VaultResult,
};

/// The join state observed by replaying a device's local event graph.
pub struct RosterView {
    pub pending_joins: BTreeSet<AppId>,
    pub enrolled_devices: BTreeSet<AppId>,
}

impl TryFrom<&EventLogDevice> for RosterView {
    type Error = VaultError;

    fn try_from(device: &EventLogDevice) -> VaultResult<Self> {
        let graph = device.session.store.load_graph(&device.session.store_id)?;
        let mut state = VaultMetaState::default();
        VaultMetaGraphProjection::from(&graph).materialize(&mut state)?;
        Ok(Self {
            pending_joins: state.joins.into_keys().collect(),
            enrolled_devices: state.enrolled_devices.into_keys().collect(),
        })
    }
}

/// A fixed set of devices sharing one vault `store_id` plus the shared provider
/// buckets they push to and pull from. Index 0 is always the genesis device.
pub struct SimWorld {
    pub devices: Vec<EventLogDevice>,
    pub providers: ProviderBuckets,
}

pub struct SimRejection {
    pub world: SimWorld,
    pub cause: VaultError,
}
impl From<SimRejection> for VaultError {
    fn from(rejection: SimRejection) -> Self {
        rejection.cause
    }
}

pub struct JoinRejection {
    pub pending: PendingJoin,
    pub cause: VaultError,
}
impl From<JoinRejection> for SimRejection {
    fn from(rejection: JoinRejection) -> Self {
        Self {
            world: rejection.pending.world,
            cause: rejection.cause,
        }
    }
}
impl From<JoinRejection> for VaultError {
    fn from(rejection: JoinRejection) -> Self {
        rejection.cause
    }
}

impl SimWorld {
    /// Build a world with a genesis device plus `replicas` peers sharing its vault.
    pub fn new(replicas: usize) -> VaultResult<Self> {
        let genesis = EventLogDevice::genesis("genesis")?;
        let mut devices = Vec::with_capacity(replicas + 1);
        for _ in 0..replicas {
            devices.push(EventLogDevice::replica_of(&genesis)?);
        }
        devices.insert(0, genesis);
        let mut providers = ProviderBuckets::new();
        providers.insert("github".to_owned(), LocalEventStore::new());
        Ok(Self { devices, providers })
    }

    pub fn genesis(&self) -> &EventLogDevice {
        self.devices
            .first()
            .unwrap_or_else(|| panic!("simulation world must contain genesis"))
    }
    pub fn device(&self, index: usize) -> &EventLogDevice {
        self.devices
            .get(index)
            .unwrap_or_else(|| panic!("simulation device index must exist"))
    }

    pub fn append(
        mut self,
        index: usize,
        operations: Vec<nook_core::VaultOperation>,
    ) -> Result<Self, SimRejection> {
        let device = self.devices.remove(index);
        match device.append_signed(operations) {
            Ok(appended) => {
                self.devices.insert(index, appended.device);
                Ok(self)
            }
            Err(rejected) => {
                self.devices.insert(index, rejected.device);
                Err(SimRejection {
                    world: self,
                    cause: rejected.cause,
                })
            }
        }
    }

    pub fn push(mut self, index: usize) -> Result<Self, SimRejection> {
        let device = self.devices.remove(index);
        let flushed = push_device_outbox(device, self.providers);
        self.providers = flushed.providers;
        self.devices.insert(index, flushed.device);
        Ok(self)
    }

    pub fn pull(mut self, index: usize) -> Result<Self, SimRejection> {
        let device = self.devices.remove(index);
        match union_device_from_providers(device, &self.providers) {
            Ok(device) => {
                self.devices.insert(index, device);
                Ok(self)
            }
            Err(rejected) => {
                self.devices.insert(index, rejected.device);
                Err(SimRejection {
                    world: self,
                    cause: rejected.cause,
                })
            }
        }
    }

    pub fn push_all(mut self) -> Result<Self, SimRejection> {
        for index in 0..self.devices.len() {
            self = self.push(index)?;
        }
        Ok(self)
    }
    pub fn pull_all(mut self) -> Result<Self, SimRejection> {
        for index in 0..self.devices.len() {
            self = self.pull(index)?;
        }
        Ok(self)
    }

    /// Record the signed request before allowing either decision.
    pub fn request_join(
        mut self,
        requester_index: usize,
        joiner: &AppKey,
    ) -> Result<PendingJoin, SimRejection> {
        let device = self.devices.remove(requester_index);
        match harness::request_join(device, joiner, "") {
            Ok(recorded) => {
                self.devices.insert(requester_index, recorded.device);
                Ok(PendingJoin {
                    world: self,
                    request: recorded.join,
                })
            }
            Err(rejected) => {
                self.devices.insert(requester_index, rejected.device);
                Err(SimRejection {
                    world: self,
                    cause: rejected.cause,
                })
            }
        }
    }
}

/// A recorded request can be decided only once and only in its original world.
pub struct PendingJoin {
    world: SimWorld,
    request: JoinRequest,
}

pub struct ApprovedJoin {
    pub world: SimWorld,
    pub app_id: AppId,
}

impl PendingJoin {
    /// Grant both sealed vault keys and consume the request on success.
    pub fn approve(mut self, approver_index: usize) -> Result<ApprovedJoin, JoinRejection> {
        let device = self.world.devices.remove(approver_index);
        match harness::approve_join(device, &self.request, "") {
            Ok(approved) => {
                self.world.devices.insert(approver_index, approved);
                Ok(ApprovedJoin {
                    world: self.world,
                    app_id: self.request.device_id,
                })
            }
            Err(rejected) => {
                self.world.devices.insert(approver_index, rejected.device);
                Err(JoinRejection {
                    pending: self,
                    cause: rejected.cause,
                })
            }
        }
    }

    /// Denial leaves only the updated world. A rejection retains the pending request.
    pub fn deny(self, approver_index: usize) -> Result<SimWorld, JoinRejection> {
        let denial = VaultOperation::JoinDenied {
            device_id: self.request.device_id.clone(),
        };
        self.world
            .append(approver_index, vec![denial])
            .map_err(|rejected| JoinRejection {
                pending: Self {
                    world: rejected.world,
                    request: self.request,
                },
                cause: rejected.cause,
            })
    }
}

/// A named, ordered set of steps over a shared [`SimWorld`]. Steps are closures so
/// the runner can execute them in any order or across every permutation.
pub struct Timeline {
    steps: Vec<Step>,
}

type StepFn = Box<dyn Fn(SimWorld) -> Result<SimWorld, SimRejection>>;

struct Step {
    name: String,
    run: StepFn,
}

impl Timeline {
    pub fn new() -> Self {
        Self { steps: Vec::new() }
    }

    pub fn step<F>(mut self, name: &str, run: F) -> Self
    where
        F: Fn(SimWorld) -> Result<SimWorld, SimRejection> + 'static,
    {
        self.steps.push(Step {
            name: name.to_owned(),
            run: Box::new(run),
        });
        self
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Run the steps against `world` in the given index order.
    pub fn run(&self, mut world: SimWorld, order: &[usize]) -> Result<SimWorld, SimRejection> {
        for &index in order {
            let step = self
                .steps
                .get(index)
                .unwrap_or_else(|| panic!("simulation step index must exist"));
            world = (step.run)(world)?;
        }
        Ok(world)
    }

    /// For every permutation of this timeline's steps, build a fresh world via
    /// `make_world`, run the steps in that order, and assert `invariant` holds.
    /// Panics with the offending order's step names if the invariant ever fails.
    pub fn run_all_permutations<MakeWorld, Invariant>(
        &self,
        make_world: MakeWorld,
        invariant: Invariant,
    ) -> VaultResult<()>
    where
        MakeWorld: Fn() -> VaultResult<SimWorld>,
        Invariant: Fn(&SimWorld) -> Result<(), String>,
    {
        let indices: Vec<usize> = (0..self.steps.len()).collect();
        for order in permutations(&indices) {
            let world = self.run(make_world()?, &order)?;
            if let Err(reason) = invariant(&world) {
                let names: Vec<&str> = order
                    .iter()
                    .map(|&index| {
                        self.steps
                            .get(index)
                            .map_or("<missing-step>", |step| step.name.as_str())
                    })
                    .collect();
                panic!(
                    "invariant failed after step order [{}]: {reason}",
                    names.join(" -> ")
                );
            }
        }
        Ok(())
    }
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

/// Hand-rolled recursive permutation generator (no external dependency). Intended
/// for the small step counts (N <= ~6) used by these scenarios.
fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for (i, item) in items.iter().copied().enumerate() {
        let mut rest: Vec<usize> = Vec::with_capacity(items.len() - 1);
        rest.extend(items.iter().take(i).copied());
        rest.extend(items.iter().skip(i + 1).copied());
        for mut tail in permutations(&rest) {
            let mut perm = Vec::with_capacity(items.len());
            perm.push(item);
            perm.append(&mut tail);
            out.push(perm);
        }
    }
    out
}
