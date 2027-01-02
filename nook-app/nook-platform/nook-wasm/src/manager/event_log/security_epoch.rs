#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
use super::{BuiltVaultEvent, NookError, NookVaultManager, VaultOperation};
use crate::EventDbSaveKeyEpoch;
use crate::NookDatabase;
use crate::storage::event_db::{
    EpochPairAppend, EventAppend, StoredKeyEpoch, VaultEventPersistence,
};
use crate::storage::keyring::{
    KeyringReconciliationStore, PendingKeyringRotation, ReconciliationIntent,
};
use nook_core::{
    AppId, EventId, KeyringVaultEventId, ProjectionEpoch, RotatedVaultSecrets,
    SignedRotationEvents, StoreId, SymmetricKey, VaultKeyRotation, VaultKeys,
    VaultMetaGraphProjection,
};
use nook_core::{EventStorageBytes, EventStorageDocument, VaultEvent};
use serde::Deserialize;

pub(in crate::manager) enum EpochRevocation {
    Member(nook_core::VaultMember),
    // A removed keyring holder can have an epoch grant without a vault roster row.
    KeyringHolder(AppId),
}

struct RotationSnapshot {
    frontier: RotationFrontier,
    revoked: AppId,
    records: Vec<nook_core::StoredSecretRecord>,
}

impl EpochRevocation {
    async fn snapshot(self, manager: &mut NookVaultManager) -> Result<RotationSnapshot, NookError> {
        let previous_key_epoch = manager.ensure_key_epoch().await?;
        let mut graph = VaultEventPersistence::from(manager.vault.store_id.as_str())
            .strict_epoch_graph(&previous_key_epoch)
            .await?;
        let heads = graph.heads();
        let previous_checkpoint = match heads.as_slice() {
            [] => {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::VaultEventLogRequired,
                ));
            }
            [head] => head.clone(),
            _ => {
                let merged = manager
                    .append_observed_operations(Vec::new(), heads)
                    .await?;
                graph = VaultEventPersistence::from(manager.vault.store_id.as_str())
                    .strict_epoch_graph(&previous_key_epoch)
                    .await?;
                merged
            }
        };
        let frontier = RotationFrontier {
            previous_key_epoch,
            previous_checkpoint,
        };
        // A same-epoch write can advance a sole head without refreshing this
        // session's records. Replay the exact parent, including a new merge,
        // before removing the member from the rows that will be re-encrypted.
        frontier.require_frontier(&graph.heads())?;
        manager.apply_loaded_event_projection(&graph)?;
        let records = manager.stored_records_snapshot()?;
        match self {
            Self::Member(member) => {
                let remaining = nook_core::VaultMember::revoke_vault_member(
                    nook_core::RevokeVaultMemberRequest {
                        records: &records,
                        members_key: &manager.vault.crypto.keys()?.members_key,
                        auth_id: &member.auth_id,
                    },
                )?;
                Ok(RotationSnapshot {
                    frontier,
                    revoked: member.device_id,
                    records: remaining,
                })
            }
            Self::KeyringHolder(revoked) => Ok(RotationSnapshot {
                frontier,
                revoked,
                records,
            }),
        }
    }
}

enum EpochPublication {
    Unpublished,
    Published(KeyringVaultEventId),
}

struct RotationFrontier {
    previous_key_epoch: EventId,
    previous_checkpoint: EventId,
}

struct PreparedEpochRotation {
    revoked: AppId,
    frontier: RotationFrontier,
    rotation: RotatedVaultSecrets,
}

struct PersistedSecurityEpochRecoveryPlan {
    store_id: StoreId,
    plan: SecurityEpochRecoveryPlan,
    plan_envelope: nook_core::AgeArmoredCiphertext,
    publication: EpochPublication,
}

// Only an admitted trigger can start checkpoint decoding. Neither stage keeps
// the already decoded YAML alongside the events it produced.
struct RecoveredEpochTrigger {
    keys: VaultKeys,
    key_epoch: KeyringVaultEventId,
    trigger_event: BuiltVaultEvent,
    trigger_event_id: EventId,
    pending_checkpoint: EventStorageDocument,
}

struct RecoveredEpochPair {
    key_epoch: KeyringVaultEventId,
    checkpoint: KeyringVaultEventId,
    material: EpochMaterial,
}

struct EpochMaterial {
    keys: VaultKeys,
    trigger_event: BuiltVaultEvent,
    trigger_event_id: EventId,
    checkpoint_event: BuiltVaultEvent,
    checkpoint_id: EventId,
}

