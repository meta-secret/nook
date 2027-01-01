#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Vault-scoped reconciliation marker persistence and guarded cleanup.
use super::super::indexed_db;
use crate::NookError;
use crate::StoredStringRecord;
use crate::{IndexedDbUpdate, NookDatabase};
use indexed_db::{AtomicStringWrite, StringUpdateGuard, StringUpdateResult};
use nook_core::{AgeArmoredCiphertext, KeyringVaultEventId, StoreId};
use rexie::TransactionMode;
mod progress;
mod resolution;
pub(crate) use progress::PendingKeyringReconciliation;
use progress::{PendingKeyringReconciliationProgress, ReconciliationUpdate};
pub(crate) use resolution::{ConnectedVaultReconciliation, KeyringReconciliationProgress};
#[cfg(all(test, target_arch = "wasm32"))]
mod fixture {
    //! Signed browser fixture exercising the real graph, journal and directory boundaries.
    use super::{ConnectedVaultReconciliation, KeyringReconciliationStore, ReconciliationIntent};
    use crate::storage::event_db::{
        EpochPairAppend, EventAppend, RemoteEventUnion, VaultEventPersistence,
    };
    use crate::{
        KeyringDbEnsureLocalKeyringForAppKey, NookDatabase, NookError, StoredStringRecord,
    };
    use nook_auth2::Sha256Hex;
    use nook_core::{
        AppKey, AppendEventInput, CanonicalEventBodyBytes, EpochMetadataState, EpochVaultName,
        EventId, EventStorageBytes, IsoTimestamp, KeyringVaultBinding, KeyringVaultDekEpoch,
        KeyringVaultEventId, MemberLabel, SigningIdentity, StoreId, VaultEvent, VaultKeys,
        VaultOperation,
    };

    pub(super) struct SignedFrontier {
        pub(super) key_epoch: EventId,
        pub(super) checkpoint: EventId,
    }

    pub(super) struct SignedVault {
        pub(super) store_id: StoreId,
        pub(super) app_key: AppKey,
        signer: SigningIdentity,
    }

    struct EventInput {
        parents: Vec<EventId>,
        key_epoch: EventId,
        operations: Vec<VaultOperation>,
    }

    struct SignedEvent {
        event: VaultEvent,
        bytes: EventStorageBytes,
    }

