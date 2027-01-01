//! Deterministic delivery orders for a signed join and its answer.

#[path = "sim_support.rs"]
mod sim;

use nook_core::{AppKey, ValidationError, VaultError, VaultMetaGraphProjection, VaultMetaState};
use sim::{EventLogDevice, JoinApplicant};

#[test]
fn join_approval_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    sim::Answer::Approve.check_delivery_orders()
}

#[test]
fn join_denial_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    sim::Answer::Deny.check_delivery_orders()
}

#[test]
fn rejected_decisions_preserve_the_request_and_world() -> anyhow::Result<()> {
    let joiner = AppKey::generate()?;
    let genesis = EventLogDevice::genesis("genesis")?;
    let mut peer = EventLogDevice::replica_of(&genesis)?;
    // Epoch identifiers are typed. A malformed store id still prevents the
    // peer from signing either answer and must leave the request available.
    peer.session.store_id.clear();
    let pending = genesis
        .request_join(&JoinApplicant {
            key: &joiner,
            label: "",
        })
        .map_err(VaultError::from)?;
    let Err(rejected) = pending.join.approve(peer) else {
        anyhow::bail!("peer approved with an invalid store id");
    };
    assert!(matches!(
        rejected.cause,
        VaultError::Validation(ValidationError::StoreIdInvalid)
    ));
    assert!(rejected.device.session.store.event_ids().is_empty());

    let Err(rejected) = rejected.pending.deny(rejected.device) else {
        anyhow::bail!("peer denied with an invalid store id");
    };
    assert!(matches!(
        rejected.cause,
        VaultError::Validation(ValidationError::StoreIdInvalid)
    ));
    assert!(rejected.device.session.store.event_ids().is_empty());

    let approved = rejected
        .pending
        .approve(pending.device)
        .map_err(VaultError::from)?;
    let graph = approved
        .device
        .session
        .store
        .load_graph(approved.device.store_id())?;
    let mut resolved = VaultMetaState::default();
    VaultMetaGraphProjection::from(&graph)
        .materialize(&mut resolved)
        .map_err(VaultError::from)?;
    assert!(resolved.enrolled_devices.contains_key(joiner.app_id()));
    assert!(!resolved.joins.contains_key(joiner.app_id()));
    Ok(())
}
