#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Verify the event frontier, journal, and directory in one read-write transaction.
//! Only a durable directory publication permits deletion of the exact observed marker.
use super::{
    KeyringReconciliationStore, PendingKeyringReconciliation, PendingKeyringReconciliationProgress,
};
use crate::storage::event_db::EventDbLoadLocalEventStoreFromStore;
use crate::storage::indexed_db::{
    MembershipTransaction, ReadStringRecordRequest, StoredStringRecord,
};
use crate::storage::keyring::{
    KeyringDbEnsureLocalKeyringInDirectory, KeyringDbWriteKeyringDirectory,
};
use crate::{NookDatabase, NookError};
use nook_core::{
    AppKey, EnginePrecondition, EventId, KeyringDirectory, KeyringVaultEventId, StoreId,
    VaultReconciliation, VaultReconciliationCommit, VaultReconciliationRequest,
    VerifiedVaultReconciliation,
};

pub(crate) struct ConnectedVaultReconciliation<'a> {
    pub(crate) store_id: &'a StoreId,
    pub(crate) key_epoch: &'a EventId,
    pub(crate) app_key: &'a AppKey,
    pub(crate) label: &'a str,
}

pub(crate) enum KeyringReconciliationProgress {
    Complete,
    MergeRequired { parents: Vec<EventId> },
}

enum Checkpoint<'a> {
    Current,
    Merged(&'a EventId),
}

enum ReconciliationJournal {
    Absent,
    Committed {
        marker: String,
        store_id: StoreId,
        previous_key_epoch: KeyringVaultEventId,
        previous_checkpoint: KeyringVaultEventId,
        key_epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    },
}

enum ReconciliationCleanup<'a> {
    NoMarker,
    ConsumeExact {
        store_id: &'a StoreId,
        marker: String,
    },
}

enum ReconciliationAdmission<'a> {
    MergeRequired { parents: Vec<EventId> },
    Resolved(ResolvedKeyringPersistence<'a>),
}

/// The directory and marker stay paired with the transaction that read them.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::reconciliation::resolution::ResolvedKeyringPersistence;
/// ```
struct ResolvedKeyringPersistence<'a> {
    _connection: NookDatabase,
    transaction: MembershipTransaction,
    directory: KeyringDirectory,
    cleanup: ReconciliationCleanup<'a>,
}

/// Created only after a durable directory write. Dropping it leaves the marker intact.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::reconciliation::resolution::PersistedKeyringReconciliation;
/// ```
struct PersistedKeyringReconciliation<'a> {
    cleanup: ReconciliationCleanup<'a>,
}

impl<'a> ConnectedVaultReconciliation<'a> {
    pub(crate) async fn reconcile(&self) -> Result<KeyringReconciliationProgress, NookError> {
        match self.resolve(Checkpoint::Current).await? {
            ReconciliationAdmission::MergeRequired { parents } => {
                Ok(KeyringReconciliationProgress::MergeRequired { parents })
            }
            ReconciliationAdmission::Resolved(resolved) => {
                resolved.persist().await?.complete().await?;
                Ok(KeyringReconciliationProgress::Complete)
            }
        }
    }

    pub(crate) async fn complete_merge(&self, checkpoint: &EventId) -> Result<(), NookError> {
        let ReconciliationAdmission::Resolved(resolved) =
            self.resolve(Checkpoint::Merged(checkpoint)).await?
        else {
            return Err(NookError::Precondition(
                EnginePrecondition::VaultRecordMismatch,
            ));
        };
        resolved.persist().await?.complete().await
    }

