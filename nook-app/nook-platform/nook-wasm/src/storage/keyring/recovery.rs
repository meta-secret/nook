#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Destructive keyring and device recovery persistence.
use super::error::RecoveryMarker;
use crate::KeyringDbWriteKeyringDirectory;
use crate::LocalKeyStoreDbWrite;
use crate::NookDatabase;
use crate::NookError;
use crate::storage::keyring::SimpleGenesisProgress;
use crate::storage::keyring::{KeyringOperationError, KeyringStoreError};
use crate::storage::{device_access, indexed_db, keyring};
use keyring::simple_genesis;
use keyring::{KeyringReconciliationStore, RETIRED_APP_IDS_KEY};
use rexie::{KeyRange, Store, Transaction, TransactionMode};
mod cleanup;
mod target;
pub(crate) use target::{RecoveryTarget, RetiredInstallation};
mod planning;
use cleanup::RecoveryCleanupState;
pub(crate) use cleanup::{LocalKeyringRecovery, PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY};
use planning::{RecoveryPlanning, RecoveryState};
pub(crate) struct LocalKeyringRecoveryRequest {
    pub(crate) target: RecoveryTarget,
}
enum InstallationMarkers {
    None,
    Simple,
    Sentinel,
    Both,
}
enum ScopedGenesis {
    Preserve,
    Retire,
}
struct RecoveryMarkers<'a> {
    store: &'a Store,
}
enum MarkerPresence {
    Absent,
    Present,
}
struct RecoveryDeletion {
    state: RecoveryState,
    markers: MarkerDeletion,
}
enum MarkerDeletion {
    Installation {
        reconciliation_keys: Vec<String>,
        markers: InstallationMarkers,
    },
    Scoped(ScopedGenesis),
}
/// Only admitted transaction-local selections can be persisted. Neither dropping
/// this state nor a pending future adds cleanup or rollback behavior.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::recovery::PreparedLocalKeyringRecovery;
/// ```
struct PreparedLocalKeyringRecovery {
    _connection: NookDatabase,
    transaction: Transaction,
    store: Store,
    deletion: RecoveryDeletion,
}
impl RecoveryMarkers<'_> {
    async fn reconciliation_keys(&self) -> Result<Vec<String>, NookError> {
        let store = self.store;

        Ok(store
            .get_all_keys(None, None)
            .await
            .map_err(|error| KeyringStoreError::ResetEnumeration(error.into()))?
            .into_iter()
            // IndexedDB permits non-string keys. Only text keys can belong
            // to the reconciliation marker namespace.
            .filter_map(|value| value.as_string())
            .filter(|key| KeyringReconciliationStore::matches_key(key))
            .collect())
    }
    async fn presence(&self, context: RecoveryMarker) -> Result<MarkerPresence, NookError> {
        let key = match context {
            RecoveryMarker::Simple => simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
            RecoveryMarker::Sentinel => indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
        };
        let key =
            serde_wasm_bindgen::to_value(key).map_err(|error| KeyringStoreError::MarkerKey {
                context,
                source: error.into(),
            })?;
        // Full reset must also clear present markers whose values cannot be decoded.
        let range = KeyRange::only(&key).map_err(|error| KeyringStoreError::MarkerRange {
            context,
            source: error.into(),
        })?;
        match self.store.count(Some(range)).await.map_err(|error| {
            KeyringStoreError::MarkerRead {
                context,
                source: error.into(),
            }
        })? {
            0 => Ok(MarkerPresence::Absent),
            1.. => Ok(MarkerPresence::Present),
        }
    }
    async fn admit(self, state: RecoveryState) -> Result<RecoveryDeletion, NookError> {
        let markers = self.select(&state).await?;
        Ok(RecoveryDeletion { state, markers })
    }
    async fn select(self, state: &RecoveryState) -> Result<MarkerDeletion, NookError> {
        let simple_pending = self.presence(RecoveryMarker::Simple).await?;
        if state.key_store.entries().is_empty() {
            // With no surviving owner even corrupt markers must be cleared.
            let markers = match (
                simple_pending,
                self.presence(RecoveryMarker::Sentinel).await?,
            ) {
                (MarkerPresence::Absent, MarkerPresence::Absent) => InstallationMarkers::None,
                (MarkerPresence::Present, MarkerPresence::Absent) => InstallationMarkers::Simple,
                (MarkerPresence::Absent, MarkerPresence::Present) => InstallationMarkers::Sentinel,
                (MarkerPresence::Present, MarkerPresence::Present) => InstallationMarkers::Both,
            };
            return Ok(MarkerDeletion::Installation {
                reconciliation_keys: self.reconciliation_keys().await?,
                markers,
            });
        }
        let simple = if let MarkerPresence::Present = simple_pending {
            match NookDatabase::load_pending_genesis(self.store).await? {
                SimpleGenesisProgress::NotPending => ScopedGenesis::Preserve,
                SimpleGenesisProgress::Pending(pending)
                    if state.scope.retires_keyring(&pending.keyring_id) =>
                {
                    ScopedGenesis::Retire
                }
                SimpleGenesisProgress::Pending(pending)
                    if state
                        .key_store
                        .entries()
                        .iter()
                        .any(|entry| entry.keyring_id() == &pending.keyring_id) =>
                {
                    ScopedGenesis::Preserve
                }
                SimpleGenesisProgress::Pending(_) => {
                    return Err(NookError::Database(
                        "Pending Simple genesis has no recoverable keyring owner".to_owned(),
                    ));
                }
            }
        } else {
            ScopedGenesis::Preserve
        };
        if let MarkerPresence::Present = self.presence(RecoveryMarker::Sentinel).await? {
            return Err(NookError::Database(
                "Pending Sentinel genesis must finish before scoped keyring recovery".to_owned(),
            ));
        }
        Ok(MarkerDeletion::Scoped(simple))
    }
}
impl RecoveryDeletion {
    fn keys(&self) -> Vec<String> {
        let mut keys = match &self.markers {
            MarkerDeletion::Installation {
                reconciliation_keys,
                markers,
            } => {
                let mut keys = reconciliation_keys.clone();
                keys.push(device_access::DEVICE_ACCESS_PROFILE_KEY.to_owned());
                let simple = simple_genesis::PENDING_SIMPLE_GENESIS_KEY;
                let sentinel = indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY;
                match markers {
                    InstallationMarkers::None => {}
                    InstallationMarkers::Simple => keys.push(simple.to_owned()),
                    InstallationMarkers::Sentinel => keys.push(sentinel.to_owned()),
                    InstallationMarkers::Both => {
                        keys.push(simple.to_owned());
                        keys.push(sentinel.to_owned());
                    }
                }
                keys
            }
            MarkerDeletion::Scoped(ScopedGenesis::Retire) => {
                vec![simple_genesis::PENDING_SIMPLE_GENESIS_KEY.to_owned()]
            }
            MarkerDeletion::Scoped(ScopedGenesis::Preserve) => Vec::new(),
        };
        keys.extend(
            self.state
                .scope
                .retired_profiles()
                .iter()
                .map(|app_id| format!("{}:{app_id}", device_access::DEVICE_ACCESS_PROFILE_KEY)),
        );
        keys
    }
}
impl LocalKeyringRecoveryRequest {
    pub(crate) async fn execute(self) -> Result<LocalKeyringRecovery, NookError> {
        let target = self.target;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| KeyringStoreError::ResetStart(error.into()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| KeyringStoreError::ResetStore(error.into()))?;
        if let RecoveryCleanupState::Pending(recovery) =
            LocalKeyringRecovery::load_pending(&store).await?
        {
            // The keyring transaction has already committed. Resume its recorded
            // cleanup target even after reload, when the retired app ID is no
            // longer available to the UI and another surviving keyring is selected.
            transaction
                .done()
                .await
                .and_then(NookDatabase::require_commit)
                .map_err(|error| KeyringStoreError::ResetResume(error.into()))?;
            return Ok(recovery);
        }
        let state = RecoveryPlanning {
            store: &store,
            target: &target,
        }
        .prepare()
        .await?;
        let markers = RecoveryMarkers { store: &store };
        let deletion = markers.admit(state).await?;
        PreparedLocalKeyringRecovery {
            _connection: rexie,
            transaction,
            store,
            deletion,
        }
        .persist()
        .await
    }
}
impl PreparedLocalKeyringRecovery {
    async fn persist(self) -> Result<LocalKeyringRecovery, NookError> {
        let Self {
            _connection,
            transaction,
            store,
            deletion,
        } = self;
        let keys = deletion.keys();
        let state = deletion.state;
        let recovery = LocalKeyringRecovery {
            retired_app_id: state.scope.into(),
            has_remaining_local_keyrings: !state.key_store.entries().is_empty(),
        };
        let publication = async {
            NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
                store: &store,
                directory: &state.directory,
            })
            .await?;
            NookDatabase::write_local_key_store(LocalKeyStoreDbWrite {
                store: &store,
                key_store: state.key_store,
            })
            .await?;
            let retired = serde_json::to_string(state.directory.retired_app_ids())
                .map_err(KeyringOperationError::RetiredEncode)?;
            let retired = serde_wasm_bindgen::to_value(&retired)
                .map_err(|error| KeyringStoreError::RetiredValue(error.into()))?;
            let retired_key = serde_wasm_bindgen::to_value(RETIRED_APP_IDS_KEY)
                .map_err(|error| KeyringStoreError::RetiredKey(error.into()))?;
            store
                .put(&retired, Some(&retired_key))
                .await
                .map_err(|error| KeyringStoreError::RetiredWrite(error.into()))?;
            for key in keys {
                let key = serde_wasm_bindgen::to_value(&key)
                    .map_err(|error| KeyringStoreError::ResetDeleteKey(error.into()))?;
                store
                    .delete(key)
                    .await
                    .map_err(|error| KeyringStoreError::ResetDelete(error.into()))?;
            }
            recovery.write_pending(&store).await
        }
        .await;
        if let Err(error) = publication {
            return Err(error.abort_transaction(transaction).await);
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| KeyringStoreError::ResetCompletion(error.into()))?;
        Ok(recovery)
    }
}

