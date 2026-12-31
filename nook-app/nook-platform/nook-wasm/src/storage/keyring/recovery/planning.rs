#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Selection of the initiating local keyring and surviving protected keys.
use super::target::{RecoveryScope, RetiredLocalKeyring};
use super::{RecoveryTarget, RetiredInstallation};
#[cfg(test)]
use crate::IdbPutStringRequest;
use crate::LocalKeyStoreDbLoadForStore;
#[cfg(test)]
use crate::storage::indexed_db::StoredStringRecord;
use crate::storage::{device_access, keyring};
#[cfg(test)]
use crate::{
    KeyringDbEnsureLocalKeyringForAppKey, KeyringDbGenerateVaultDekForKeyring,
    KeyringDbSaveNewProtectedLocalKeyring, KeyringDbSaveProtectedLocalKeyring,
};
use crate::{NookDatabase, NookError};
use nook_core::LocalKeyProtection;
use nook_core::LocalKeyRetirement;
#[cfg(test)]
use nook_core::MemberLabelState;
use nook_core::RecoveryRetirement;
use nook_core::{AppId, KeyringDirectory, KeyringSelection, LocalKeyStore};

pub(super) struct RecoveryState {
    pub(super) directory: nook_core::KeyringDirectory,
    pub(super) key_store: nook_core::LocalKeyStore,
    pub(super) scope: RecoveryScope,
    pub(super) access_profile_keys: Vec<String>,
    pub(super) clear_reconciliation: bool,
}

mod directory;

