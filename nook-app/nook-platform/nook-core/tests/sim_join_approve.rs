//! Deterministic delivery orders for a signed join and its answer.

#[path = "sim_support.rs"]
mod sim;

#[test]
fn join_approval_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    sim::Answer::Approve.check_delivery_orders()
}

#[test]
fn join_denial_converges_across_all_delivery_orders() -> anyhow::Result<()> {
    sim::Answer::Deny.check_delivery_orders()
}
