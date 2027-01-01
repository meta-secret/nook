//! Approve only the durable request the session saw. The same graph supplies
//! the roster and the parents that `IndexedDB` rechecks in the write transaction.

use super::NookVaultManager;
use crate::{NookDatabase, NookError};
use nook_core::{
    AppId, AppKey, EventId, ExtensionJoinApproval, JoinRequest, JoinRequestApproval, MemberLabel,
    MultiDeviceError, VaultMetaGraphProjection, VaultMetaState, VaultOperation,
};

/// Admit the installation before parsing applicant input. The same manager
/// stays borrowed through grant verification and publication.
pub(super) struct ApprovalSession<'a> {
    manager: &'a mut NookVaultManager,
    approver: AppKey,
}

impl<'a> TryFrom<&'a mut NookVaultManager> for ApprovalSession<'a> {
    type Error = NookError;

    fn try_from(manager: &'a mut NookVaultManager) -> Result<Self, Self::Error> {
        let approver = manager.device_identity()?;
        Ok(Self { manager, approver })
    }
}

pub(super) enum JoinApproval {
    Pending(JoinRequest),
    Extension {
        join: JoinRequest,
        label: MemberLabel,
    },
}

/// Only an approval against the projected graph can reach this state. Keep
/// the session borrowed so publication cannot target a different vault.
pub(super) struct StagedApproval<'a> {
    manager: &'a mut NookVaultManager,
    parents: Vec<EventId>,
    operation: VaultOperation,
}

impl<'a> ApprovalSession<'a> {
    pub(super) async fn pending(self, id: &AppId) -> Result<StagedApproval<'a>, NookError> {
        let join = self
            .manager
            .vault
            .meta
            .joins
            .get(id)
            .cloned()
            .ok_or_else(|| NookError::Database("Join request not found.".to_owned()))?;
        self.stage(JoinApproval::Pending(join)).await
    }

    pub(super) async fn stage(
        self,
        approval: JoinApproval,
    ) -> Result<StagedApproval<'a>, NookError> {
        let Self { manager, approver } = self;
        manager.ensure_event_log_ready().await?;
        let store_id = &manager.vault.store_id;
        let store = NookDatabase::load_local_event_store_strict(store_id).await?;
        let graph = store.load_graph(store_id)?;
        let keys = manager.vault.crypto.keys()?;
        let mut projected = VaultMetaState::default();
        VaultMetaGraphProjection::from(&graph)
            .materialize_unlocked(&mut projected, &keys.members_key)?;
        let approved = match approval {
            JoinApproval::Pending(join) => {
                // The session supplies the request the user reviewed. The
                // projection independently checks all fields, including the
                // signing key and timestamp, before issuing any envelopes.
                projected.approve_pending_join(JoinRequestApproval {
                    keys,
                    approver: &approver,
                    join,
                })?
            }
            JoinApproval::Extension { join, label } => {
                // An extension is an out-of-band addition. Refuse an in-band
                // application seen locally even if another tab has denied it.
                match (
                    manager.vault.meta.joins.get(&join.device_id),
                    projected.joins.get(&join.device_id),
                ) {
                    (Some(pending), Some(current)) if current == pending => {
                        return Err(MultiDeviceError::InvalidMemberId.into());
                    }
                    (Some(_), Some(_) | None) => {
                        return Err(MultiDeviceError::DeviceNotFound.into());
                    }
                    (None, Some(_) | None) => {}
                }
                projected.approve_extension_join(ExtensionJoinApproval {
                    approval: JoinRequestApproval {
                        keys,
                        approver: &approver,
                        join,
                    },
                    label,
                })?
            }
        };
        Ok(StagedApproval {
            manager,
            parents: graph.heads(),
            operation: VaultOperation::from(approved),
        })
    }
}

impl StagedApproval<'_> {
    pub(super) async fn commit(self) -> Result<(), NookError> {
        // Successful publication replays the committed graph into the manager.
        // A denied append drops only this provisional operation.
        self.manager
            .append_observed_operations(vec![self.operation], self.parents)
            .await?;
        Ok(())
    }
}
