#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Keyring persistence must complete before exact-marker cleanup becomes available.
use super::super as keyring;
use super::VerifiedPreviousEpoch;
use super::{
    KeyringReconciliationStore, NookError, PendingKeyringReconciliation,
    PendingKeyringReconciliationProgress,
};
use crate::NookDatabase;
use crate::storage::indexed_db::StoredStringRecord;
use crate::storage::keyring::KeyringDirectoryWrite;
use keyring::VaultKeyringInput;
use nook_core::DirectoryVaultImport;
use nook_core::{
    AgeArmoredCiphertext, AppKey, AuthKeyId, Keyring, KeyringVaultDekEpoch,
    KeyringVaultDekEpochUpdate, KeyringVaultEventId, StoreId,
};
pub(super) struct EpochObservation<'a> {
    pub(super) observed: KeyringVaultDekEpoch,
    pub(super) verified_previous_key_epoch: VerifiedPreviousEpoch,
    pub(super) committed_event_ids: &'a [KeyringVaultEventId],
    pub(super) checkpoint_ancestors: &'a [KeyringVaultEventId],
}
enum ReconciliationCleanup {
    NoMarker,
    ConsumeExact(String),
}
pub(super) struct KeyringEpochResolution {
    update: KeyringVaultDekEpochUpdate,
    consumed_marker: ReconciliationCleanup,
}
/// Carries the selected marker through directory persistence without cleaning it.
/// Dropping this state or its unpolled future has no storage effect.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::reconciliation::resolution::ResolvedKeyringPersistence;
/// ```
struct ResolvedKeyringPersistence {
    resolution: KeyringEpochResolution,
    store_id: StoreId,
    app_key: AppKey,
    secrets_envelope: AgeArmoredCiphertext,
    members_envelope: AgeArmoredCiphertext,
    authorized_auth_ids: Vec<AuthKeyId>,
}
/// Created after directory persistence succeeds; completion consumes the record
/// and deletes only the exact marker selected during resolution.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::reconciliation::resolution::PersistedKeyringReconciliation;
/// ```
struct PersistedKeyringReconciliation {
    store_id: StoreId,
    record: Keyring,
    consumed_marker: ReconciliationCleanup,
}
impl KeyringReconciliationStore<'_> {
    pub(super) async fn resolve(
        &self,
        input: EpochObservation<'_>,
    ) -> Result<KeyringEpochResolution, NookError> {
        let store_id = self.store_id;
        let EpochObservation {
            observed,
            verified_previous_key_epoch,
            committed_event_ids,
            checkpoint_ancestors,
        } = input;

        let KeyringVaultDekEpoch::Known {
            key_epoch: observed_epoch,
            checkpoint: observed_checkpoint,
        } = &observed
        else {
            return Err(NookError::IndexedDb(
                "Keyring reconciliation requires a verified checkpoint.".to_owned(),
            ));
        };
        let StoredStringRecord::Stored(raw) =
            NookDatabase::idb_get_string(&KeyringReconciliationStore::new(store_id).key()).await?
        else {
            if let VerifiedPreviousEpoch::Verified(previous_key_epoch) = verified_previous_key_epoch
            {
                return Ok(KeyringEpochResolution {
                    update: KeyringVaultDekEpochUpdate::Rotate {
                        previous_key_epoch,
                        previous_checkpoint_ancestors: checkpoint_ancestors.to_vec(),
                        key_epoch: observed_epoch.clone(),
                        checkpoint: observed_checkpoint.clone(),
                    },
                    consumed_marker: ReconciliationCleanup::NoMarker,
                });
            }
            return Ok(KeyringEpochResolution {
                update: KeyringVaultDekEpochUpdate::Observe {
                    key_epoch: observed,
                    checkpoint_ancestors: checkpoint_ancestors.to_vec(),
                },
                consumed_marker: ReconciliationCleanup::NoMarker,
            });
        };
        let pending = PendingKeyringReconciliation::decode(&raw)?;
        if pending.store_id != *store_id {
            return Err(NookError::IndexedDb(
                "Keyring reconciliation marker names another vault.".to_owned(),
            ));
        }
        match &pending.progress {
            PendingKeyringReconciliationProgress::Prepared { .. }
            | PendingKeyringReconciliationProgress::EpochCommitted { .. } => {
                Err(NookError::IndexedDb(
                    "Security epoch rotation must resume before keyring reconciliation.".to_owned(),
                ))
            }
            PendingKeyringReconciliationProgress::Committed {
                key_epoch,
                checkpoint,
            } => {
                if !committed_event_ids.contains(key_epoch)
                    || !committed_event_ids.contains(checkpoint)
                    || (checkpoint != observed_checkpoint
                        && !checkpoint_ancestors.contains(checkpoint))
                {
                    return Err(NookError::IndexedDb(
                        "Committed security epoch checkpoint is absent from verified history."
                            .to_owned(),
                    ));
                }
                Ok(KeyringEpochResolution {
                    update: KeyringVaultDekEpochUpdate::Rotate {
                        previous_key_epoch: pending.previous_key_epoch,
                        previous_checkpoint_ancestors: checkpoint_ancestors.to_vec(),
                        key_epoch: observed_epoch.clone(),
                        checkpoint: observed_checkpoint.clone(),
                    },
                    consumed_marker: ReconciliationCleanup::ConsumeExact(raw),
                })
            }
        }
    }
}
impl VaultKeyringInput<'_> {
    pub(in super::super) async fn reconcile(self) -> Result<Keyring, NookError> {
        let VaultKeyringInput {
            app_key,
            store_id,
            secrets_envelope,
            members_envelope,
            key_epoch,
            verified_previous_key_epoch,
            committed_event_ids,
            checkpoint_ancestors,
            authorized_auth_ids,
        } = self;
        let app_key = app_key.clone();
        let store_id = store_id.clone();
        let resolution = KeyringReconciliationStore::new(&store_id)
            .resolve(EpochObservation {
                observed: key_epoch,
                verified_previous_key_epoch,
                committed_event_ids: &committed_event_ids,
                checkpoint_ancestors: &checkpoint_ancestors,
            })
            .await?;

        ResolvedKeyringPersistence {
            resolution,
            store_id,
            app_key,
            secrets_envelope,
            members_envelope,
            authorized_auth_ids,
        }
        .persist()
        .await?
        .complete()
        .await
    }
}
impl ResolvedKeyringPersistence {
    async fn persist(self) -> Result<PersistedKeyringReconciliation, NookError> {
        let Self {
            resolution,
            store_id,
            app_key,
            secrets_envelope,
            members_envelope,
            authorized_auth_ids,
        } = self;
        let consumed_marker = resolution.consumed_marker;
        let directory_store_id = store_id.clone();
        let record = NookDatabase::update_keyring_directory(move |mut directory| {
            let resolved_keyring = directory
                .import_vault(DirectoryVaultImport {
                    app_key: &app_key,
                    store_id: directory_store_id,
                    reconciliation: nook_core::KeyringVaultDekReconciliation {
                        secrets_envelope,
                        members_envelope,
                        epoch_update: resolution.update,
                        authorized_auth_ids,
                    },
                })
                .map_err(|error| NookError::Database(error.to_string()))?;
            directory = resolved_keyring.directory;
            let keyring_id = resolved_keyring.keyring_id;
            let value = directory
                .keyrings()
                .iter()
                .find(|record| record.keyring_id == keyring_id)
                .cloned()
                .ok_or_else(|| NookError::Database("Imported keyring disappeared.".to_owned()))?;
            Ok(KeyringDirectoryWrite { directory, value })
        })
        .await?;

        Ok(PersistedKeyringReconciliation {
            store_id,
            record,
            consumed_marker,
        })
    }
}
impl PersistedKeyringReconciliation {
    async fn complete(self) -> Result<Keyring, NookError> {
        let Self {
            store_id,
            record,
            consumed_marker,
        } = self;
        if let ReconciliationCleanup::ConsumeExact(consumed_marker) = consumed_marker {
            KeyringReconciliationStore::new(&store_id)
                .clear_consumed(&consumed_marker)
                .await?;
        }
        Ok(record)
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
impl KeyringEpochResolution {
    pub(super) fn update(&self) -> &KeyringVaultDekEpochUpdate {
        &self.update
    }
    pub(super) fn marker(&self) -> Result<&str, NookError> {
        match &self.consumed_marker {
            ReconciliationCleanup::ConsumeExact(marker) => Ok(marker),
            ReconciliationCleanup::NoMarker => Err(NookError::IndexedDb(
                "Committed marker was not selected for cleanup.".to_owned(),
            )),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use super::{KeyringEpochResolution, ReconciliationCleanup, ResolvedKeyringPersistence};
    use crate::NookError;
    use crate::storage::keyring::KEYRING_DIRECTORY_KEY;
    use crate::storage::keyring::reconciliation::KeyringReconciliationStore;

    use crate::{IdbPutStringRequest, NookDatabase, StoredStringRecord};
    use nook_core::{
        AppKey, KeyringVaultDekEpoch, KeyringVaultDekEpochUpdate, KeyringVaultEventId, StoreId,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    struct PersistenceFixture {
        store_id: StoreId,
        app_key: AppKey,
        marker: String,
    }

    impl PersistenceFixture {
        fn new() -> Result<Self, NookError> {
            Ok(Self {
                store_id: StoreId::parse("store_abcdefghijk")
                    .map_err(|error| NookError::Database(error.to_string()))?,
                app_key: AppKey::generate()?,
                marker: "exact selected marker bytes".to_owned(),
            })
        }

        async fn install(&self) -> Result<(), NookError> {
            NookDatabase::clear_vault_db().await?;
            NookDatabase::ensure_local_keyring_for_app_key(
                crate::KeyringDbEnsureLocalKeyringForAppKey {
                    app_key: &self.app_key,
                    label: "Personal",
                },
            )
            .await?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: &KeyringReconciliationStore::new(&self.store_id).key(),
                value: &self.marker,
            })
            .await
        }

        fn resolved(&self) -> Result<ResolvedKeyringPersistence, NookError> {
            Ok(ResolvedKeyringPersistence {
                resolution: KeyringEpochResolution {
                    update: KeyringVaultDekEpochUpdate::Observe {
                        key_epoch: KeyringVaultDekEpoch::Known {
                            key_epoch: KeyringVaultEventId::parse(&format!(
                                "sha256u:{}",
                                "a".repeat(43)
                            ))
                            .map_err(|error| NookError::Database(error.to_string()))?,
                            checkpoint: KeyringVaultEventId::parse(&format!(
                                "sha256u:{}",
                                "b".repeat(43)
                            ))
                            .map_err(|error| NookError::Database(error.to_string()))?,
                        },
                        checkpoint_ancestors: Vec::new(),
                    },
                    consumed_marker: ReconciliationCleanup::ConsumeExact(self.marker.clone()),
                },
                store_id: self.store_id.clone(),
                app_key: self.app_key.clone(),
                secrets_envelope: self.app_key.seal_utf8(&"11".repeat(32))?,
                members_envelope: self.app_key.seal_utf8(&"22".repeat(32))?,
                authorized_auth_ids: vec![self.app_key.auth_id()],
            })
        }

        async fn assert_marker(&self) -> Result<(), NookError> {
            assert_eq!(
                NookDatabase::idb_get_string(
                    &KeyringReconciliationStore::new(&self.store_id).key()
                )
                .await?,
                StoredStringRecord::Stored(self.marker.clone())
            );
            Ok(())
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
        let fixture = PersistenceFixture::new()?;
        fixture.install().await?;
        let persisted = fixture.resolved()?.persist().await?;
        fixture.assert_marker().await?;
        let directory = NookDatabase::load_keyring_directory().await?;
        assert!(
            directory
                .keyrings()
                .iter()
                .any(|keyring| keyring.keyring_id == persisted.record.keyring_id)
        );
        let expected = persisted.record.clone();
        assert_eq!(persisted.complete().await?, expected);
        assert!(matches!(
            NookDatabase::idb_get_string(&KeyringReconciliationStore::new(&fixture.store_id).key())
                .await?,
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
    async fn failed_directory_persistence_preserves_selected_marker() -> Result<(), NookError> {
        let fixture = PersistenceFixture::new()?;
        fixture.install().await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: KEYRING_DIRECTORY_KEY,
            value: "{malformed",
        })
        .await?;
        assert!(matches!(
            fixture.resolved()?.persist().await,
            Err(NookError::IndexedDb(_))
        ));
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            StoredStringRecord::Stored(("{malformed").to_owned())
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
        let fixture = PersistenceFixture::new()?;
        fixture.install().await?;
        let before = NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?;
        {
            let _resolved = fixture.resolved()?;
        }
        {
            let _unpolled_persistence = fixture.resolved()?.persist();
        }
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            before
        );
        {
            let _persisted = fixture.resolved()?.persist().await?;
        }
        fixture.assert_marker().await?;
        {
            let _unpolled_completion = fixture.resolved()?.persist().await?.complete();
        }
        fixture.assert_marker().await?;
        assert!(matches!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            StoredStringRecord::Stored(_)
        ));
        NookDatabase::clear_vault_db().await
    }
}