#[cfg(test)]
mod tests {
    use super::target::RecoveryScope;
    use super::{
        InstallationMarkers, MarkerDeletion, RecoveryDeletion, RecoveryState, RetiredInstallation,
    };
    use nook_core::{AppId, KeyringDirectory, LocalKeyStore};

    use crate::storage::{device_access, indexed_db, keyring};

    use keyring::simple_genesis;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test callback"
        )
    )]
    fn full_deletion_keeps_exact_key_order_and_selected_profiles() -> anyhow::Result<()> {
        let keys = RecoveryDeletion {
            state: RecoveryState {
                directory: KeyringDirectory::empty(),
                key_store: LocalKeyStore::empty(),
                scope: RecoveryScope::Installation {
                    retired: RetiredInstallation::Unattributed,
                    profiles: vec![
                        AppId::parse("0123456789abcdef")?,
                        AppId::parse("fedcba9876543210")?,
                    ],
                },
            },
            markers: MarkerDeletion::Installation {
                reconciliation_keys: vec!["pending_identity_reconciliation_v2:fixture".to_owned()],
                markers: InstallationMarkers::Both,
            },
        }
        .keys();
        assert_eq!(
            keys,
            vec![
                "pending_identity_reconciliation_v2:fixture",
                device_access::DEVICE_ACCESS_PROFILE_KEY,
                simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
                indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
                "device_access_profile:0123456789abcdef",
                "device_access_profile:fedcba9876543210",
            ]
        );
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use super::RecoveryTarget;
    use super::{
        LocalKeyringRecovery, LocalKeyringRecoveryRequest, PreparedLocalKeyringRecovery,
        RecoveryMarkers, RecoveryPlanning,
    };
    use crate::storage::StorageError;
    use crate::storage::indexed_db::{RecordContext, StoredStringRecord};
    use crate::storage::keyring::KeyringStoreError;
    use crate::storage::{device_access, indexed_db, keyring};
    use crate::{IdbPutStringRequest, NookDatabase, NookError};
    use nook_core::KeyringDirectory;
    use rexie::TransactionMode;
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct RecoveryFixture {
        directory: String,
    }
    impl RecoveryFixture {
        fn new() -> Result<Self, NookError> {
            Ok(Self {
                directory: serde_json::to_string(&KeyringDirectory::empty())
                    .map_err(NookError::JsonEncoding)?,
            })
        }
        async fn install(&self) -> Result<(), NookError> {
            NookDatabase::clear_vault_db().await?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: keyring::KEYRING_DIRECTORY_KEY,
                value: &self.directory,
            })
            .await?;
            NookDatabase::idb_put_string(IdbPutStringRequest {
                key: device_access::DEVICE_ACCESS_PROFILE_KEY,
                value: "retained-until-persistence",
            })
            .await
        }
        async fn prepare(&self) -> Result<PreparedLocalKeyringRecovery, NookError> {
            let connection = NookDatabase::open_nook_database().await?;
            let transaction = connection
                .transaction(&["vault"], TransactionMode::ReadWrite)
                .map_err(|error| KeyringStoreError::FixtureStart(error.into()))?;
            let store = transaction
                .store("vault")
                .map_err(|error| KeyringStoreError::FixtureStore(error.into()))?;
            let state = RecoveryPlanning {
                store: &store,
                target: &RecoveryTarget::Unspecified,
            }
            .prepare()
            .await?;
            let markers = RecoveryMarkers { store: &store };
            let deletion = markers.admit(state).await?;
            Ok(PreparedLocalKeyringRecovery {
                _connection: connection,
                transaction,
                store,
                deletion,
            })
        }
        async fn assert_unpublished(&self) -> Result<(), NookError> {
            assert_eq!(
                NookDatabase::idb_get_string(keyring::KEYRING_DIRECTORY_KEY).await?,
                StoredStringRecord::Stored((self.directory.as_str()).to_owned())
            );
            assert_eq!(
                NookDatabase::idb_get_string(device_access::DEVICE_ACCESS_PROFILE_KEY).await?,
                StoredStringRecord::Stored(("retained-until-persistence").to_owned())
            );
            assert!(!LocalKeyringRecovery::has_pending().await?);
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
    async fn full_recovery_removes_malformed_genesis_markers() -> Result<(), NookError> {
        RecoveryFixture::new()?.install().await?;
        let db = NookDatabase::open_nook_database().await?;
        let tx = db
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let store = tx
            .store("vault")
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let simple = keyring::PENDING_SIMPLE_GENESIS_KEY;
        let sentinel = indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY;
        let absent = None::<String>;
        let null = absent
            .serialize(&Serializer::json_compatible())
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        let undefined = serde_wasm_bindgen::to_value(&absent)
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        for (name, value) in [(simple, null), (sentinel, undefined)] {
            let key = serde_wasm_bindgen::to_value(name)
                .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
            store
                .put(&value, Some(&key))
                .await
                .map_err(|error| KeyringStoreError::Fixture(error.into()))?;
        }
        // Scoped recovery must read the owner, even if the stored marker is null.
        assert!(matches!(
            NookDatabase::load_pending_genesis(&store).await,
            Err(error @ NookError::Storage(StorageError::InvalidRecordType(
                RecordContext::PendingSimpleGenesis,
            ))) if error.to_string() == "IndexedDB error: Pending Simple genesis decode error"
        ));
        tx.done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| KeyringStoreError::Fixture(error.into()))?;

        let completed = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::Unspecified,
        }
        .execute()
        .await?;
        assert!(!completed.has_remaining_local_keyrings);
        for key in [simple, sentinel] {
            assert_eq!(
                NookDatabase::idb_get_string(key).await?,
                StoredStringRecord::MissingKey
            );
        }
        completed.complete().await?;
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
    async fn preparation_and_unpolled_persistence_do_not_publish_cleanup() -> Result<(), NookError>
    {
        let fixture = RecoveryFixture::new()?;
        fixture.install().await?;
        {
            let _prepared = fixture.prepare().await?;
        }
        fixture.assert_unpublished().await?;
        {
            let _persistence = fixture.prepare().await?.persist();
        }
        fixture.assert_unpublished().await?;
        let completed = fixture.prepare().await?.persist().await?;
        assert!(!completed.has_remaining_local_keyrings);
        assert!(LocalKeyringRecovery::has_pending().await?);
        assert!(matches!(
            NookDatabase::idb_get_string(device_access::DEVICE_ACCESS_PROFILE_KEY).await?,
            StoredStringRecord::MissingKey
        ));
        let resumed = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::Unspecified,
        }
        .execute()
        .await?;
        assert_eq!(resumed, completed);
        completed.complete().await?;
        NookDatabase::clear_vault_db().await
    }
}