    impl<'a> From<&'a SignedEvent> for EventAppend<'a> {
        fn from(signed: &'a SignedEvent) -> Self {
            Self {
                event: &signed.event,
                bytes: signed.bytes.clone(),
            }
        }
    }

    impl SignedVault {
        pub(super) async fn new() -> Result<Self, NookError> {
            NookDatabase::clear_vault_db().await?;
            let app_key = AppKey::generate()?;
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &app_key,
                label: "Personal",
            })
            .await?;
            let (signer, _) = SigningIdentity::generate()?;
            Ok(Self {
                store_id: StoreId::generate()?,
                app_key,
                signer,
            })
        }

        fn event(&self, input: EventInput) -> Result<SignedEvent, NookError> {
            self.event_at(input, "2026-10-07T00:00:00Z")
        }

        fn event_at(&self, input: EventInput, at: &str) -> Result<SignedEvent, NookError> {
            let signed = AppendEventInput {
                store_id: &self.store_id,
                signing_identity: &self.signer,
                parents: input.parents.into(),
                created_at: &IsoTimestamp::try_from(at.to_owned())?,
                key_epoch: &input.key_epoch,
                operations: input.operations,
            }
            .build()?;
            let bytes = nook_core::EventStorageBytes::try_from(&signed)?;
            let event = nook_core::VaultEvent::from(signed);
            Ok(SignedEvent { event, bytes })
        }

        pub(super) async fn fork(&self, frontier: &SignedFrontier) -> Result<(), NookError> {
            let mut events = Vec::new();
            for at in ["2026-10-07T00:00:01Z", "2026-10-07T00:00:02Z"] {
                let branch = self.event_at(
                    EventInput {
                        parents: vec![frontier.checkpoint.clone()],
                        key_epoch: frontier.key_epoch.clone(),
                        operations: Vec::new(),
                    },
                    at,
                )?;
                events.push((branch.event.id()?, branch.bytes.as_ref().to_vec()));
            }
            VaultEventPersistence::from(&self.store_id)
                .union_remote(RemoteEventUnion { events: &events })
                .await?;
            Ok(())
        }

        pub(super) async fn genesis(&self) -> Result<SignedFrontier, NookError> {
            let keys = VaultKeys::generate()?;
            let recipient = self.app_key.public_key();
            let key_epoch = EventId::from_body_bytes(&CanonicalEventBodyBytes::from(
                b"signed reconciliation genesis".to_vec(),
            ));
            let root = self.event(EventInput {
                parents: Vec::new(),
                key_epoch: key_epoch.clone(),
                operations: vec![
                    VaultOperation::VaultImported {
                        source_content_hash: Sha256Hex::from_bytes(b"fixture"),
                        secrets: Vec::new(),
                    },
                    VaultOperation::JoinApproved {
                        device_id: self.app_key.app_id().clone(),
                        encryption_public_key: self.app_key.public_key(),
                        signing_public_key: (&self.signer).into(),
                        label: MemberLabel::from("Owner".to_owned()),
                        secrets_key_ciphertext: keys.secrets_key.seal_for(&recipient)?,
                        members_key_ciphertext: keys.members_key.seal_for(&recipient)?,
                    },
                ],
            })?;
            VaultEventPersistence::from(&self.store_id)
                .append((&root).into())
                .await?;
            Ok(SignedFrontier {
                key_epoch,
                checkpoint: root.event.id()?,
            })
        }

        pub(super) async fn rotate(
            &self,
            previous: &SignedFrontier,
        ) -> Result<SignedFrontier, NookError> {
            let trigger = self.event(EventInput {
                parents: vec![previous.checkpoint.clone()],
                key_epoch: previous.key_epoch.clone(),
                operations: vec![VaultOperation::DeviceRevoked {
                    device_id: AppKey::generate()?.app_id().clone(),
                }],
            })?;
            let key_epoch = trigger.event.id()?;
            let keys = VaultKeys::generate()?;
            let grant = self
                .app_key
                .auth_record(&keys.secrets_key, &keys.members_key)?;
            let checkpoint = self.event(EventInput {
                parents: vec![key_epoch.clone()],
                key_epoch: key_epoch.clone(),
                operations: vec![VaultOperation::EpochCheckpoint {
                    vault_name: EpochVaultName::Unnamed,
                    secrets: Vec::new(),
                    members_checkpoint_hash: Sha256Hex::from_bytes(b"fixture checkpoint"),
                    rotated_meta_records: EpochMetadataState::from(vec![grant]),
                }],
            })?;
            VaultEventPersistence::from(&self.store_id)
                .append_epoch_pair(EpochPairAppend {
                    trigger: (&trigger).into(),
                    checkpoint: (&checkpoint).into(),
                })
                .await?;
            Ok(SignedFrontier {
                key_epoch,
                checkpoint: checkpoint.event.id()?,
            })
        }

        pub(super) fn reconciliation<'a>(
            &'a self,
            frontier: &'a SignedFrontier,
        ) -> ConnectedVaultReconciliation<'a> {
            ConnectedVaultReconciliation {
                store_id: &self.store_id,
                key_epoch: &frontier.key_epoch,
                app_key: &self.app_key,
                label: "Personal",
            }
        }

        pub(super) async fn committed_rotation(&self) -> Result<SignedFrontier, NookError> {
            let previous = self.genesis().await?;
            self.reconciliation(&previous).reconcile().await?;
            let journal = KeyringReconciliationStore::from(&self.store_id);
            journal
                .mark(ReconciliationIntent {
                    previous_key_epoch: &KeyringVaultEventId::try_from(&previous.key_epoch)?,
                    previous_checkpoint: &KeyringVaultEventId::try_from(&previous.checkpoint)?,
                    plan_envelope: self.app_key.seal_utf8("rotation-plan")?,
                })
                .await?;
            let next = self.rotate(&previous).await?;
            journal
                .commit_epoch(&KeyringVaultEventId::try_from(&next.key_epoch)?)
                .await?
                .commit_checkpoint(&KeyringVaultEventId::try_from(&next.checkpoint)?)
                .await?;
            Ok(next)
        }

        pub(super) async fn marker(&self) -> Result<StoredStringRecord, NookError> {
            KeyringReconciliationStore::from(&self.store_id)
                .read_marker()
                .await
        }

        pub(super) async fn assert_bound(
            &self,
            expected: &SignedFrontier,
        ) -> Result<(), NookError> {
            let directory = NookDatabase::load_keyring_directory().await?;
            let [record] = directory.keyrings() else {
                return Err(NookError::invariant("expected a single keyring"));
            };
            let KeyringVaultBinding::Bound(dek) = record.vault_dek(&self.store_id) else {
                return Err(NookError::invariant("expected a signed vault binding"));
            };
            assert_eq!(
                dek.key_epoch,
                KeyringVaultDekEpoch::Known {
                    key_epoch: KeyringVaultEventId::try_from(&expected.key_epoch)?,
                    checkpoint: KeyringVaultEventId::try_from(&expected.checkpoint)?,
                }
            );
            Ok(())
        }
    }
}
const PENDING_KEYRING_RECONCILIATION_PREFIX: &str = "pending_identity_reconciliation_v2:";

