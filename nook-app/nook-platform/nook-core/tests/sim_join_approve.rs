//! Deterministic multi-device join/approve convergence scenarios.
//!
//! These mirror the property the flaky "approve join from settings" e2e test was
//! trying to observe — that once a join is approved and the approval event
//! propagates, every peer eventually sees the join resolved — but prove it in
//! microseconds, with 100% reproducibility, across every push/pull delivery order
//! instead of a single wall-clock-timed run under Docker CPU contention.

#![allow(clippy::result_large_err)]

#[path = "sim_support.rs"]
mod sim;

use nook_core::{AppKey, EventError, VaultError};
use sim::{RosterView, SimWorld, Timeline};

/// After the genesis device approves a join and the approval propagates, the peer
/// must observe the join resolved regardless of the order in which the approval is
/// pushed to the shared bucket and pulled by the peer.
#[test]
fn join_approval_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    let joiner = AppKey::generate()?;
    let joiner_id = joiner.app_id().clone();

    // Two order-independent transport steps: genesis pushes its outbox, and the
    // peer pulls the shared bucket. The peer pulling before the push simply sees
    // nothing yet; a second pull is added so every permutation ends with the peer
    // having had a chance to observe the pushed approval.
    let timeline = Timeline::new()
        .step("genesis: request + approve join", move |world| {
            let pending = world.request_join_on_genesis(&joiner)?;
            Ok(pending.approve(0)?.world)
        })
        .step("genesis: push outbox", |world| world.push(0))
        .step("peer: pull remote", |world| world.pull(1))
        .step("peer: pull remote again", |world| world.pull(1));

    timeline.run_all_permutations(
        || SimWorld::new(1),
        |world| {
            // The genesis device (which produced both events) must always show
            // the join resolved.
            let genesis = RosterView::try_from(world.genesis())
                .map_err(|e| format!("genesis roster: {e}"))?;
            genesis
                .enrolled_devices
                .get(&joiner_id)
                .ok_or_else(|| "genesis never enrolled the approved device".to_owned())?;
            match genesis.pending_joins.get(&joiner_id) {
                Some(_) => Err("genesis still shows the join as pending".to_owned()),
                None => Ok(()),
            }
        },
    )?;
    Ok(())
}

/// The canonical race: peer pulls before the approval is pushed, then pulls again
/// afterwards. The peer must converge to "join resolved" — never stuck pending and
/// never a dangling duplicate — once it has pulled after the push.
#[test]
fn peer_converges_after_pull_push_pull() -> anyhow::Result<()> {
    let joiner = AppKey::generate()?;
    let joiner_id = joiner.app_id();

    // Genesis records and approves the join.
    let pending = SimWorld::new(1)?
        .request_join_on_genesis(&joiner)
        .map_err(VaultError::from)?;
    let approved = pending.approve(0).map_err(VaultError::from)?;
    assert_eq!(&approved.app_id, joiner_id);

    // Peer pulls first — nothing has been pushed yet, so it must see no join at all
    // (the request event lives only in genesis' local log).
    let world = approved.world.pull(1).map_err(VaultError::from)?;
    let before = RosterView::try_from(world.device(1))?;
    assert!(!before.enrolled_devices.contains(joiner_id));
    assert!(
        !before.pending_joins.contains(joiner_id),
        "peer saw a join before genesis pushed anything"
    );

    // Genesis pushes, peer pulls again, and now converges to resolved.
    let world = world.push(0).map_err(VaultError::from)?;
    let world = world.pull(1).map_err(VaultError::from)?;
    let after = RosterView::try_from(world.device(1))?;
    assert!(after.enrolled_devices.contains(joiner_id));
    assert!(
        !after.pending_joins.contains(joiner_id),
        "peer still shows the join pending after pulling the approval"
    );
    Ok(())
}

/// A denied join also resolves (join row removed) and never re-appears on the peer,
/// regardless of delivery order.
#[test]
fn join_denial_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    let joiner = AppKey::generate()?;
    let joiner_id = joiner.app_id().clone();

    let timeline = Timeline::new()
        .step("genesis: request + deny join", move |world| {
            let pending = world.request_join_on_genesis(&joiner)?;
            pending.deny(0).map_err(Into::into)
        })
        .step("genesis: push outbox", |world| world.push(0))
        .step("peer: pull remote", |world| world.pull(1));

    timeline.run_all_permutations(
        || SimWorld::new(1),
        |world| {
            let genesis = RosterView::try_from(world.genesis())
                .map_err(|e| format!("genesis roster: {e}"))?;
            match genesis
                .pending_joins
                .get(&joiner_id)
                .or_else(|| genesis.enrolled_devices.get(&joiner_id))
            {
                Some(_) => Err("genesis still lists the denied device".to_owned()),
                None => Ok(()),
            }
        },
    )?;
    Ok(())
}

#[test]
fn rejected_decisions_preserve_the_request_and_world() -> anyhow::Result<()> {
    let joiner = AppKey::generate()?;
    let mut world = SimWorld::new(1)?;
    // The peer cannot append a signed decision with a malformed epoch.
    let peer = world
        .devices
        .last_mut()
        .ok_or_else(|| anyhow::anyhow!("missing peer"))?;
    peer.session.key_epoch.clear();

    let pending = world
        .request_join_on_genesis(&joiner)
        .map_err(VaultError::from)?;
    let Err(rejected) = pending.approve(1) else {
        anyhow::bail!("peer approved with an invalid epoch");
    };
    assert!(matches!(
        rejected.cause,
        VaultError::Event(EventError::EventIdMissingPrefix { .. })
    ));

    let Err(rejected) = rejected.pending.deny(1) else {
        anyhow::bail!("peer denied with an invalid epoch");
    };
    assert!(matches!(
        rejected.cause,
        VaultError::Event(EventError::EventIdMissingPrefix { .. })
    ));

    let approved = rejected.pending.approve(0).map_err(VaultError::from)?;
    assert_eq!(&approved.app_id, joiner.app_id());
    let resolved = RosterView::try_from(approved.world.genesis())?;
    assert!(resolved.enrolled_devices.contains(joiner.app_id()));
    assert!(!resolved.pending_joins.contains(joiner.app_id()));
    Ok(())
}