pub(super) struct RecoveryPlanning<'a> {
    pub(super) store: &'a rexie::Store,
    pub(super) target: &'a RecoveryTarget,
}
struct FullRecovery {
    directory: KeyringDirectory,
    key_store: LocalKeyStore,
}
struct RecoveryAccessProfile<'a> {
    app_id: &'a AppId,
}
impl RecoveryAccessProfile<'_> {
    fn key(&self) -> String {
        let app_id = self.app_id;

        format!("{}:{app_id}", device_access::DEVICE_ACCESS_PROFILE_KEY)
    }
}
impl RecoveryPlanning<'_> {
    fn full(self, input: FullRecovery) -> Result<RecoveryState, NookError> {
        let FullRecovery {
            mut directory,
            key_store,
        } = input;
        let target = self.target;
        if let RecoveryTarget::App(expected) = target {
            let target_exists = key_store
                .entries()
                .iter()
                .any(|entry| entry.app_id() == expected);
            if !target_exists {
                return Err(NookError::Database(
                    "Recovery target changed before confirmation".to_owned(),
                ));
            }
        }
        let app_ids = key_store
            .entries()
            .iter()
            .map(|entry| entry.app_id().clone())
            .collect::<Vec<_>>();
        let access_profile_keys = app_ids
            .iter()
            .map(|app_id| RecoveryAccessProfile { app_id }.key())
            .collect();
        directory = directory.reset_for_device_recovery(RecoveryRetirement::PreserveRetiredKeys);
        for app_id in app_ids {
            directory = directory.retire_app_id(app_id);
        }
        directory
            .validate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        Ok(RecoveryState {
            directory,
            key_store: LocalKeyStore::empty(),
            scope: RecoveryScope::Installation(match target {
                RecoveryTarget::App(app_id) => RetiredInstallation::App(app_id.clone()),
                RecoveryTarget::Unspecified => RetiredInstallation::Unattributed,
            }),
            access_profile_keys,
            clear_reconciliation: true,
        })
    }
    #[expect(
        clippy::too_many_lines,
        reason = "recovery preparation keeps one ordered validation and persistence sequence"
    )]
    pub(super) async fn prepare(self) -> Result<RecoveryState, NookError> {
        let store = self.store;
        let target = self.target;
        let recovered_directory = self.directory().await?;
        if !recovered_directory.readable {
            let key_store = NookDatabase::read_persisted_key_store(store).await?;
            return self.full(FullRecovery {
                directory: recovered_directory.value,
                key_store,
            });
        }
        let mut directory = recovered_directory.value;
        let mut key_store =
            NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
                store,
                directory: &directory,
            })
            .await?;
        let target_entry = if key_store.entries().is_empty() {
            KeyringSelection::Empty
        } else {
            let RecoveryTarget::App(expected) = target else {
                return Err(NookError::Database(
                    "Recovery requires the initiating app keyring".to_owned(),
                ));
            };
            KeyringSelection::Selected(
                key_store
                    .entries()
                    .iter()
                    .find(|entry| entry.app_id() == expected)
                    .map(|entry| entry.keyring_id().clone())
                    .ok_or_else(|| {
                        NookError::Database(
                            "Recovery target changed before confirmation".to_owned(),
                        )
                    })?,
            )
        };
        let (scope, access_profile_keys) = if let KeyringSelection::Selected(keyring_id) =
            target_entry
        {
            let prior_selection = directory.selection().clone();
            let removed = key_store.remove(&keyring_id).map_err(|rejected| {
                NookError::Database(nook_core::MultiDeviceError::from(rejected).to_string())
            })?;
            key_store = removed.key_store;
            let entry = removed.entry;
            let retired_keyring_id = keyring_id;
            directory = directory
                .retire_local_key(LocalKeyRetirement {
                    keyring_id: entry.keyring_id(),
                    app_id: entry.app_id(),
                })
                .map_err(|error| NookError::Database(error.to_string()))?;
            let surviving_selection = match prior_selection {
                KeyringSelection::Selected(keyring_id)
                    if matches!(
                        key_store.entry(&keyring_id),
                        LocalKeyProtection::Protected(_)
                    ) =>
                {
                    KeyringSelection::Selected(keyring_id)
                }
                KeyringSelection::Empty | KeyringSelection::Selected(_) => KeyringSelection::Empty,
            };
            if let KeyringSelection::Selected(keyring_id) = surviving_selection {
                directory = directory
                    .select(&keyring_id)
                    .map_err(|error| NookError::Database(error.to_string()))?;
            } else if let Some(next) = key_store.entries().first() {
                directory = directory
                    .select(next.keyring_id())
                    .map_err(|error| NookError::Database(error.to_string()))?;
            } else {
                directory = directory.clear_selection();
            }
            (
                RecoveryScope::LocalKeyring(RetiredLocalKeyring {
                    keyring_id: retired_keyring_id,
                    app_id: entry.app_id().clone(),
                }),
                vec![
                    RecoveryAccessProfile {
                        app_id: entry.app_id(),
                    }
                    .key(),
                ],
            )
        } else {
            if let RecoveryTarget::App(_) = target {
                return Err(NookError::Database(
                    "Recovery target changed before confirmation".to_owned(),
                ));
            }
            directory =
                directory.reset_for_device_recovery(RecoveryRetirement::PreserveRetiredKeys);
            key_store = LocalKeyStore::empty();
            (
                RecoveryScope::Installation(RetiredInstallation::Unattributed),
                Vec::new(),
            )
        };
        directory
            .validate()
            .map_err(|error| NookError::Database(error.to_string()))?;
        Ok(RecoveryState {
            clear_reconciliation: key_store.entries().is_empty(),
            directory,
            key_store,
            scope,
            access_profile_keys,
        })
    }
}
#[cfg(test)]
mod tests {
    use crate::storage::keyring::KeyringDirectoryWrite;
    use crate::storage::keyring::SimpleGenesisProgress;

    use super::*;
    use crate::storage::keyring;
    use crate::storage::{device_access, indexed_db};
    use nook_core::{AppKey, DeviceSigningPublicKey, KeyringSelection};

