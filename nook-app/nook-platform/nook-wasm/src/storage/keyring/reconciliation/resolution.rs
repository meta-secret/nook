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
    MembershipTransaction, ReadStringRecordRequest, RecordContext, StoredStringRecord,
};
use crate::storage::keyring::{
    KeyringDbEnsureLocalKeyringInDirectory, KeyringDbWriteKeyringDirectory, LocalKeyringBootstrap,
};
use crate::{NookDatabase, NookError};
use nook_core::{
    AppKey, EnginePrecondition, EventId, KeyringDirectory, KeyringVaultEventId, MultiDeviceError,
    StoreId, VaultReconciliation, VaultReconciliationCommit, VaultReconciliationRequest,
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
        let journal = KeyringReconciliationStore::from(self.store_id)
            .read_journal(&transaction)
            .await?;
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
                        bootstrap: LocalKeyringBootstrap::Ordinary,
                    },
                )?
                .directory
            }
            VaultReconciliation::Verified(proof) => {
                proof
                    .import_into_directory(current)
                    .map_err(MultiDeviceError::from)?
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
}

impl KeyringReconciliationStore<'_> {
    async fn read_journal(
        &self,
        transaction: &MembershipTransaction,
    ) -> Result<ReconciliationJournal, NookError> {
        let stored = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: &transaction.vault,
            key: &self.key,
            context: RecordContext::KeyringReconciliation,
        })
        .await?;
        let StoredStringRecord::Stored(marker) = stored else {
            return Ok(ReconciliationJournal::Absent);
        };
        let pending = PendingKeyringReconciliation::try_from(marker.as_str())?;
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
}

impl<'a> ConnectedVaultReconciliation<'a> {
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
            KeyringReconciliationStore::from(store_id)
                .clear_consumed(&marker)
                .await?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use super::super::fixture::{SignedFrontier, SignedVault};
    use super::super::{
        AtomicStringWrite, KeyringReconciliationStore, PendingKeyringReconciliation,
        PendingKeyringReconciliationProgress,
    };
    use super::{Checkpoint, ReconciliationAdmission, ResolvedKeyringPersistence};
    use crate::storage::keyring::{KEYRING_DIRECTORY_KEY, KeyringOperationError};
    use crate::{IdbPutStringRequest, NookDatabase, NookError, StoredStringRecord};
    use nook_core::{KeyringVaultEventId, LocalStoreFailure, NookFailure};
    use wasm_bindgen_test::wasm_bindgen_test;

    struct PersistenceFixture {
        vault: SignedVault,
        committed: SignedFrontier,
        marker: String,
    }

    impl PersistenceFixture {
        async fn install() -> Result<Self, NookError> {
            let vault = SignedVault::new().await?;
            let committed = vault.committed_rotation().await?;
            let StoredStringRecord::Stored(marker) = vault.marker().await? else {
                return Err(NookError::invariant("expected a committed journal"));
            };
            Ok(Self {
                vault,
                committed,
                marker,
            })
        }

        async fn resolved(&self) -> Result<ResolvedKeyringPersistence<'_>, NookError> {
            let ReconciliationAdmission::Resolved(resolved) = self
                .vault
                .reconciliation(&self.committed)
                .resolve(Checkpoint::Current)
                .await?
            else {
                return Err(NookError::invariant(
                    "a single checkpoint must not need a merge",
                ));
            };
            Ok(resolved)
        }

        async fn assert_marker(&self) -> Result<(), NookError> {
            assert_eq!(
                self.vault.marker().await?,
                StoredStringRecord::Stored(self.marker.clone())
            );
            Ok(())
        }

        async fn replace_marker(&self, marker: &AtomicStringWrite) -> Result<(), NookError> {
            KeyringReconciliationStore::from(&self.vault.store_id)
                .install_fixture(marker)
                .await
        }

