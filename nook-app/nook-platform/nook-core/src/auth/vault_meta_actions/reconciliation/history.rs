//! Bind an epoch to its signed trigger and commit, independently of the
//! causal head. A later merge or another rotation need not erase the proof
//! of an earlier commit recorded by a pending recovery operation.

use super::{VaultReconciliationCommit, VaultReconciliationRequest};
use crate::{
    EpochCheckpoint, EventGraph, EventId, EventLookup, KeyEpoch, KeyringVaultEventId,
    ProjectionEpoch, StoreId, VaultError, VaultEventBody, VaultHistoryError, VaultOperation,
    VaultProjection, VaultResult,
};
use nook_auth2::{DeviceIdentityFailure, MultiDeviceError, MultiDeviceResult};
use nook_event_log::{EpochCheckpointRequirement, ProjectionIntegrity, SecurityRotationTrigger};
use std::collections::BTreeMap;

pub(super) struct SignedHistory<'a> {
    pub(super) graph: &'a EventGraph,
    pub(super) store_id: &'a StoreId,
    pub(super) key_epoch: &'a EventId,
    pub(super) checkpoint: &'a EventId,
    pub(super) previous_epoch: Option<&'a EventId>,
    recorded: BTreeMap<KeyringVaultEventId, &'a EventId>,
}

impl<'a> SignedHistory<'a> {
    pub(super) fn verify(request: &VaultReconciliationRequest<'a>) -> VaultResult<Self> {
        let graph = request.graph;
        let heads = graph.heads();
        let [head] = heads.as_slice() else {
            return Err(Self::invalid());
        };
        let true = head == request.checkpoint else {
            return Err(Self::invalid());
        };
        let previous_epoch = Self::verify_epochs(graph, request.key_epoch)?;
        let projection = VaultProjection::for_store(graph, request.store_id)
            .map_err(VaultHistoryError::SignedHistory)?;
        match (&projection.epoch, projection.integrity()) {
            (ProjectionEpoch::Current(KeyEpoch(epoch)), ProjectionIntegrity::Resolved)
                if epoch == request.key_epoch => {}
            _ => return Err(Self::invalid()),
        }
        let recorded = graph
            .events()
            .map(|(id, _)| Ok((KeyringVaultEventId::try_from(id)?, id)))
            .collect::<MultiDeviceResult<_>>()?;
        Ok(Self {
            graph,
            store_id: request.store_id,
            key_epoch: request.key_epoch,
            checkpoint: request.checkpoint,
            previous_epoch,
            recorded,
        })
    }

    fn invalid() -> VaultError {
        MultiDeviceError::InvalidDeviceIdentity(DeviceIdentityFailure::SignedHistory).into()
    }

