#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Identity persistence must complete before exact-marker cleanup becomes available.
use super::super as identity_record;
use super::VerifiedPreviousEpoch;
use super::{
    IdentityReconciliationStore, NookError, PendingIdentityReconciliation,
    PendingIdentityReconciliationProgress,
};
use crate::NookDatabase;
use crate::storage::identity_record::IdentityDirectoryWrite;
use crate::storage::indexed_db::StoredStringRecord;
use identity_record::VaultIdentityInput;
use nook_core::DirectoryVaultImport;
use nook_core::{
    AgeArmoredCiphertext, AppKey, AuthKeyId, IdentityRecord, IdentityVaultDekEpoch,
    IdentityVaultDekEpochUpdate, IdentityVaultEventId, StoreId,
};
pub(super) struct EpochObservation<'a> {
    pub(super) observed: IdentityVaultDekEpoch,
    pub(super) verified_previous_key_epoch: VerifiedPreviousEpoch,
    pub(super) committed_event_ids: &'a [IdentityVaultEventId],
    pub(super) checkpoint_ancestors: &'a [IdentityVaultEventId],
}
enum ReconciliationCleanup {
    NoMarker,
    ConsumeExact(String),
}
pub(super) struct IdentityEpochResolution {
    update: IdentityVaultDekEpochUpdate,
    consumed_marker: ReconciliationCleanup,
}
/// Carries the selected marker through directory persistence without cleaning it.
/// Dropping this state or its unpolled future has no storage effect.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::identity_record::reconciliation::resolution::ResolvedIdentityPersistence;
/// ```
struct ResolvedIdentityPersistence {
    resolution: IdentityEpochResolution,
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
/// use nook_wasm::storage::identity_record::reconciliation::resolution::PersistedIdentityReconciliation;
/// ```
struct PersistedIdentityReconciliation {
    store_id: StoreId,
    record: IdentityRecord,
    consumed_marker: ReconciliationCleanup,
}
impl IdentityReconciliationStore<'_> {
    pub(super) async fn resolve(
        &self,
        input: EpochObservation<'_>,
    ) -> Result<IdentityEpochResolution, NookError> {
        let store_id = self.store_id;
        let EpochObservation {
            observed,
            verified_previous_key_epoch,
            committed_event_ids,
            checkpoint_ancestors,
        } = input;

        let IdentityVaultDekEpoch::Known {
            key_epoch: observed_epoch,
            checkpoint: observed_checkpoint,
        } = &observed
        else {
            return Err(NookError::IndexedDb(
                "Identity reconciliation requires a verified checkpoint.".to_owned(),
            ));
        };
        let StoredStringRecord::Stored(raw) =
            NookDatabase::idb_get_string(&IdentityReconciliationStore::new(store_id).key()).await?
        else {
            if let VerifiedPreviousEpoch::Verified(previous_key_epoch) = verified_previous_key_epoch
            {
                return Ok(IdentityEpochResolution {
                    update: IdentityVaultDekEpochUpdate::Rotate {
                        previous_key_epoch,
                        previous_checkpoint_ancestors: checkpoint_ancestors.to_vec(),
                        key_epoch: observed_epoch.clone(),
                        checkpoint: observed_checkpoint.clone(),
                    },
                    consumed_marker: ReconciliationCleanup::NoMarker,
                });
            }
            return Ok(IdentityEpochResolution {
                update: IdentityVaultDekEpochUpdate::Observe {
                    key_epoch: observed,
                    checkpoint_ancestors: checkpoint_ancestors.to_vec(),
                },
                consumed_marker: ReconciliationCleanup::NoMarker,
            });
        };
        let pending = PendingIdentityReconciliation::decode(&raw)?;
        if pending.store_id != *store_id {
            return Err(NookError::IndexedDb(
                "Identity reconciliation marker names another vault.".to_owned(),
            ));
        }
        match &pending.progress {
            PendingIdentityReconciliationProgress::Prepared { .. }
            | PendingIdentityReconciliationProgress::EpochCommitted { .. } => {
                Err(NookError::IndexedDb(
                    "Security epoch rotation must resume before identity reconciliation."
                        .to_owned(),
                ))
            }
            PendingIdentityReconciliationProgress::Committed {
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
                Ok(IdentityEpochResolution {
                    update: IdentityVaultDekEpochUpdate::Rotate {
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
impl VaultIdentityInput<'_> {
    pub(in super::super) async fn reconcile(self) -> Result<IdentityRecord, NookError> {
        let VaultIdentityInput {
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
        let resolution = IdentityReconciliationStore::new(&store_id)
            .resolve(EpochObservation {
                observed: key_epoch,
                verified_previous_key_epoch,
                committed_event_ids: &committed_event_ids,
                checkpoint_ancestors: &checkpoint_ancestors,
            })
            .await?;

        ResolvedIdentityPersistence {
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
impl ResolvedIdentityPersistence {
    async fn persist(self) -> Result<PersistedIdentityReconciliation, NookError> {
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
        let record = NookDatabase::update_identity_directory(move |mut directory| {
            let resolved_identity = directory
                .import_vault(DirectoryVaultImport {
                    app_key: &app_key,
                    store_id: directory_store_id,
                    reconciliation: nook_core::IdentityVaultDekReconciliation {
                        secrets_envelope,
                        members_envelope,
                        epoch_update: resolution.update,
                        authorized_auth_ids,
                    },
                })
                .map_err(|error| NookError::Database(error.to_string()))?;
            directory = resolved_identity.directory;
            let identity_id = resolved_identity.identity_id;
            let value = directory
                .identities()
                .iter()
                .find(|record| record.identity_id == identity_id)
                .cloned()
                .ok_or_else(|| NookError::Database("Imported identity disappeared.".to_owned()))?;
            Ok(IdentityDirectoryWrite { directory, value })
        })
        .await?;

        Ok(PersistedIdentityReconciliation {
            store_id,
            record,
            consumed_marker,
        })
    }
}
impl PersistedIdentityReconciliation {
    async fn complete(self) -> Result<IdentityRecord, NookError> {
        let Self {
            store_id,
            record,
            consumed_marker,
        } = self;
        if let ReconciliationCleanup::ConsumeExact(consumed_marker) = consumed_marker {
            IdentityReconciliationStore::new(&store_id)
                .clear_consumed(&consumed_marker)
                .await?;
        }
        Ok(record)
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
impl IdentityEpochResolution {
    pub(super) fn update(&self) -> &IdentityVaultDekEpochUpdate {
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
    use super::{IdentityEpochResolution, ReconciliationCleanup, ResolvedIdentityPersistence};
    use crate::NookError;
    use crate::storage::identity_record::IDENTITY_DIRECTORY_KEY;
    use crate::storage::identity_record::reconciliation::IdentityReconciliationStore;

    use crate::{IdbPutStringRequest, NookDatabase, StoredStringRecord};
    use nook_core::{
        AppKey, IdentityVaultDekEpoch, IdentityVaultDekEpochUpdate, IdentityVaultEventId, StoreId,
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
            NookDatabase::ensure_local_identity_for_app_key(
                crate::IdentityDbEnsureLocalIdentityForAppKey {
                    app_key: &self.app_key,
                    label: "Personal",
                },
            )
            .await?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: &IdentityReconciliationStore::new(&self.store_id).key(),
                value: &self.marker,
            })
            .await
        }

        fn resolved(&self) -> Result<ResolvedIdentityPersistence, NookError> {
            Ok(ResolvedIdentityPersistence {
                resolution: IdentityEpochResolution {
                    update: IdentityVaultDekEpochUpdate::Observe {
                        key_epoch: IdentityVaultDekEpoch::Known {
                            key_epoch: IdentityVaultEventId::parse(&format!(
                                "sha256u:{}",
                                "a".repeat(43)
                            ))
                            .map_err(|error| NookError::Database(error.to_string()))?,
                            checkpoint: IdentityVaultEventId::parse(&format!(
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
                    &IdentityReconciliationStore::new(&self.store_id).key()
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
    async fn identity_is_durable_before_exact_marker_completion() -> Result<(), NookError> {
        let fixture = PersistenceFixture::new()?;
        fixture.install().await?;
        let persisted = fixture.resolved()?.persist().await?;
        fixture.assert_marker().await?;
        let directory = NookDatabase::load_identity_directory().await?;
        assert!(
            directory
                .identities()
                .iter()
                .any(|identity| identity.identity_id == persisted.record.identity_id)
        );
        let expected = persisted.record.clone();
        assert_eq!(persisted.complete().await?, expected);
        assert!(matches!(
            NookDatabase::idb_get_string(
                &IdentityReconciliationStore::new(&fixture.store_id).key()
            )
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
            key: IDENTITY_DIRECTORY_KEY,
            value: "{malformed",
        })
        .await?;
        assert!(matches!(
            fixture.resolved()?.persist().await,
            Err(NookError::IndexedDb(_))
        ));
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(IDENTITY_DIRECTORY_KEY).await?,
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
        let before = NookDatabase::idb_get_string(IDENTITY_DIRECTORY_KEY).await?;
        {
            let _resolved = fixture.resolved()?;
        }
        {
            let _unpolled_persistence = fixture.resolved()?.persist();
        }
        fixture.assert_marker().await?;
        assert_eq!(
            NookDatabase::idb_get_string(IDENTITY_DIRECTORY_KEY).await?,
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
            NookDatabase::idb_get_string(IDENTITY_DIRECTORY_KEY).await?,
            StoredStringRecord::Stored(_)
        ));
        NookDatabase::clear_vault_db().await
    }
}