pub(crate) enum PendingKeyringRotation {
    Complete,
    Prepared {
        plan_envelope: AgeArmoredCiphertext,
    },
    EpochCommitted {
        key_epoch: KeyringVaultEventId,
        plan_envelope: AgeArmoredCiphertext,
    },
}

pub(crate) struct KeyringReconciliationStore<'a> {
    store_id: &'a StoreId,
    key: String,
}

impl<'a> From<&'a StoreId> for KeyringReconciliationStore<'a> {
    fn from(store_id: &'a StoreId) -> Self {
        Self {
            store_id,
            key: format!("{PENDING_KEYRING_RECONCILIATION_PREFIX}{store_id}"),
        }
    }
}
pub(crate) struct ReconciliationIntent<'a> {
    pub(crate) previous_key_epoch: &'a KeyringVaultEventId,
    pub(crate) previous_checkpoint: &'a KeyringVaultEventId,
    pub(crate) plan_envelope: AgeArmoredCiphertext,
}
/// Returned only after the epoch marker update succeeds; checkpoint completion
/// consumes this continuation and still rechecks the durable marker.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::reconciliation::EpochCommittedReconciliation;
/// ```
pub(crate) struct EpochCommittedReconciliation<'a> {
    store: KeyringReconciliationStore<'a>,
    key_epoch: KeyringVaultEventId,
}
impl<'a> KeyringReconciliationStore<'a> {
    async fn read_marker(&self) -> Result<StoredStringRecord, NookError> {
        NookDatabase::idb_get_string(&self.key).await
    }

    #[cfg(test)]
    fn assert_key(&self, expected: &str) {
        assert_eq!(self.key, expected);
        assert!(Self::matches_key(&self.key));
    }