        async fn assert_written(&self, expected: &AtomicStringWrite) -> Result<(), NookError> {
            let StoredStringRecord::Stored(actual) = self.vault.marker().await? else {
                return Err(NookError::invariant("expected the replacement journal"));
            };
            expected.assert_wire(&actual);
            Ok(())
        }
    }

    impl KeyringReconciliationStore<'_> {
        async fn install_fixture(&self, marker: &AtomicStringWrite) -> Result<(), NookError> {
            marker.install_fixture(&self.key).await
        }
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn keyring_is_durable_before_exact_marker_completion() -> Result<(), NookError> {
        let fixture = PersistenceFixture::install().await?;
        let persisted = fixture.resolved().await?.persist().await?;
        fixture.assert_marker().await?;
        fixture.vault.assert_bound(&fixture.committed).await?;
        persisted.complete().await?;
        assert!(matches!(
            fixture.vault.marker().await?,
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
    async fn invalid_journal_or_directory_preserves_both_records() -> Result<(), NookError> {
        let fixture = PersistenceFixture::install().await?;
        let before = NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?;
        let mut forged = PendingKeyringReconciliation::try_from(fixture.marker.as_str())?;
        forged.previous_checkpoint = KeyringVaultEventId::try_from(&fixture.committed.checkpoint)?;
        let forged = AtomicStringWrite::try_from(&forged)?;
        fixture.replace_marker(&forged).await?;
        assert!(
            fixture
                .vault
                .reconciliation(&fixture.committed)
                .reconcile()
                .await
                .is_err()
        );
        fixture.assert_written(&forged).await?;
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            before
        );
        fixture
            .replace_marker(&AtomicStringWrite::from(fixture.marker.clone()))
            .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: KEYRING_DIRECTORY_KEY,
            value: "{malformed",
        })
        .await?;
        let Err(error) = fixture
            .vault
            .reconciliation(&fixture.committed)
            .reconcile()
            .await
        else {
            return Err(NookError::invariant("malformed directory was accepted"));
        };
        assert!(matches!(
            &error,
            NookError::KeyringOperation(KeyringOperationError::DirectoryDecode(_))
        ));
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::LocalStore(LocalStoreFailure::Transaction)
        );
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            StoredStringRecord::Stored("{malformed".to_owned())
        );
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
    async fn dropping_continuations_never_cleans_the_marker() -> Result<(), NookError> {
        let fixture = PersistenceFixture::install().await?;
        let before = NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?;
        {
            let _resolved = fixture.resolved().await?;
        }
        {
            let _unpolled_persistence = fixture.resolved().await?.persist();
        }
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            before
        );
        {
            let _persisted = fixture.resolved().await?.persist().await?;
        }
        fixture.assert_marker().await?;
        {
            let _unpolled_completion = fixture.resolved().await?.persist().await?.complete();
        }
        fixture.assert_marker().await?;
        fixture.vault.assert_bound(&fixture.committed).await?;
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
    async fn cleanup_preserves_a_successor_marker() -> Result<(), NookError> {
        let fixture = PersistenceFixture::install().await?;
        let persisted = fixture.resolved().await?.persist().await?;
        let successor = PendingKeyringReconciliation {
            store_id: fixture.vault.store_id.clone(),
            previous_key_epoch: KeyringVaultEventId::try_from(&fixture.committed.key_epoch)?,
            previous_checkpoint: KeyringVaultEventId::try_from(&fixture.committed.checkpoint)?,
            progress: PendingKeyringReconciliationProgress::Prepared {
                plan_envelope: fixture.vault.app_key.seal_utf8("successor")?,
            },
        };
        let successor_raw = AtomicStringWrite::try_from(&successor)?;
        fixture.replace_marker(&successor_raw).await?;
        persisted.complete().await?;
        fixture.assert_written(&successor_raw).await?;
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
    async fn stale_tab_cannot_prepare_rotation_or_merge_after_signed_rotation()
    -> Result<(), NookError> {
        let vault = SignedVault::new().await?;
        let stale = vault.genesis().await?;
        let current = vault.rotate(&stale).await?;
        let persistence = crate::storage::event_db::VaultEventPersistence::from(&vault.store_id);
        assert!(
            persistence
                .strict_epoch_heads(&stale.key_epoch)
                .await
                .is_err()
        );
        assert_eq!(
            persistence.strict_epoch_heads(&current.key_epoch).await?,
            vec![current.checkpoint.clone()]
        );

        vault.fork(&current).await?;
        let heads = persistence.strict_epoch_heads(&current.key_epoch).await?;
        assert_eq!(heads.len(), 2);
        assert!(
            persistence
                .strict_epoch_heads(&stale.key_epoch)
                .await
                .is_err()
        );
        assert!(vault.reconciliation(&stale).reconcile().await.is_err());
        assert!(matches!(vault.reconciliation(&current).reconcile().await?,
            super::KeyringReconciliationProgress::MergeRequired { parents } if parents == heads));
        assert_eq!(
            persistence.strict_epoch_heads(&current.key_epoch).await?,
            heads
        );
        NookDatabase::clear_vault_db().await
    }
}
