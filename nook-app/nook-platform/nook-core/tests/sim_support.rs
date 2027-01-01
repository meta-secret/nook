//! Replay the signed answer around every transport ordering. A request and
//! its answer are a single local step. They may precede, interrupt or follow
//! the provider transfers, just as they do while the browser is offline.

#[path = "event_log_harness.rs"]
mod harness;

use anyhow::{Context, ensure};
pub(crate) use harness::{EventLogDevice, JoinApplicant};
use harness::{ProviderBuckets, push_device_outbox, union_device_from_providers};
use nook_core::{
    AppKey, EventId, LocalEventStore, VaultError, VaultMetaGraphProjection, VaultMetaState,
    VaultResult,
};

pub enum Answer {
    Approve,
    Deny,
}

#[derive(Debug, Clone, Copy)]
enum Transfer {
    GenesisPush,
    PeerPull,
    PeerRetry,
}

struct Replicas {
    genesis: EventLogDevice,
    peer: EventLogDevice,
    providers: ProviderBuckets,
}

impl Replicas {
    fn start() -> VaultResult<Self> {
        let genesis = EventLogDevice::genesis("genesis")?;
        let peer = EventLogDevice::replica_of(&genesis)?;
        let providers = ProviderBuckets::from([("github".to_owned(), LocalEventStore::new())]);
        Ok(Self {
            genesis,
            peer,
            providers,
        })
    }

    fn transfer(mut self, step: Transfer) -> VaultResult<Self> {
        match step {
            Transfer::GenesisPush => {
                let flushed = push_device_outbox(self.genesis, self.providers);
                self.genesis = flushed.device;
                self.providers = flushed.providers;
            }
            Transfer::PeerPull | Transfer::PeerRetry => {
                self.peer = union_device_from_providers(self.peer, &self.providers)?;
            }
        }
        Ok(self)
    }

    fn answer(self, request: LocalAnswer<'_>) -> VaultResult<AnsweredReplicas> {
        let pending = self.genesis.request_join(&JoinApplicant {
            key: request.joiner,
            label: "",
        })?;
        let (appended, outcome) = match request.answer {
            Answer::Approve => {
                let approved = pending.join.approve(pending.device)?;
                let outcome = RecordedAnswer::Approved {
                    approval: approved.event_id,
                };
                (approved.device, outcome)
            }
            Answer::Deny => {
                let denied = pending.join.deny(pending.device)?;
                let outcome = RecordedAnswer::Denied {
                    denial: denied.event_id,
                };
                (denied.device, outcome)
            }
        };
        Ok(AnsweredReplicas {
            replicas: Self {
                genesis: appended,
                ..self
            },
            outcome,
        })
    }
}

#[derive(Clone, Copy)]
struct LocalAnswer<'a> {
    joiner: &'a AppKey,
    answer: &'a Answer,
}

struct AnsweredReplicas {
    replicas: Replicas,
    outcome: RecordedAnswer,
}

enum RecordedAnswer {
    Approved { approval: EventId },
    Denied { denial: EventId },
}

