//! Check causal-frontier and signature admission before an append is persisted.
//! A security epoch trigger and its checkpoint are admitted together.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{AdmittedEventRows, CheckedEpochPair, CheckedEventAppend};
use crate::NookError;
use nook_core::{EventGraph, EventId, EventInsertStatus, LocalEventStore, VaultOperation};

impl super::VaultEventPersistence<'_> {
    pub(crate) async fn strict_epoch_heads(
        &self,
        expected_epoch: &EventId,
    ) -> Result<Vec<EventId>, NookError> {
        Ok(self.strict_epoch_graph(expected_epoch).await?.heads())
    }

    pub(crate) async fn strict_epoch_graph(
        &self,
        expected_epoch: &EventId,
    ) -> Result<EventGraph, NookError> {
        let store = crate::NookDatabase::load_local_event_store_strict(self.store_id).await?;
        let graph = store.load_graph(self.store_id)?;
        graph.validate_manifest(&store.event_ids().into_iter().collect())?;
        graph.validate_authorizations()?;
        nook_core::VerifiedVaultReconciliation::validate_signing_epoch(&graph, expected_epoch)?;
        Ok(graph)
    }
}

pub(super) struct VaultAppendGraph<'a> {
    graph: EventGraph,
    store_id: &'a str,
}

impl<'a> VaultAppendGraph<'a> {
    pub(super) fn load(local: &LocalEventStore, store_id: &'a str) -> Result<Self, NookError> {
        Ok(Self {
            graph: local.load_graph(store_id)?,
            store_id,
        })
    }
}
impl VaultAppendGraph<'_> {
    pub(super) fn insert(
        self,
        request: CheckedEventAppend<'_>,
    ) -> Result<(EventGraph, AdmittedEventRows), NookError> {
        let event = request.event();
        let Self { graph, store_id } = self;
        if !graph.contains(request.event_id()) {
            let mut current = graph.heads();
            let mut expected = event.body.parents.clone();
            current.sort();
            expected.sort();
            if current != expected {
                return Err(NookError::Database(
                    "Vault changed before the event could commit.".to_owned(),
                ));
            }
        }
        let inserted = graph
            .insert(nook_core::EventGraphInsert {
                event: event.clone(),
                expected_store_id: store_id,
            })
            .map_err(|rejected| rejected.cause)?;
        let graph = inserted.graph;
        match inserted.status {
            EventInsertStatus::Applied | EventInsertStatus::Duplicate => {}
            EventInsertStatus::Quarantined(reason) => {
                return Err(NookError::Database(format!(
                    "Refusing to append unauthorized vault event: {reason}"
                )));
            }
            EventInsertStatus::Pending(reason) => {
                return Err(NookError::Database(format!(
                    "Refusing to append vault event with unresolved parents: {reason:?}"
                )));
            }
        }
        // A new ID can collide with a tombstoned version absent from the live
        // catalog. Validate all writes in this event before storing any bytes.
        if event.body.operations.iter().any(|op| {
            matches!(
                op,
                VaultOperation::SecretCreated { .. } | VaultOperation::SecretReplaced { .. }
            )
        }) {
            nook_core::VaultProjection::from_graph(&graph, store_id)?;
        }
        Ok((graph, AdmittedEventRows::Single(request.bind())))
    }
}
impl VaultAppendGraph<'_> {
    pub(super) fn insert_pair(
        self,
        request: CheckedEpochPair<'_>,
    ) -> Result<(EventGraph, AdmittedEventRows), NookError> {
        let Self {
            mut graph,
            store_id,
        } = self;
        let trigger_id = request.trigger().event_id();
        let checkpoint_id = request.checkpoint().event_id();
        let trigger = request.trigger().event();
        let checkpoint = request.checkpoint().event();
        if !graph.contains(trigger_id) {
            let mut current = graph.heads();
            let mut expected = trigger.body.parents.clone();
            current.sort();
            expected.sort();
            if current != expected {
                return Err(NookError::Database(
                    "Vault changed before the security epoch pair could commit.".to_owned(),
                ));
            }
        } else if !graph.contains(checkpoint_id) && graph.heads() != vec![trigger_id.clone()] {
            return Err(NookError::Database(
                "Vault changed between the security epoch trigger and checkpoint.".to_owned(),
            ));
        }
        for event in [trigger, checkpoint] {
            let inserted = graph
                .insert(nook_core::EventGraphInsert {
                    event: event.clone(),
                    expected_store_id: store_id,
                })
                .map_err(|rejected| rejected.cause)?;
            graph = inserted.graph;
            match inserted.status {
                EventInsertStatus::Applied | EventInsertStatus::Duplicate => {}
                EventInsertStatus::Quarantined(reason) => {
                    return Err(NookError::Database(format!(
                        "Refusing conflicting security epoch event: {reason}"
                    )));
                }
                EventInsertStatus::Pending(reason) => {
                    return Err(NookError::Database(format!(
                        "Refusing security epoch event with unresolved parents: {reason:?}"
                    )));
                }
            }
        }
        let projection = nook_core::VaultProjection::from_graph(&graph, store_id)?;
        if projection.security_conflicts.iter().any(|conflict| {
            conflict.events.contains(trigger_id) || conflict.events.contains(checkpoint_id)
        }) {
            return Err(NookError::Database(
                "Concurrent security epoch transition detected; recovery is required.".to_owned(),
            ));
        }
        Ok((graph, request.bind()))
    }
}