    async fn resolve(
        &self,
        expected: Checkpoint<'_>,
    ) -> Result<ReconciliationAdmission<'a>, NookError> {
        let connection = NookDatabase::open_nook_database().await?;
        let transaction = MembershipTransaction::new(&connection)?;
        let row_key: &str = self.store_id.into();
        let events =
            NookDatabase::load_local_event_store_from_store(EventDbLoadLocalEventStoreFromStore {
                store: &transaction.events,
                store_id: row_key,
            })
            .await?;
        let journal = self.read_journal(&transaction).await?;
        let graph = events.load_graph(row_key)?;
        let heads = graph.heads();
        let checkpoint = match heads.as_slice() {
            [] => {
                return Err(NookError::Precondition(
                    EnginePrecondition::VaultEventLogRequired,
                ));
            }
            [head] => head,
            _ if matches!(expected, Checkpoint::Current) => {
                graph.validate_manifest(&events.event_ids().into_iter().collect())?;
                graph.validate_authorizations()?;
                VerifiedVaultReconciliation::validate_signing_epoch(&graph, self.key_epoch)?;
                transaction.finish(Ok(Vec::new())).await?;
                return Ok(ReconciliationAdmission::MergeRequired { parents: heads });
            }
            _ => {
                return Err(NookError::Precondition(
                    EnginePrecondition::VaultRecordMismatch,
                ));
            }
        };
        if matches!(expected, Checkpoint::Merged(required) if required != checkpoint) {
            return Err(NookError::Precondition(
                EnginePrecondition::VaultRecordMismatch,
            ));
        }
        let current = NookDatabase::load_directory_for_write(&transaction.vault).await?;
        let observed = VerifiedVaultReconciliation::verify(VaultReconciliationRequest {
            graph: &graph,
            app_key: self.app_key,
            store_id: self.store_id,
            key_epoch: self.key_epoch,
            checkpoint,
        })?;
        let cleanup = self.select_marker(journal, &observed)?;
        let directory = match observed {
            VaultReconciliation::LocalOnly => {
                NookDatabase::ensure_local_keyring_in_directory(
                    KeyringDbEnsureLocalKeyringInDirectory {
                        directory: current,
                        app_key: self.app_key,
                        label: self.label,
                        allow_peer_only_bootstrap: false,
                    },
                )?
                .directory
            }
            VaultReconciliation::Verified(proof) => {
                proof
                    .import_into_directory(current)
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?
                    .directory
            }
        };
        Ok(ReconciliationAdmission::Resolved(
            ResolvedKeyringPersistence {
                _connection: connection,
                transaction,
                directory,
                cleanup,
            },
        ))
    }

    async fn read_journal(
        &self,
        transaction: &MembershipTransaction,
    ) -> Result<ReconciliationJournal, NookError> {
        let stored = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: &transaction.vault,
            key: &KeyringReconciliationStore::new(self.store_id).key(),
            context: "Keyring reconciliation",
        })
        .await?;
        let StoredStringRecord::Stored(marker) = stored else {
            return Ok(ReconciliationJournal::Absent);
        };
        let pending = PendingKeyringReconciliation::decode(&marker)?;
        if pending.store_id != *self.store_id {
            return Err(NookError::IndexedDb(
                "Keyring reconciliation marker names another vault.".to_owned(),
            ));
        }
        let PendingKeyringReconciliationProgress::Committed {
            key_epoch,
            checkpoint,
        } = pending.progress
        else {
            return Err(NookError::IndexedDb(
                "Security epoch rotation must resume before keyring reconciliation.".to_owned(),
            ));
        };
        Ok(ReconciliationJournal::Committed {
            marker,
            store_id: pending.store_id,
            previous_key_epoch: pending.previous_key_epoch,
            previous_checkpoint: pending.previous_checkpoint,
            key_epoch,
            checkpoint,
        })
    }

    fn select_marker(
        &self,
        journal: ReconciliationJournal,
        observed: &VaultReconciliation<'_>,
    ) -> Result<ReconciliationCleanup<'a>, NookError> {
        let ReconciliationJournal::Committed {
            marker,
            store_id,
            previous_key_epoch,
            previous_checkpoint,
            key_epoch,
            checkpoint,
        } = journal
        else {
            return Ok(ReconciliationCleanup::NoMarker);
        };
        let VaultReconciliation::Verified(proof) = observed else {
            // A local-only session has no authority to consume the vault journal.
            return Ok(ReconciliationCleanup::NoMarker);
        };
        proof.validate_commit(VaultReconciliationCommit {
            store_id: &store_id,
            previous_key_epoch: &previous_key_epoch,
            previous_checkpoint: &previous_checkpoint,
            key_epoch: &key_epoch,
            checkpoint: &checkpoint,
        })?;
        Ok(ReconciliationCleanup::ConsumeExact {
            store_id: self.store_id,
            marker,
        })
    }
}

impl<'a> ResolvedKeyringPersistence<'a> {
    async fn persist(self) -> Result<PersistedKeyringReconciliation<'a>, NookError> {
        let publication = NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &self.transaction.vault,
            directory: &self.directory,
        })
        .await;
        self.transaction
            .finish(publication.map(|()| Vec::new()))
            .await?;
        Ok(PersistedKeyringReconciliation {
            cleanup: self.cleanup,
        })
    }
}

impl PersistedKeyringReconciliation<'_> {
    async fn complete(self) -> Result<(), NookError> {
        if let ReconciliationCleanup::ConsumeExact { store_id, marker } = self.cleanup {
            KeyringReconciliationStore::new(store_id)
                .clear_consumed(&marker)
                .await?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests;