    #[must_use]
    pub(in crate::storage) fn matches_key(key: &str) -> bool {
        key.starts_with(PENDING_KEYRING_RECONCILIATION_PREFIX)
    }
    pub(in crate::storage) fn validate_transfer(key: &str, raw: &str) -> Result<(), NookError> {
        let pending = PendingKeyringReconciliation::try_from(raw)?;
        if KeyringReconciliationStore::from(&pending.store_id).key != key {
            return Err(NookError::invariant("Unrecognized reconciliation journal"));
        }
        pending.validate_for_storage()
    }
    pub(crate) async fn mark(&self, input: ReconciliationIntent<'_>) -> Result<(), NookError> {
        let store_id = self.store_id;
        let ReconciliationIntent {
            previous_key_epoch,
            previous_checkpoint,
            plan_envelope,
        } = input;

        let proposed = PendingKeyringReconciliation {
            store_id: store_id.clone(),
            previous_key_epoch: previous_key_epoch.clone(),
            previous_checkpoint: previous_checkpoint.clone(),
            progress: PendingKeyringReconciliationProgress::Prepared { plan_envelope },
        };
        let disposition = AtomicStringWrite::update(IndexedDbUpdate {
            key: &self.key,
            guard: StringUpdateGuard::Unconditional,
            update: move |raw| match raw {
                StoredStringRecord::MissingKey => AtomicStringWrite::try_from(&proposed),
                StoredStringRecord::Stored(raw) => {
                    if PendingKeyringReconciliation::try_from(raw.as_str())? == proposed {
                        Ok(AtomicStringWrite::from(raw))
                    } else {
                        Err(NookError::IndexedDb(
                            "Another security epoch rotation is already pending.".to_owned(),
                        ))
                    }
                }
            },
        })
        .await?;
        if disposition != StringUpdateResult::Applied {
            return Err(NookError::IndexedDb(
                "Keyring reconciliation intent was rejected.".to_owned(),
            ));
        }
        Ok(())
    }
    pub(crate) async fn load(&self) -> Result<PendingKeyringRotation, NookError> {
        let store_id = self.store_id;

        let StoredStringRecord::Stored(raw) = self.read_marker().await? else {
            return Ok(PendingKeyringRotation::Complete);
        };
        let pending = PendingKeyringReconciliation::try_from(raw.as_str())?;
        if pending.store_id != *store_id {
            return Err(NookError::IndexedDb(
                "Keyring reconciliation marker names another vault.".to_owned(),
            ));
        }
        Ok(match pending.progress {
            PendingKeyringReconciliationProgress::Prepared { plan_envelope } => {
                PendingKeyringRotation::Prepared { plan_envelope }
            }
            PendingKeyringReconciliationProgress::EpochCommitted {
                key_epoch,
                plan_envelope,
            } => PendingKeyringRotation::EpochCommitted {
                plan_envelope,
                key_epoch,
            },
            PendingKeyringReconciliationProgress::Committed { .. } => {
                PendingKeyringRotation::Complete
            }
        })
    }
    pub(crate) async fn abort(
        &self,
        expected_plan_envelope: &AgeArmoredCiphertext,
    ) -> Result<(), NookError> {
        let store_id = self.store_id;

        self.delete_if(|raw| {
            let pending = PendingKeyringReconciliation::try_from(raw)?;
            Ok(pending.store_id == *store_id
                && matches!(
                    pending.progress,
                    PendingKeyringReconciliationProgress::Prepared { ref plan_envelope }
                        if plan_envelope == expected_plan_envelope
                ))
        })
        .await
    }
    async fn delete_if<F>(&self, predicate: F) -> Result<(), NookError>
    where
        F: FnOnce(&str) -> Result<bool, NookError>,
    {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Reconciliation cleanup error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Reconciliation cleanup store error: {error:?}"))
        })?;
        let id = serde_wasm_bindgen::to_value(&self.key).map_err(|error| {
            NookError::IndexedDb(format!("Reconciliation cleanup key error: {error:?}"))
        })?;
        let current = store.get(id.clone()).await.map_err(|error| {
            NookError::IndexedDb(format!("Reconciliation cleanup read error: {error:?}"))
        })?;
        if let Some(current) = current.filter(|value| !value.is_undefined() && !value.is_null()) {
            let raw: String = serde_wasm_bindgen::from_value(current).map_err(|error| {
                NookError::IndexedDb(format!("Reconciliation cleanup decode error: {error:?}"))
            })?;
            if predicate(&raw)? {
                store.delete(id).await.map_err(|error| {
                    NookError::IndexedDb(format!("Reconciliation cleanup delete error: {error:?}"))
                })?;
            }
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!(
                    "Reconciliation cleanup completion error: {error:?}"
                ))
            })
    }
    async fn update(&self, update: ReconciliationUpdate) -> Result<(), NookError> {
        let store_id = self.store_id;
        let stage = match &update {
            ReconciliationUpdate::Epoch { .. } => "epoch",
            ReconciliationUpdate::Checkpoint { .. } => "checkpoint",
        };

        let expected_store_id = store_id.clone();
        let disposition = AtomicStringWrite::update(IndexedDbUpdate {
            key: &self.key,
            guard: StringUpdateGuard::Unconditional,
            update: move |raw| {
                let raw = match raw {
                    StoredStringRecord::Stored(raw) => raw,
                    StoredStringRecord::MissingKey => {
                        return Err(NookError::IndexedDb(
                            "Keyring reconciliation marker disappeared.".to_owned(),
                        ));
                    }
                };
                let pending = PendingKeyringReconciliation::try_from(raw.as_str())?;
                if pending.store_id != expected_store_id {
                    return Err(NookError::IndexedDb(
                        "Keyring reconciliation marker names another vault.".to_owned(),
                    ));
                }
                AtomicStringWrite::try_from(&update.apply(pending)?)
            },
        })
        .await?;
        if disposition != StringUpdateResult::Applied {
            return Err(NookError::IndexedDb(format!(
                "Keyring reconciliation {stage} update was rejected."
            )));
        }
        Ok(())
    }
    pub(crate) async fn commit_epoch(
        &self,
        key_epoch: &KeyringVaultEventId,
    ) -> Result<EpochCommittedReconciliation<'a>, NookError> {
        self.update(ReconciliationUpdate::Epoch {
            key_epoch: key_epoch.clone(),
        })
        .await?;
        Ok(EpochCommittedReconciliation {
            store: Self::from(self.store_id),
            key_epoch: key_epoch.clone(),
        })
    }
    async fn clear_consumed(&self, consumed_marker: &str) -> Result<(), NookError> {
        self.delete_if(|raw| Ok(raw == consumed_marker)).await
    }
}
impl EpochCommittedReconciliation<'_> {
    pub(crate) async fn commit_checkpoint(
        self,
        checkpoint: &KeyringVaultEventId,
    ) -> Result<(), NookError> {
        self.store
            .update(ReconciliationUpdate::Checkpoint {
                key_epoch: self.key_epoch,
                checkpoint: checkpoint.clone(),
            })
            .await
    }
}
#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use super::fixture::SignedVault;
    use super::{KeyringReconciliationStore, PendingKeyringRotation, ReconciliationIntent};
    use crate::{NookDatabase, NookError, StoredStringRecord};
    use nook_core::{EnginePrecondition, KeyringVaultEventId};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn pending_checkpoint_cannot_authorize_import_without_a_marker() -> Result<(), NookError>
    {
        let vault = SignedVault::new().await?;
        let root = vault.genesis().await?;
        let request = vault.reconciliation(&root);
        assert!(request.complete_merge(&root.key_epoch).await.is_err());
        NookDatabase::clear_local_event_store((&vault.store_id).into()).await?;
        assert!(matches!(
            request.reconcile().await,
            Err(NookError::Precondition(
                EnginePrecondition::VaultEventLogRequired
            ))
        ));
        assert!(matches!(
            vault.marker().await?,
            StoredStringRecord::MissingKey
        ));
        NookDatabase::clear_vault_db().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn abort_only_removes_the_matching_prepared_rotation() -> Result<(), NookError> {
        let vault = SignedVault::new().await?;
        let root = vault.genesis().await?;
        let journal = KeyringReconciliationStore::from(&vault.store_id);
        let first_plan = vault.app_key.seal_utf8("first")?;
        let previous_key_epoch = KeyringVaultEventId::try_from(&root.key_epoch)?;
        let previous_checkpoint = KeyringVaultEventId::try_from(&root.checkpoint)?;
        journal
            .mark(ReconciliationIntent {
                previous_key_epoch: &previous_key_epoch,
                previous_checkpoint: &previous_checkpoint,
                plan_envelope: first_plan.clone(),
            })
            .await?;
        journal.abort(&first_plan).await?;
        assert!(matches!(
            journal.load().await?,
            PendingKeyringRotation::Complete
        ));

        let successor_plan = vault.app_key.seal_utf8("successor")?;
        journal
            .mark(ReconciliationIntent {
                previous_key_epoch: &previous_key_epoch,
                previous_checkpoint: &previous_checkpoint,
                plan_envelope: successor_plan.clone(),
            })
            .await?;
        journal.abort(&first_plan).await?;
        assert!(
            matches!(journal.load().await?, PendingKeyringRotation::Prepared { plan_envelope } if plan_envelope == successor_plan)
        );
        journal.abort(&successor_plan).await?;
        assert!(matches!(
            journal.load().await?,
            PendingKeyringRotation::Complete
        ));
        NookDatabase::clear_vault_db().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn awaiting_checkpoint_blocks_an_advanced_epoch() -> Result<(), NookError> {
        let vault = SignedVault::new().await?;
        let previous = vault.genesis().await?;
        let next = vault.rotate(&previous).await?;
        let previous_epoch = KeyringVaultEventId::try_from(&previous.key_epoch)?;
        let key_epoch = KeyringVaultEventId::try_from(&next.key_epoch)?;
        let plan_envelope = vault.app_key.seal_utf8("rotation-plan")?;
        let journal = KeyringReconciliationStore::from(&vault.store_id);
        journal
            .mark(ReconciliationIntent {
                previous_key_epoch: &previous_epoch,
                previous_checkpoint: &KeyringVaultEventId::try_from(&previous.checkpoint)?,
                plan_envelope: plan_envelope.clone(),
            })
            .await?;
        assert!(matches!(journal.load().await?,
            PendingKeyringRotation::Prepared {plan_envelope: stored} if stored == plan_envelope
        ));
        let request = vault.reconciliation(&next);
        assert!(matches!(
            request.reconcile().await,
            Err(NookError::IndexedDb(_))
        ));
        let _epoch_commit = journal.commit_epoch(&key_epoch).await?;
        assert!(matches!(journal.load().await?,
            PendingKeyringRotation::EpochCommitted {key_epoch: stored, ..} if stored == key_epoch
        ));
        assert!(matches!(
            request.reconcile().await,
            Err(NookError::IndexedDb(_))
        ));
        NookDatabase::clear_vault_db().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn committed_checkpoint_reconciles_through_an_advanced_head() -> Result<(), NookError> {
        let vault = SignedVault::new().await?;
        let committed = vault.committed_rotation().await?;
        let advanced = vault.rotate(&committed).await?;
        vault.reconciliation(&advanced).reconcile().await?;
        vault.assert_bound(&advanced).await?;
        assert!(matches!(
            vault.marker().await?,
            StoredStringRecord::MissingKey
        ));
        NookDatabase::clear_vault_db().await
    }
}