impl RecordedAnswer {
    fn observe(&self, observation: &Observation<'_>) -> anyhow::Result<()> {
        let Observation {
            device,
            joiner,
            delivery,
        } = observation;
        let graph = device.session.store.load_graph(device.store_id())?;
        let mut state = VaultMetaState::default();
        VaultMetaGraphProjection::from(&graph)
            .materialize(&mut state)
            .map_err(VaultError::from)?;
        ensure!(
            !state.joins.contains_key(joiner.app_id()),
            "join is still pending"
        );
        let enrolled = state.enrolled_devices.get(joiner.app_id());
        let grant = state.auth.get(&joiner.auth_id());
        let received = match self {
            Self::Approved { approval } => graph.contains(approval),
            Self::Denied { denial } => graph.contains(denial),
        };
        match delivery {
            Delivery::BeforePush => ensure!(!received, "peer saw an unpublished answer"),
            Delivery::Received => ensure!(received, "the signed answer is absent"),
        }
        match (self, delivery) {
            (Self::Approved { .. }, Delivery::Received) => {
                let member = enrolled.context("approved joiner missing from the roster")?;
                ensure!(
                    member.public_key == joiner.public_key(),
                    "wrong device enrolled"
                );
                let grant = grant.context("approved joiner missing key envelopes")?;
                ensure!(
                    joiner.decrypt_envelope(&grant.secrets_key)? == device.keys.secrets_key,
                    "wrong secrets key"
                );
                ensure!(
                    joiner.decrypt_envelope(&grant.members_key)? == device.keys.members_key,
                    "wrong members key"
                );
            }
            (Self::Denied { .. }, _) | (_, Delivery::BeforePush) => {
                ensure!(
                    enrolled.is_none() && grant.is_none(),
                    "unapproved joiner received access"
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Delivery {
    BeforePush,
    Received,
}

struct Observation<'a> {
    device: &'a EventLogDevice,
    joiner: &'a AppKey,
    delivery: Delivery,
}

struct DeliveryOrder<'a> {
    before: &'a [Transfer],
    after: &'a [Transfer],
}

impl DeliveryOrder<'_> {
    fn run(&self, request: LocalAnswer<'_>) -> anyhow::Result<()> {
        let joiner = request.joiner;
        let prepared = self
            .before
            .iter()
            .copied()
            .try_fold(Replicas::start()?, Replicas::transfer)?;
        let AnsweredReplicas {
            mut replicas,
            outcome,
        } = prepared.answer(request)?;
        outcome
            .observe(&Observation {
                device: &replicas.genesis,
                joiner,
                delivery: Delivery::Received,
            })
            .context("local answer")?;

        let mut delivery = Delivery::BeforePush;
        for step in self.after {
            replicas = replicas.transfer(*step)?;
            match step {
                Transfer::GenesisPush => delivery = Delivery::Received,
                Transfer::PeerPull | Transfer::PeerRetry => {
                    outcome
                        .observe(&Observation {
                            device: &replicas.peer,
                            joiner,
                            delivery,
                        })
                        .context("intermediate peer pull")?;
                }
            }
        }

        // Even permutations ending in an offline write must converge after
        // the next successful provider round trip.
        let caught_up = replicas
            .transfer(Transfer::GenesisPush)?
            .transfer(Transfer::PeerPull)?;
        outcome
            .observe(&Observation {
                device: &caught_up.peer,
                joiner,
                delivery: Delivery::Received,
            })
            .context("peer after catch-up")
    }
}

impl Answer {
    /// # Errors
    /// Returns the first failed step or inconsistent replay with its delivery order.
    pub fn check_delivery_orders(&self) -> anyhow::Result<()> {
        let joiner = AppKey::generate()?;
        let steps: &[Transfer] = match self {
            Self::Approve => &[
                Transfer::GenesisPush,
                Transfer::PeerPull,
                Transfer::PeerRetry,
            ],
            Self::Deny => &[Transfer::GenesisPush, Transfer::PeerPull],
        };
        for order in Transfer::permutations(steps) {
            for position in 0..=order.len() {
                let (before, after) = order.split_at(position);
                DeliveryOrder { before, after }
                    .run(LocalAnswer {
                        joiner: &joiner,
                        answer: self,
                    })
                    .with_context(|| format!("{before:?} -> local answer -> {after:?}"))?;
            }
        }
        Ok(())
    }
}

impl Transfer {
    fn permutations(steps: &[Self]) -> Vec<Vec<Self>> {
        let [_, ..] = steps else {
            return vec![Vec::new()];
        };
        let mut out = Vec::new();
        for index in 0..steps.len() {
            let mut rest = steps.to_vec();
            let first = rest.remove(index);
            out.extend(Self::permutations(&rest).into_iter().map(|mut tail| {
                tail.insert(0, first);
                tail
            }));
        }
        out
    }
}