struct CommittedSecurityEpochExecution {
    store_id: StoreId,
    pair: RecoveredEpochPair,
}

struct EpochReceipt {
    store_id: StoreId,
    key_epoch: KeyringVaultEventId,
    checkpoint: KeyringVaultEventId,
}

enum EpochAdoption {
    Advanced(EpochReceipt),
    Prepared(EpochReceipt, Box<EpochMaterial>),
}

pub(in crate::manager) enum SecurityEpochRotationFailure {
    BeforeCommit(NookError),
    AfterCommit(NookError),
}

impl From<SecurityEpochRotationFailure> for NookError {
    fn from(failure: SecurityEpochRotationFailure) -> Self {
        match failure {
            SecurityEpochRotationFailure::BeforeCommit(error)
            | SecurityEpochRotationFailure::AfterCommit(error) => error,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SecurityEpochRecoveryPlan {
    new_secrets_key: SymmetricKey,
    new_members_key: SymmetricKey,
    trigger_event_yaml: EventStorageDocument,
    checkpoint_event_yaml: EventStorageDocument,
}

impl SecurityEpochRecoveryPlan {
    fn seal_for(
        &self,
        identity: &nook_core::AppKey,
    ) -> Result<nook_core::AgeArmoredCiphertext, NookError> {
        nook_core::EpochRecoveryDocuments {
            new_secrets_key: &self.new_secrets_key,
            new_members_key: &self.new_members_key,
            trigger: &self.trigger_event_yaml,
            checkpoint: &self.checkpoint_event_yaml,
        }
        .seal_for(identity)
        .map_err(|error| match error {
            source @ nook_core::MultiDeviceError::AuthEnvelopesSerialize(_) => {
                crate::manager::ManagerError::EpochEnvelope { source }.into()
            }
            other => NookError::from(other),
        })
    }
}
impl TryFrom<EventStorageDocument> for BuiltVaultEvent {
    type Error = NookError;

    fn try_from(document: EventStorageDocument) -> Result<Self, Self::Error> {
        let bytes = EventStorageBytes::from(document);
        let event = VaultEvent::parse_event_storage_bytes(&bytes)?;
        Ok(Self { event, bytes })
    }
}

impl NookVaultManager {
    fn fail_closed_after_committed_security_epoch(
        &mut self,
        error: NookError,
    ) -> SecurityEpochRotationFailure {
        self.reset_vault_session();
        SecurityEpochRotationFailure::AfterCommit(error)
    }

    async fn prepare_security_epoch_rotation(
        &mut self,
        revocation: EpochRevocation,
    ) -> Result<PreparedEpochRotation, NookError> {
        self.activate_event_log_mode().await?;
        let RotationSnapshot {
            frontier,
            revoked,
            records: records_snapshot,
        } = revocation.snapshot(self).await?;
        let old_keys = self.vault.crypto.keys()?;
        let rotation = VaultKeyRotation {
            records: &records_snapshot,
            old_keys,
            name: &self.vault.projected_name,
            revoked: &revoked,
        }
        .rotate()?;
        Ok(PreparedEpochRotation {
            revoked,
            frontier,
            rotation,
        })
    }
}

impl RotationFrontier {
    fn require_frontier(&self, parents: &[EventId]) -> Result<(), NookError> {
        match parents {
            [parent] if parent == &self.previous_checkpoint => Ok(()),
            _ => Err(NookError::Database(
                "Vault changed while preparing security epoch rotation; retry.".to_owned(),
            )),
        }
    }
}

impl NookVaultManager {
    async fn persist_security_epoch_recovery_plan(
        &mut self,
        prepared: PreparedEpochRotation,
    ) -> Result<PersistedSecurityEpochRecoveryPlan, NookError> {
        let frontier = prepared.frontier;
        let parents = VaultEventPersistence::from(self.vault.store_id.as_str())
            .strict_epoch_heads(&frontier.previous_key_epoch)
            .await?;
        frontier.require_frontier(&parents)?;
        let previous_key_epoch = KeyringVaultEventId::try_from(&frontier.previous_key_epoch)?;
        let previous_checkpoint = KeyringVaultEventId::try_from(&frontier.previous_checkpoint)?;
        let previous_epoch = frontier.previous_key_epoch;
        let trigger_event = self
            .build_vault_operations_event(
                vec![VaultOperation::DeviceRevoked {
                    device_id: prepared.revoked,
                }],
                parents,
                previous_epoch,
            )
            .await?;
        let trigger_event_id = trigger_event.event.id()?;
        let checkpoint_event = self
            .build_vault_operations_event(
                vec![VaultOperation::from(&prepared.rotation)],
                vec![trigger_event_id.clone()],
                trigger_event_id,
            )
            .await?;
        let new_keys = prepared.rotation.complete(&SignedRotationEvents {
            trigger: &trigger_event.event,
            checkpoint: &checkpoint_event.event,
        })?;
        let trigger_event_yaml = EventStorageDocument::try_from(trigger_event.bytes)
            .map_err(crate::manager::ManagerError::EventDocument)?;
        let checkpoint_event_yaml = EventStorageDocument::try_from(checkpoint_event.bytes)
            .map_err(crate::manager::ManagerError::EventDocument)?;
        let plan = SecurityEpochRecoveryPlan {
            new_secrets_key: new_keys.secrets_key,
            new_members_key: new_keys.members_key,
            trigger_event_yaml,
            checkpoint_event_yaml,
        };
        let plan_envelope = plan.seal_for(&self.device_identity()?)?;
        let store_id = StoreId::parse(&self.vault.store_id)?;
        KeyringReconciliationStore::from(&store_id)
            .mark(ReconciliationIntent {
                previous_key_epoch: &previous_key_epoch,
                previous_checkpoint: &previous_checkpoint,
                plan_envelope: plan_envelope.clone(),
            })
            .await?;
        Ok(PersistedSecurityEpochRecoveryPlan {
            store_id,
            plan,
            plan_envelope,
            publication: EpochPublication::Unpublished,
        })
    }

    async fn execute_security_epoch_recovery_plan(
        &mut self,
        persisted: PersistedSecurityEpochRecoveryPlan,
    ) -> Result<(), SecurityEpochRotationFailure> {
        let committed = persisted
            .commit(self)
            .await
            .map_err(SecurityEpochRotationFailure::BeforeCommit)?;
        if let Err(error) = committed.complete(self).await {
            return Err(self.fail_closed_after_committed_security_epoch(error));
        }
        Ok(())
    }
}

impl PersistedSecurityEpochRecoveryPlan {
    async fn commit(
        self,
        manager: &mut NookVaultManager,
    ) -> Result<CommittedSecurityEpochExecution, NookError> {
        let trigger = self.plan.recover_trigger(self.publication)?;
        let pair = RecoveredEpochPair::try_from(trigger)?;
        let saved_heads = VaultEventPersistence::from(manager.vault.store_id.as_str())
            .append_epoch_pair(EpochPairAppend {
                trigger: EventAppend {
                    event: &pair.material.trigger_event.event,
                    bytes: pair.material.trigger_event.bytes.clone(),
                },
                checkpoint: EventAppend {
                    event: &pair.material.checkpoint_event.event,
                    bytes: pair.material.checkpoint_event.bytes.clone(),
                },
            })
            .await;
        manager.event_log.heads = match saved_heads {
            Ok(heads) => heads,
            Err(error) => {
                if let Err(abort) = KeyringReconciliationStore::from(&self.store_id)
                    .abort(&self.plan_envelope)
                    .await
                {
                    return Err(crate::manager::ManagerError::EpochAbort {
                        abort: Box::new(abort),
                        append: Box::new(error),
                    }
                    .into());
                }
                return Err(crate::manager::ManagerError::EpochAppend(Box::new(error)).into());
            }
        };
        Ok(CommittedSecurityEpochExecution {
            store_id: self.store_id,
            pair,
        })
    }
}

impl SecurityEpochRecoveryPlan {
    fn recover_trigger(
        self,
        publication: EpochPublication,
    ) -> Result<RecoveredEpochTrigger, NookError> {
        let trigger_event = BuiltVaultEvent::try_from(self.trigger_event_yaml)?;
        let trigger_event_id = trigger_event.event.id()?;
        let key_epoch = KeyringVaultEventId::try_from(&trigger_event_id)?;
        match publication {
            EpochPublication::Published(persisted) if persisted != key_epoch => {
                return Err(NookError::Database(
                    "Persisted security epoch does not match its recovery plan.".to_owned(),
                ));
            }
            EpochPublication::Unpublished | EpochPublication::Published(_) => {}
        }
        Ok(RecoveredEpochTrigger {
            keys: VaultKeys {
                secrets_key: self.new_secrets_key,
                members_key: self.new_members_key,
            },
            key_epoch,
            trigger_event,
            trigger_event_id,
            pending_checkpoint: self.checkpoint_event_yaml,
        })
    }
}

impl TryFrom<RecoveredEpochTrigger> for RecoveredEpochPair {
    type Error = NookError;

    fn try_from(trigger: RecoveredEpochTrigger) -> Result<Self, Self::Error> {
        let checkpoint_event = BuiltVaultEvent::try_from(trigger.pending_checkpoint)?;
        let checkpoint_id = checkpoint_event.event.id()?;
        let checkpoint = KeyringVaultEventId::try_from(&checkpoint_id)?;
        Ok(Self {
            key_epoch: trigger.key_epoch,
            checkpoint,
            material: EpochMaterial {
                keys: trigger.keys,
                trigger_event: trigger.trigger_event,
                trigger_event_id: trigger.trigger_event_id,
                checkpoint_event,
                checkpoint_id,
            },
        })
    }
}

impl CommittedSecurityEpochExecution {
    fn adoption(self, projection: &nook_core::VaultProjection) -> EpochAdoption {
        let receipt = EpochReceipt {
            store_id: self.store_id,
            key_epoch: self.pair.key_epoch,
            checkpoint: self.pair.checkpoint,
        };
        match &projection.epoch {
            ProjectionEpoch::Current(nook_core::KeyEpoch(epoch))
                if epoch != &self.pair.material.trigger_event_id =>
            {
                EpochAdoption::Advanced(receipt)
            }
            ProjectionEpoch::BeforeGenesis | ProjectionEpoch::Current(_) => {
                EpochAdoption::Prepared(receipt, Box::new(self.pair.material))
            }
        }
    }

    async fn complete(self, manager: &mut NookVaultManager) -> Result<(), NookError> {
        let local = NookDatabase::load_local_event_store_strict(&manager.vault.store_id).await?;
        let graph = local.load_graph(&manager.vault.store_id)?;
        let projection = nook_core::VaultProjection::from_graph(&graph, &manager.vault.store_id)?;
        match self.adoption(&projection) {
            EpochAdoption::Advanced(receipt) => {
                let epoch_commit = KeyringReconciliationStore::from(&receipt.store_id)
                    .commit_epoch(&receipt.key_epoch)
                    .await?;
                epoch_commit.commit_checkpoint(&receipt.checkpoint).await?;
                VaultMetaGraphProjection::from(&graph).materialize(&mut manager.vault.meta)?;
                manager.adopt_projected_security_epoch(&projection).await?;
                manager.apply_event_projection_to_session().await?;
                manager.persist_projection_cache().await?;
            }
            EpochAdoption::Prepared(receipt, material) => {
                let epoch_commit = KeyringReconciliationStore::from(&receipt.store_id)
                    .commit_epoch(&receipt.key_epoch)
                    .await?;
                manager.event_log.key_epoch =
                    StoredKeyEpoch::Recorded(material.trigger_event_id.clone());
                NookDatabase::save_key_epoch(EventDbSaveKeyEpoch {
                    store_id: &manager.vault.store_id,
                    epoch: &material.trigger_event_id,
                })
                .await?;
                manager.apply_vault_keys(material.keys)?;
                manager.apply_event_projection_to_session().await?;
                manager
                    .queue_event_outbox_for_current_provider(super::QueuedVaultEvent {
                        event_id: &material.checkpoint_id,
                        bytes: &material.checkpoint_event.bytes,
                    })
                    .await?;
                manager
                    .queue_event_outbox_for_current_provider(super::QueuedVaultEvent {
                        event_id: &material.trigger_event_id,
                        bytes: &material.trigger_event.bytes,
                    })
                    .await?;
                manager.persist_projection_cache().await?;
                epoch_commit.commit_checkpoint(&receipt.checkpoint).await?;
            }
        }
        let identity = manager.device_identity()?;
        manager.ensure_keyring_after_connect(&identity).await?;
        Ok(())
    }
}

impl NookVaultManager {
    pub(in crate::manager) async fn resume_pending_security_epoch_rotation(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<(), NookError> {
        if self.vault.store_id.is_empty() {
            return Ok(());
        }
        let store_id = StoreId::parse(&self.vault.store_id)?;
        let pending = KeyringReconciliationStore::from(&store_id).load().await?;
        let (plan_envelope, publication) = match pending {
            PendingKeyringRotation::Complete => return Ok(()),
            PendingKeyringRotation::Prepared { plan_envelope } => {
                (plan_envelope, EpochPublication::Unpublished)
            }
            PendingKeyringRotation::EpochCommitted {
                key_epoch,
                plan_envelope,
            } => (plan_envelope, EpochPublication::Published(key_epoch)),
        };
        let plan_json = identity.open_utf8(&plan_envelope)?;
        let plan: SecurityEpochRecoveryPlan =
            serde_json::from_str(plan_json.as_str()).map_err(NookError::from)?;
        drop(plan_json);
        self.execute_security_epoch_recovery_plan(PersistedSecurityEpochRecoveryPlan {
            store_id,
            plan,
            plan_envelope,
            publication,
        })
        .await
        .map_err(NookError::from)
    }

    pub(in crate::manager) async fn rotate_security_epoch_classified(
        &mut self,
        revocation: EpochRevocation,
    ) -> Result<(), SecurityEpochRotationFailure> {
        let prepared = self
            .prepare_security_epoch_rotation(revocation)
            .await
            .map_err(SecurityEpochRotationFailure::BeforeCommit)?;
        let persisted = self
            .persist_security_epoch_recovery_plan(prepared)
            .await
            .map_err(SecurityEpochRotationFailure::BeforeCommit)?;
        self.execute_security_epoch_recovery_plan(persisted).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{
        IsoTimestamp, SigningIdentity, VaultEvent, VaultEventBody, VaultEventSchemaVersion,
    };
    use std::slice;
    use wasm_bindgen_test::wasm_bindgen_test;

    impl CommittedSecurityEpochExecution {
        fn fixture() -> anyhow::Result<Self> {
            let trigger = SecurityEpochRecoveryPlan::fixture()?
                .recover_trigger(EpochPublication::Unpublished)?;
            Ok(Self {
                store_id: StoreId::parse("store_epochstate1")?,
                pair: RecoveredEpochPair::try_from(trigger)?,
            })
        }
    }

    impl SecurityEpochRecoveryPlan {
        fn fixture() -> anyhow::Result<Self> {
            let signing = SigningIdentity::generate()?.0;
            let event = VaultEvent::sign(
                VaultEventBody {
                    schema_version: VaultEventSchemaVersion::CURRENT,
                    store_id: StoreId::parse("store_epochstate1")?,
                    actor_id: signing.actor_id()?,
                    actor_signing_public_key: (&signing).into(),
                    parents: Vec::new(),
                    created_at: IsoTimestamp::parse("2026-08-15T00:00:00Z")?,
                    key_epoch: EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?,
                    operations: vec![VaultOperation::VaultCleared],
                },
                signing.signing_key(),
            )?;
            let yaml =
                EventStorageDocument::try_from(VaultEvent::serialize_event_storage_yaml(&event)?)?;
            Ok(Self {
                new_secrets_key: SymmetricKey::generate()?,
                new_members_key: SymmetricKey::generate()?,
                trigger_event_yaml: yaml.clone(),
                checkpoint_event_yaml: yaml,
            })
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn preparation_rejects_persisted_epoch_before_decoding_checkpoint() -> anyhow::Result<()> {
        let mut plan = SecurityEpochRecoveryPlan::fixture()?;
        plan.checkpoint_event_yaml = serde_json::from_str(r#""not an event""#)?;
        let persisted = KeyringVaultEventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
        match plan.recover_trigger(EpochPublication::Published(persisted)) {
            Err(NookError::Database(message)) => {
                assert_eq!(
                    message,
                    "Persisted security epoch does not match its recovery plan."
                );
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("Mismatched persisted epoch was accepted"),
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn rotation_frontier_requires_the_captured_checkpoint() -> anyhow::Result<()> {
        let epoch = EventId::try_from(format!("sha256u:{}", "A".repeat(43)))?;
        let other = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
        let mut frontier = RotationFrontier {
            previous_key_epoch: epoch.clone(),
            previous_checkpoint: epoch,
        };
        assert!(frontier.require_frontier(&[]).is_err());
        assert!(frontier.require_frontier(slice::from_ref(&other)).is_err());
        frontier.previous_checkpoint = other.clone();
        assert!(frontier.require_frontier(&[]).is_err());
        frontier.require_frontier(slice::from_ref(&other))?;
        assert!(frontier.require_frontier(&[other.clone(), other]).is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn recovery_plan_rejects_malformed_checkpoint_after_valid_trigger() -> anyhow::Result<()> {
        let mut plan = SecurityEpochRecoveryPlan::fixture()?;
        plan.checkpoint_event_yaml = serde_json::from_str(r#""not an event""#)?;
        match RecoveredEpochPair::try_from(plan.recover_trigger(EpochPublication::Unpublished)?) {
            Err(NookError::Event(nook_core::EventError::ParseStoredEvent(_))) => {}
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("malformed checkpoint must not be accepted"),
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn recovery_plan_rejects_a_malformed_trigger_before_checkpoint_decode() -> anyhow::Result<()> {
        let mut plan = SecurityEpochRecoveryPlan::fixture()?;
        plan.trigger_event_yaml = serde_json::from_str(r#""not an event""#)?;

        let Err(error) = plan.recover_trigger(EpochPublication::Unpublished) else {
            anyhow::bail!("malformed triggers must fail closed");
        };

        assert!(matches!(
            error,
            NookError::Event(nook_core::EventError::ParseStoredEvent(_))
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn recovery_plan_preparation_accepts_a_matching_persisted_epoch() -> anyhow::Result<()> {
        let plan = SecurityEpochRecoveryPlan::fixture()?;
        let trigger_event = BuiltVaultEvent::try_from(plan.trigger_event_yaml.clone())?;
        let persisted = KeyringVaultEventId::try_from(&trigger_event.event.id()?)?;
        let trigger = plan.recover_trigger(EpochPublication::Published(persisted.clone()))?;
        let pair = RecoveredEpochPair::try_from(trigger)?;
        assert_eq!(pair.key_epoch, persisted);
        assert_eq!(pair.material.trigger_event_id, trigger_event.event.id()?);
        assert_eq!(
            pair.checkpoint,
            KeyringVaultEventId::try_from(&pair.material.checkpoint_event.event.id()?)?
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn classified_rotation_failures_preserve_the_original_error() {
        let before =
            SecurityEpochRotationFailure::BeforeCommit(NookError::Database("before".to_owned()));
        let after =
            SecurityEpochRotationFailure::AfterCommit(NookError::Database("after".to_owned()));
        assert!(
            matches!(NookError::from(before), NookError::Database(message) if message == "before")
        );
        assert!(
            matches!(NookError::from(after), NookError::Database(message) if message == "after")
        );
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn committed_epoch_failure_resets_the_live_session() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = "store_committed_epoch_failure".to_owned();
        manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
        manager.event_log.key_epoch =
            StoredKeyEpoch::Recorded(EventId::from_sha256_hex(&"22".repeat(32))?);

        let failure = manager.fail_closed_after_committed_security_epoch(NookError::Database(
            "post-commit completion failed".to_owned(),
        ));

        assert!(matches!(
            failure,
            SecurityEpochRotationFailure::AfterCommit(_)
        ));
        assert!(manager.vault.store_id.is_empty());
        assert!(manager.vault.crypto.keys().is_err());
        assert_eq!(manager.event_log.key_epoch, StoredKeyEpoch::NotRecorded);
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn wasm_security_epoch_guards_cover_safe_noop_and_projection_paths() -> anyhow::Result<()> {
        let before_genesis = CommittedSecurityEpochExecution::fixture()?;
        assert!(matches!(
            before_genesis.adoption(&nook_core::VaultProjection::default()),
            EpochAdoption::Prepared(..)
        ));
        let current = CommittedSecurityEpochExecution::fixture()?;
        let same = nook_core::VaultProjection {
            epoch: ProjectionEpoch::Current(nook_core::KeyEpoch(
                current.pair.material.trigger_event_id.clone(),
            )),
            ..Default::default()
        };
        assert!(matches!(
            current.adoption(&same),
            EpochAdoption::Prepared(..)
        ));
        let later = EventId::parse(&format!("sha256u:{}", "E".repeat(43)))?;
        let advanced = nook_core::VaultProjection {
            epoch: ProjectionEpoch::Current(nook_core::KeyEpoch(later)),
            ..Default::default()
        };
        assert!(matches!(
            CommittedSecurityEpochExecution::fixture()?.adoption(&advanced),
            EpochAdoption::Advanced(_)
        ));

        assert!(matches!(
            NookError::from(SecurityEpochRotationFailure::BeforeCommit(NookError::Database("before".to_owned()))),
            NookError::Database(message) if message == "before"
        ));
        assert!(matches!(
            NookError::from(SecurityEpochRotationFailure::AfterCommit(NookError::Database("after".to_owned()))),
            NookError::Database(message) if message == "after"
        ));
        Ok(())
    }
}