    fn body(graph: &'a EventGraph, id: &EventId) -> VaultResult<&'a VaultEventBody> {
        match graph.get(id) {
            EventLookup::Recorded(event) => Ok(&event.body),
            EventLookup::UnknownEvent => Err(Self::invalid()),
        }
    }

    /// The initial epoch is a signed genesis field, not necessarily an event
    /// ID in the graph. Only a real security checkpoint can advance it. A
    /// merge inherits the newest epoch actually committed by its parents.
    pub(super) fn verify_epochs(
        graph: &'a EventGraph,
        expected: &EventId,
    ) -> VaultResult<Option<&'a EventId>> {
        let complete = graph.pending_events().is_empty() && graph.quarantined().is_empty();
        let true = complete else {
            return Err(Self::invalid());
        };
        // EventGraph admits signed envelopes. Validate the entire set, including
        // parent closure and security triggers, before trusting any projection.
        let ids = graph.events().map(|(id, _)| id.clone()).collect();
        graph
            .validate_manifest(&ids)
            .map_err(VaultHistoryError::SignedHistory)?;
        let order = graph
            .topological_order()
            .map_err(VaultHistoryError::SignedHistory)?;
        let Some(root) = order.first() else {
            return Err(Self::invalid());
        };
        let genesis = Self::body(graph, root)?;
        let mut current = &genesis.key_epoch;
        let mut previous = None;
        let mut latest = EpochCheckpoint::Unrotated;
        let mut epochs = BTreeMap::from([(current, 0)]);
        let mut closing_commits = BTreeMap::new();
        for id in order.iter().skip(1) {
            let event = Self::body(graph, id)?;
            match event
                .epoch_checkpoint_requirement()
                .map_err(VaultHistoryError::SignedHistory)?
            {
                EpochCheckpointRequirement::NotRequired => {
                    let mut inherited = None;
                    for parent in &event.parents {
                        let epoch = &Self::body(graph, parent)?.key_epoch;
                        let rank = epochs.get(epoch).ok_or_else(Self::invalid)?;
                        inherited = inherited.max(Some((rank, epoch)));
                    }
                    match inherited {
                        Some((_, epoch)) if epoch == &event.key_epoch => {}
                        _ => return Err(Self::invalid()),
                    }
                }
                EpochCheckpointRequirement::SecurityRotationParent(trigger_id) => {
                    let trigger = Self::body(graph, trigger_id)?;
                    match trigger.security_rotation_trigger() {
                        SecurityRotationTrigger::DeviceRevoked
                            if &trigger.key_epoch == current
                                && !epochs.contains_key(trigger_id) => {}
                        _ => return Err(Self::invalid()),
                    }
                    closing_commits.insert(current, id);
                    previous = Some(current);
                    current = trigger_id;
                    latest = EpochCheckpoint::Committed(id.clone());
                    epochs.insert(current, epochs.len());
                }
            }
        }
        // Inheritance proves that a grant descends from its opening checkpoint.
        // It must also precede the checkpoint that retires that epoch. A grant
        // descending from the trigger alone can be concurrent with its commit,
        // even when a later merge has already adopted the rotated epoch.
        for (id, event) in graph.events() {
            let Some(commit) = closing_commits.get(&event.body.key_epoch) else {
                continue;
            };
            let grants_keys = event
                .body
                .operations
                .iter()
                .any(|op| matches!(op, VaultOperation::JoinApproved { .. }));
            let true = (!grants_keys || graph.is_ancestor(id, commit)) else {
                return Err(Self::invalid());
            };
        }
        let committed = graph
            .current_epoch_checkpoint()
            .map_err(VaultHistoryError::SignedHistory)?;
        (latest == committed && current == expected)
            .then_some(previous)
            .ok_or_else(Self::invalid)
    }

    pub(super) fn recorded_event(&self, id: &KeyringVaultEventId) -> Option<&EventId> {
        self.recorded.get(id).copied()
    }

    pub(super) fn validate_commit(&self, marker: VaultReconciliationCommit<'_>) -> VaultResult<()> {
        let commit_id = self
            .recorded_event(marker.checkpoint)
            .ok_or_else(Self::invalid)?;
        let commit = Self::body(self.graph, commit_id)?;
        let EpochCheckpointRequirement::SecurityRotationParent(trigger_id) = commit
            .epoch_checkpoint_requirement()
            .map_err(VaultHistoryError::SignedHistory)?
        else {
            return Err(Self::invalid());
        };
        let trigger = Self::body(self.graph, trigger_id)?;
        let predecessor_matches = match trigger.parents.as_slice() {
            [parent] => self.recorded_event(marker.previous_checkpoint) == Some(parent),
            [] => marker.previous_checkpoint == marker.previous_key_epoch,
            _ => false,
        };
        (marker.store_id == self.store_id
            && self.recorded_event(marker.key_epoch) == Some(trigger_id)
            && &KeyringVaultEventId::try_from(&trigger.key_epoch)? == marker.previous_key_epoch
            && predecessor_matches
            && self.graph.is_ancestor(commit_id, self.checkpoint))
        .then_some(())
        .ok_or_else(Self::invalid)
    }
}