    use super::super::LocalKeyringRecoveryRequest;
    use crate::NookError;
    use keyring::{
        KEYRING_DIRECTORY_KEY, PendingSimpleGenesis, RETIRED_APP_IDS_KEY, local_key_store,
    };

    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn destructive_recovery_forgets_stale_keyring_ownership() -> anyhow::Result<()> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let inaccessible_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let wrapped = NookDatabase::passkey_fixture(&inaccessible_key)?;
        NookDatabase::save_protected_local_keyring(KeyringDbSaveProtectedLocalKeyring {
            app_key: &inaccessible_key,
            record: &wrapped,
            label: "Personal",
        })
        .await?;
        let pending = keyring::OrdinarySimpleGenesisRequest {
            app_key: &inaccessible_key,
            label: "Personal",
        }
        .begin_or_resume()
        .await?;
        let store_id = pending.store_id.clone();
        let _ = NookDatabase::generate_vault_dek_for_keyring(KeyringDbGenerateVaultDekForKeyring {
            keyring_id: &pending.keyring_id,
            app_key: &inaccessible_key,
            store_id: store_id.clone(),
        })
        .await?;
        let marker = format!("pending_identity_reconciliation_v2:{store_id}");
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &marker,
            value: "stale-v2",
        })
        .await?;
        let key_store = NookDatabase::load_local_key_store().await?;
        let current_app_id = key_store
            .entries()
            .first()
            .ok_or_else(|| NookError::Database("current keyring entry must be present".to_owned()))?
            .app_id()
            .clone();
        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(current_app_id),
        }
        .execute()
        .await?;

        assert!(matches!(
            NookDatabase::idb_get_string(&marker).await?,
            StoredStringRecord::MissingKey
        ));

        let stale_result =
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &inaccessible_key,
                label: "Stale",
            })
            .await;
        assert!(matches!(
            stale_result,
            Err(NookError::MultiDevice(
                nook_core::MultiDeviceError::RetiredAppKey
            ))
        ));

        let replacement_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let replacement =
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &replacement_key,
                label: "Recovered",
            })
            .await?;
        assert_ne!(replacement.keyring_id, pending.keyring_id);
        NookDatabase::load_keyring_directory()
            .await?
            .validate_vault_enrollment(&replacement_key, &store_id)
            .map_err(|error| NookError::Database(error.to_string()))?;
        assert!(matches!(
            PendingSimpleGenesis::load_for_store(store_id.as_str()).await?,
            SimpleGenesisProgress::NotPending
        ));
        recovery.complete().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        Ok(())
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn destructive_recovery_bypasses_a_corrupt_keyring_directory() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let store_id = nook_core::StoreId::generate().map_err(NookDatabase::map_domain_error)?;
        let earlier_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: RETIRED_APP_IDS_KEY,
            value: &serde_json::to_string(&vec![earlier_key.app_id()])
                .map_err(|error| NookError::IndexedDb(error.to_string()))?,
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: "vault_registry",
            value: &format!(r#"{{"vaults":[{{"store_id":"{store_id}","label":"Personal"}}]}}"#),
        })
        .await?;
        let marker = format!("pending_identity_reconciliation_v2:{store_id}");
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &marker,
            value: "inaccessible-plan",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: KEYRING_DIRECTORY_KEY,
            value: "{future-or-corrupt",
        })
        .await?;

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::Unspecified,
        }
        .execute()
        .await?;

        assert!(matches!(
            NookDatabase::idb_get_string(&marker).await?,
            StoredStringRecord::MissingKey
        ));
        let recovered = NookDatabase::load_keyring_directory().await?;
        assert!(recovered.keyrings().is_empty());
        assert!(
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &earlier_key,
                label: "Earlier"
            })
            .await
            .is_err()
        );
        recovery.complete().await?;
        NookDatabase::idb_delete_key("vault_registry").await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn destructive_recovery_bypasses_corrupt_indexes_and_deletes_markers()
    -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let store_id = nook_core::StoreId::generate().map_err(NookDatabase::map_domain_error)?;
        let marker = format!("pending_identity_reconciliation_v2:{store_id}");
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: KEYRING_DIRECTORY_KEY,
            value: "{corrupt",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: "vault_registry",
            value: "{corrupt",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: RETIRED_APP_IDS_KEY,
            value: "{corrupt",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &marker,
            value: "inaccessible-plan",
        })
        .await?;
        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::Unspecified,
        }
        .execute()
        .await?;
        assert!(matches!(
            NookDatabase::idb_get_string(&marker).await?,
            StoredStringRecord::MissingKey
        ));
        let recovered = NookDatabase::load_keyring_directory().await?;
        assert!(recovered.retired_app_ids().is_empty());
        recovery.complete().await?;
        NookDatabase::idb_delete_key("vault_registry").await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn recovery_targets_the_initiating_keyring_not_the_shared_selection()
    -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        let first =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &first_key,
                record: &first_wrapped,
                label: "Personal",
            })
            .await?;
        let second =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &second_key,
                record: &second_wrapped,
                label: "Work",
            })
            .await?;
        let unrelated_store_id =
            nook_core::StoreId::generate().map_err(NookDatabase::map_domain_error)?;
        let unrelated_marker = format!("pending_identity_reconciliation_v2:{unrelated_store_id}");
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: &unrelated_marker,
            value: "remaining-keyring-plan",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: device_access::DEVICE_ACCESS_PROFILE_KEY,
            value: "companion-access-evidence",
        })
        .await?;
        assert_eq!(
            NookDatabase::load_keyring_directory().await?.selection(),
            &KeyringSelection::Selected(second.keyring.keyring_id.clone())
        );

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(first_key.app_id().clone()),
        }
        .execute()
        .await?;
        let retried_recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(first_key.app_id().clone()),
        }
        .execute()
        .await?;
        assert_eq!(retried_recovery, recovery);

        let resumed_after_reload = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(second_key.app_id().clone()),
        }
        .execute()
        .await?;
        assert_eq!(resumed_after_reload, recovery);

        let directory = NookDatabase::load_keyring_directory().await?;
        assert_eq!(directory.keyrings().len(), 1);
        let remaining_keyring = directory
            .keyrings()
            .first()
            .ok_or_else(|| NookError::Database("remaining keyring must be present".to_owned()))?;
        assert_eq!(remaining_keyring.keyring_id, second.keyring.keyring_id);
        assert!(directory.retired_app_ids().contains(first_key.app_id()));
        let remaining_key_store = NookDatabase::load_local_key_store().await?;
        assert_eq!(remaining_key_store.entries().len(), 1);
        assert_eq!(
            remaining_key_store
                .entries()
                .first()
                .ok_or_else(|| NookError::Database(
                    "remaining keyring entry must be present".to_owned()
                ))?
                .app_id(),
            second_key.app_id()
        );
        assert_ne!(first.keyring.keyring_id, second.keyring.keyring_id);
        assert_eq!(
            NookDatabase::idb_get_string(&unrelated_marker).await?,
            StoredStringRecord::Stored("remaining-keyring-plan".to_owned())
        );
        assert_eq!(
            NookDatabase::idb_get_string(device_access::DEVICE_ACCESS_PROFILE_KEY).await?,
            StoredStringRecord::Stored("companion-access-evidence".to_owned())
        );

        recovery.complete().await?;
        NookDatabase::idb_delete_key(&unrelated_marker).await?;
        NookDatabase::idb_delete_key(device_access::DEVICE_ACCESS_PROFILE_KEY).await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn scoped_recovery_preserves_a_different_surviving_selection() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let third_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        let third_wrapped = NookDatabase::passkey_fixture(&third_key)?;
        let first =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &first_key,
                record: &first_wrapped,
                label: "Personal",
            })
            .await?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;
        let third =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &third_key,
                record: &third_wrapped,
                label: "Family",
            })
            .await?;

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(first_key.app_id().clone()),
        }
        .execute()
        .await?;

        let directory = NookDatabase::load_keyring_directory().await?;
        assert_eq!(directory.keyrings().len(), 2);
        assert_eq!(
            directory.selection(),
            &KeyringSelection::Selected(third.keyring.keyring_id)
        );
        assert!(directory.retired_app_ids().contains(first_key.app_id()));
        let retained_keyring = directory
            .keyrings()
            .first()
            .ok_or_else(|| NookError::Database("retained keyring must be present".to_owned()))?;
        assert_ne!(first.keyring.keyring_id, retained_keyring.keyring_id);
        recovery.complete().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn recovery_rejects_a_corrupt_key_store_without_replacing_the_directory()
    -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;
        let directory_before = match NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await? {
            StoredStringRecord::Stored(value) => Ok(value),
            StoredStringRecord::MissingKey => Err(NookError::IndexedDb(
                "Keyring directory is missing".to_owned(),
            )),
        }?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: local_key_store::LOCAL_KEY_STORE_KEY,
            value: "{future-or-corrupt",
        })
        .await?;

        let result = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(second_key.app_id().clone()),
        }
        .execute()
        .await;

        assert!(matches!(
            result,
            Err(NookError::IndexedDb(message)) if message == "Local key store decode error"
        ));
        assert_eq!(
            NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await?,
            StoredStringRecord::Stored(directory_before)
        );
        assert_eq!(
            NookDatabase::idb_get_string(local_key_store::LOCAL_KEY_STORE_KEY).await?,
            StoredStringRecord::Stored("{future-or-corrupt".to_owned())
        );
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn scoped_recovery_preserves_simple_genesis_owned_by_a_remaining_keyring()
    -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        let first =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &first_key,
                record: &first_wrapped,
                label: "Personal",
            })
            .await?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;
        let pending = keyring::OrdinarySimpleGenesisRequest {
            app_key: &first_key,
            label: "Personal",
        }
        .begin_or_resume()
        .await?;
        assert_eq!(pending.keyring_id, first.keyring.keyring_id);

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(second_key.app_id().clone()),
        }
        .execute()
        .await?;

        let preserved = PendingSimpleGenesis::load_for_store(pending.store_id.as_str())
            .await?
            .require_pending()
            .map_err(|_| NookError::IndexedDb("Pending Simple genesis was erased".to_owned()))?;
        assert_eq!(preserved.keyring_id, first.keyring.keyring_id);
        recovery.complete().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn peer_only_keyring_does_not_block_replacement_local_protection() -> Result<(), NookError>
    {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let local_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let wrapped = NookDatabase::passkey_fixture(&local_key)?;
        let saved =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &local_key,
                record: &wrapped,
                label: "Personal",
            })
            .await?;
        let peer_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let keyring_id = saved.keyring.keyring_id.clone();
        NookDatabase::update_keyring_directory(move |directory| {
            directory
                .add_selected_member(nook_core::KeyringMember {
                    app_id: peer_key.app_id().clone(),
                    auth_id: peer_key.auth_id(),
                    public_key: peer_key.public_key(),
                    signing_public_key: DeviceSigningPublicKey::Unavailable,
                    label: MemberLabelState::Unnamed,
                })
                .map(KeyringDirectoryWrite::from)
                .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))
        })
        .await?;

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(local_key.app_id().clone()),
        }
        .execute()
        .await?;

        let recovered_directory = NookDatabase::load_keyring_directory().await?;
        assert_eq!(recovered_directory.selection(), &KeyringSelection::Empty);
        assert_eq!(recovered_directory.keyrings().len(), 1);
        assert_eq!(
            recovered_directory
                .keyrings()
                .first()
                .ok_or_else(|| NookError::Database("recovered keyring must be present".to_owned()))?
                .keyring_id,
            keyring_id
        );
        recovery.complete().await?;
        let replacement_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let replacement_wrapped = NookDatabase::passkey_fixture(&replacement_key)?;
        let replacement =
            NookDatabase::save_protected_local_keyring(KeyringDbSaveProtectedLocalKeyring {
                app_key: &replacement_key,
                record: &replacement_wrapped,
                label: "Recovered",
            })
            .await?;
        assert_ne!(replacement.keyring.keyring_id, keyring_id);
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn scoped_recovery_rejects_an_unattributed_sentinel_marker() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &second_key,
            record: &second_wrapped,
            label: "Work",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY,
            value: "{}",
        })
        .await?;

        let result = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(second_key.app_id().clone()),
        }
        .execute()
        .await;

        assert!(matches!(
            result,
            Err(NookError::Database(message)) if message.contains("Sentinel")
        ));
        assert_eq!(
            NookDatabase::load_local_key_store().await?.entries().len(),
            2
        );
        assert_eq!(
            NookDatabase::idb_get_string(indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY)
                .await?,
            StoredStringRecord::Stored("{}".to_owned())
        );
        NookDatabase::idb_delete_key(indexed_db::SENTINEL_GENESIS_FINALIZATION_PENDING_KEY).await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
