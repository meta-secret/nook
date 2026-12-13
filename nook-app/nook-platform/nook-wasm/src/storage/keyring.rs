//! Local keyring-directory persistence, independent of vault `store_id`.
pub(crate) use crate::storage::indexed_db::StoredStringRecord;
pub(crate) use nook_core::AppKeyMembership;
pub(crate) use nook_core::LocalKeyProtection;
pub(crate) use nook_core::MemberLabelState;

use super::indexed_db::MembershipTransaction;
use super::keyring_log::KeyringLogRead;
#[cfg(test)]
pub(crate) use crate::IdbPutStringRequest;
pub(crate) use crate::NookDatabase;
use crate::NookError;
use nook_auth2::KeyringDirectoryV1;
use nook_core::{
    AppId, AppKey, KeyringControlState, KeyringDirectory, KeyringId, KeyringSelection,
    MultiDeviceError, ReplicatedKeyringMembership, ReplicatedKeyringStanding,
    ReplicatedMembershipRequest,
};
use nook_core::{
    DirectoryMemberSigningUpdate, DirectoryOwnedVaultOpening, KeyringCreation,
    KeyringMemberSigningUpdate, KeyringVaultKeyOpening,
};
use rexie::TransactionMode;
mod join_reservation;
pub(crate) use join_reservation::JoinReservation;
mod lookup;
mod marker;
mod pending_genesis_store;
mod transition_context;
pub(crate) use lookup::{
    ProtectedKeyringLookup, ProtectedLocalKeyring, SelectedKeyring, StoredKeyring,
    StoredKeyringProtection,
};
pub(crate) use transition_context::PreviousLocalSelection;
mod genesis_cleanup;
mod local_key_store;
pub(crate) use local_key_store::LOCAL_KEY_STORE_KEY;
mod reconciliation;
pub(crate) use reconciliation::VerifiedPreviousEpoch;
mod recovery;
pub(crate) mod simple_genesis;
pub(crate) use genesis_cleanup::SimpleGenesisCompletion;
pub(crate) use local_key_store::{
    ApprovedKeyringJoin, LocalKeyStoreDbRebindLocalKeyring, LocalKeyStoreDbSaveAddedPasskeyKeyring,
    LocalKeyringSigner, MemberSigner, ProtectedLocalKeyringSave,
};

/// Named values required by `NookDatabase::local_key_entry_for_app_id_from_store`.
pub(crate) struct KeyringDbLocalKeyEntryForAppIdFromStore<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) app_id: &'a AppId,
}

/// Resolve the current signed membership for this app and keyring.
pub(crate) struct ReplicatedKeyringDirectoryWrite<'a> {
    pub(crate) keyring_id: &'a KeyringId,
    pub(crate) app_key: &'a AppKey,
}

/// Named values required by `NookDatabase::write_keyring_directory`.
pub(crate) struct KeyringDbWriteKeyringDirectory<'a> {
    pub(crate) store: &'a rexie::Store,
    pub(crate) directory: &'a KeyringDirectory,
}

/// Named values required by `NookDatabase::save_protected_local_keyring`.
#[cfg(test)]
pub(crate) struct KeyringDbSaveProtectedLocalKeyring<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
}

/// Named values required by `NookDatabase::save_new_protected_local_keyring`.
#[cfg(test)]
pub(crate) struct KeyringDbSaveNewProtectedLocalKeyring<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
}

/// Which local keyring a protected app key is saved under.
#[derive(Clone, Copy)]
pub(crate) enum ProtectedKeyringTarget<'a> {
    /// The keyring the app key already belongs to, or the first one here.
    Existing,
    /// A new keyring created for it.
    New(NewKeyringScope<'a>),
}

#[derive(Clone, Copy)]
pub(crate) enum NewKeyringScope<'a> {
    BesideApplicant(&'a AppId),
    Additional,
    FirstInvitedDevice,
}

/// Named values required by `NookDatabase::save_protected_member`.
pub(crate) struct KeyringDbSaveProtectedMember<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) record: &'a nook_core::WrappedDeviceIdentity,
    pub(crate) label: &'a str,
    pub(crate) signer: MemberSigner<'a>,
    pub(crate) target: ProtectedKeyringTarget<'a>,
}

/// Named values required by `NookDatabase::set_keyring_member_signing_public_key`.
pub(crate) struct KeyringDbSetKeyringMemberSigningPublicKey<'a> {
    pub(crate) keyring_id: &'a nook_core::KeyringId,
    pub(crate) app_id: &'a AppId,
    pub(crate) signing_public_key: &'a nook_core::DeviceSigningPublicKey,
}

/// Named values required by `NookDatabase::ensure_local_keyring_for_app_key`.
pub(crate) struct KeyringDbEnsureLocalKeyringForAppKey<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) label: &'a str,
}

/// Named values required by `NookDatabase::ensure_local_keyring_in_directory`.
pub(crate) struct KeyringDbEnsureLocalKeyringInDirectory<'a> {
    pub(crate) directory: KeyringDirectory,
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) label: &'a str,
    pub(crate) allow_peer_only_bootstrap: bool,
}

mod directory_write;
pub(crate) use directory_write::KeyringDirectoryWrite;

/// Named values required by `NookDatabase::generate_vault_dek_for_keyring`.
pub(crate) struct KeyringDbGenerateVaultDekForKeyring<'a> {
    pub(crate) keyring_id: &'a nook_core::KeyringId,
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) store_id: nook_core::StoreId,
}

pub(crate) use reconciliation::{
    KeyringReconciliationStore, PendingKeyringReconciliation, PendingKeyringRotation,
    ReconciliationIntent,
};
pub(crate) use recovery::{
    LocalKeyringRecovery, LocalKeyringRecoveryRequest, PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
    RecoveryTarget, RetiredInstallation,
};
pub(crate) use simple_genesis::PENDING_SIMPLE_GENESIS_KEY;
pub(crate) use simple_genesis::{
    OrdinarySimpleGenesisRequest, PendingSimpleGenesis, SimpleGenesisEventInput,
    SimpleGenesisProgress,
};

pub(super) const KEYRING_DIRECTORY_KEY: &str = KeyringDirectoryV1::STORAGE_KEY;
const RETIRED_APP_IDS_KEY: &str = "retired_app_ids_v1";

impl NookDatabase {
    pub(crate) fn map_domain_error(error: MultiDeviceError) -> NookError {
        NookError::from(error)
    }
}

impl NookDatabase {
    pub(crate) async fn load_keyring_directory() -> Result<KeyringDirectory, NookError> {
        match NookDatabase::idb_get_string(KEYRING_DIRECTORY_KEY).await? {
            StoredStringRecord::MissingKey => Ok(KeyringDirectory::empty()),
            StoredStringRecord::Stored(raw) => NookDatabase::decode_directory_value(&raw),
        }
    }
}

impl NookDatabase {
    fn decode_directory_value(raw: &str) -> Result<KeyringDirectory, NookError> {
        let directory = KeyringDirectoryV1::decode(raw).map_err(|_| {
            NookError::IndexedDb("Keyring directory decode error: invalid record.".into())
        })?;
        directory
            .into_validated()
            .map_err(NookDatabase::map_domain_error)
    }
}

impl NookDatabase {
    pub(super) async fn load_directory_for_write(
        store: &rexie::Store,
    ) -> Result<KeyringDirectory, NookError> {
        let current_id = serde_wasm_bindgen::to_value(KEYRING_DIRECTORY_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Keyring update key error: {error:?}"))
        })?;
        let current = store.get(current_id).await.map_err(|error| {
            NookError::IndexedDb(format!("Keyring update read error: {error:?}"))
        })?;
        let Some(value) = current.filter(|value| !value.is_undefined() && !value.is_null()) else {
            return Ok(KeyringDirectory::empty());
        };
        let raw: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
            NookError::IndexedDb(format!("Keyring update value error: {error:?}"))
        })?;
        NookDatabase::decode_directory_value(&raw)
    }
}

impl NookDatabase {
    async fn load_retired_app_ids(store: &rexie::Store) -> Result<Vec<AppId>, NookError> {
        let key = serde_wasm_bindgen::to_value(RETIRED_APP_IDS_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Retired app IDs key error: {error:?}"))
        })?;
        let Some(value) = store
            .get(key)
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Retired app IDs read error: {error:?}"))
            })?
            .filter(|value| !value.is_undefined() && !value.is_null())
        else {
            return Ok(Vec::new());
        };
        let raw: String = serde_wasm_bindgen::from_value(value).map_err(|error| {
            NookError::IndexedDb(format!("Retired app IDs value error: {error:?}"))
        })?;
        serde_json::from_str(&raw)
            .map_err(|error| NookError::IndexedDb(format!("Retired app IDs decode error: {error}")))
    }
}

impl NookDatabase {
    async fn write_keyring_directory(
        request: KeyringDbWriteKeyringDirectory<'_>,
    ) -> Result<(), NookError> {
        let KeyringDbWriteKeyringDirectory { store, directory } = request;
        directory
            .validate()
            .map_err(NookDatabase::map_domain_error)?;
        let current_id = serde_wasm_bindgen::to_value(KEYRING_DIRECTORY_KEY).map_err(|error| {
            NookError::IndexedDb(format!("Keyring update key error: {error:?}"))
        })?;
        let encoded = KeyringDirectoryV1::encode(directory).map_err(|error| {
            NookError::IndexedDb(format!("Keyring directory encode error: {error}"))
        })?;
        let encoded = serde_wasm_bindgen::to_value(&encoded).map_err(|error| {
            NookError::IndexedDb(format!("Keyring update value error: {error:?}"))
        })?;
        store
            .put(&encoded, Some(&current_id))
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring directory write error: {error:?}"))
            })?;
        Ok(())
    }
}

impl NookDatabase {
    /// Read the public name, membership and grants from one transaction.
    /// A concurrent log write can revoke access while a provider pull waits.
    pub(crate) async fn apply_replicated_keyring_directory(
        request: ReplicatedKeyringDirectoryWrite<'_>,
    ) -> Result<(), NookError> {
        let ReplicatedKeyringDirectoryWrite {
            keyring_id,
            app_key,
        } = request;
        let rexie = Self::open_nook_database().await?;
        let transaction = MembershipTransaction::new(&rexie)?;
        let vault = &transaction.vault;
        let events = &transaction.events;
        let log = Self::load_keyring_log_from_store(KeyringLogRead {
            store: events,
            keyring_id,
        })
        .await?;
        let latest = KeyringControlState::project(&log)?;
        match ReplicatedKeyringStanding::of(&latest, app_key.app_id()) {
            ReplicatedKeyringStanding::PendingJoin | ReplicatedKeyringStanding::NotListed => {
                return transaction.finish(Ok(Vec::new())).await;
            }
            ReplicatedKeyringStanding::ActiveMember | ReplicatedKeyringStanding::Revoked => {}
        }
        let membership = ReplicatedMembershipRequest {
            state: &latest,
            app_key,
        }
        .project()
        .map_err(Self::map_domain_error)?;
        let directory = Self::load_directory_for_write(vault).await?;
        let removed = membership.locally_owned_removals(&directory, keyring_id);
        let directory = directory
            .apply_replicated_membership(&ReplicatedKeyringMembership {
                keyring_id,
                app_key,
                members: membership.members,
                revoked: membership.revoked,
                own_grants: membership.own_grants,
                public_name: &latest.public_name,
                removed_vaults: membership.removed_vaults,
            })
            .map_err(|rejected| Self::map_domain_error(rejected.into_cause()))?;
        let publication = Self::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: vault,
            directory: &directory,
        })
        .await
        .map(|()| removed);
        transaction.finish(publication).await
    }
}

impl NookDatabase {
    pub(crate) async fn update_keyring_directory<F, T>(update: F) -> Result<T, NookError>
    where
        F: FnOnce(KeyringDirectory) -> Result<KeyringDirectoryWrite<T>, NookError>,
    {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("Keyring update error: {error:?}")))?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Keyring update store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let KeyringDirectoryWrite { directory, value } = update(directory)?;
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: &store,
            directory: &directory,
        })
        .await?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Keyring update completion error: {error:?}"))
            })?;
        Ok(value)
    }
}

impl NookDatabase {
    #[cfg(test)]
    pub(crate) async fn save_protected_local_keyring(
        request: KeyringDbSaveProtectedLocalKeyring<'_>,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        let KeyringDbSaveProtectedLocalKeyring {
            app_key,
            record,
            label,
        } = request;
        NookDatabase::save_protected_member(KeyringDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer: MemberSigner::Installation,
            target: ProtectedKeyringTarget::Existing,
        })
        .await
    }

    /// Test fixture: protect an app key as a new local keyring with an
    /// installation signer.
    #[cfg(test)]
    pub(crate) async fn save_new_protected_local_keyring(
        request: KeyringDbSaveNewProtectedLocalKeyring<'_>,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        let KeyringDbSaveNewProtectedLocalKeyring {
            app_key,
            record,
            label,
        } = request;
        NookDatabase::save_protected_member(KeyringDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer: MemberSigner::Installation,
            target: ProtectedKeyringTarget::New(NewKeyringScope::Additional),
        })
        .await
    }

    /// Protect an app key under a local keyring with the member signer the
    /// request names, in one transaction.
    pub(crate) async fn save_protected_member(
        request: KeyringDbSaveProtectedMember<'_>,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        let KeyringDbSaveProtectedMember {
            app_key,
            record,
            label,
            signer,
            target,
        } = request;
        let context = match target {
            ProtectedKeyringTarget::Existing => "Keyring setup",
            ProtectedKeyringTarget::New(_) => "Keyring creation",
        };
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(format!("{context} error: {error:?}")))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(format!("{context} store error: {error:?}")))?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let publication = local_key_store::ProtectedKeyringPublication {
            store: &store,
            directory,
            app_key,
            wrapped_app_key: record,
            label,
        };
        let keyring = match target {
            ProtectedKeyringTarget::Existing => publication.save_existing(signer).await,
            ProtectedKeyringTarget::New(scope) => publication.save_new(signer, scope).await,
        };
        if keyring.is_err() {
            drop(transaction.abort().await);
            return keyring;
        }
        if !transaction
            .done()
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("{context} completion error: {error:?}"))
            })?
            .is_committed()
        {
            return Err(NookError::IndexedDb(format!("{context} was aborted.")));
        }
        keyring
    }
}

impl NookDatabase {
    pub(crate) async fn set_keyring_member_signing_public_key(
        request: KeyringDbSetKeyringMemberSigningPublicKey<'_>,
    ) -> Result<(), NookError> {
        let KeyringDbSetKeyringMemberSigningPublicKey {
            keyring_id,
            app_id,
            signing_public_key,
        } = request;
        let keyring_id = keyring_id.clone();
        let app_id = app_id.clone();
        let signing_public_key = signing_public_key.clone();
        NookDatabase::update_keyring_directory(move |directory| {
            directory
                .set_member_signing_public_key(DirectoryMemberSigningUpdate {
                    keyring_id: &keyring_id,
                    member: KeyringMemberSigningUpdate {
                        app_id: &app_id,
                        signing_public_key: &signing_public_key,
                    },
                })
                .map(KeyringDirectoryWrite::from)
                .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))
        })
        .await
    }
}

/// Resolve the keyring owned by the current app key.
///
/// Persisted selection is only a default for a new browser session; an already-open
/// manager remains bound to its own app key when another tab changes that selection.
impl NookDatabase {
    pub(crate) async fn ensure_local_keyring_for_app_key(
        request: KeyringDbEnsureLocalKeyringForAppKey<'_>,
    ) -> Result<nook_core::Keyring, NookError> {
        let KeyringDbEnsureLocalKeyringForAppKey { app_key, label } = request;
        let app_key = app_key.clone();
        let label = label.to_owned();
        NookDatabase::update_keyring_directory(move |directory| {
            NookDatabase::ensure_local_keyring_in_directory(
                KeyringDbEnsureLocalKeyringInDirectory {
                    directory,
                    app_key: &app_key,
                    label: &label,
                    allow_peer_only_bootstrap: false,
                },
            )
        })
        .await
    }
}

impl NookDatabase {
    fn ensure_local_keyring_in_directory(
        request: KeyringDbEnsureLocalKeyringInDirectory<'_>,
    ) -> Result<KeyringDirectoryWrite<nook_core::Keyring>, NookError> {
        let KeyringDbEnsureLocalKeyringInDirectory {
            mut directory,
            app_key,
            label,
            allow_peer_only_bootstrap,
        } = request;
        let keyring_id = match directory
            .keyring_for_app_key(app_key)
            .map_err(NookDatabase::map_domain_error)?
        {
            AppKeyMembership::Enrolled(keyring_id) => keyring_id,
            AppKeyMembership::Unenrolled
                if directory.keyrings().is_empty() || allow_peer_only_bootstrap =>
            {
                let resolved_keyring = directory
                    .create_keyring(KeyringCreation {
                        label,
                        app_key,
                        member_label: MemberLabelState::Unnamed,
                    })
                    .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
                directory = resolved_keyring.directory;
                resolved_keyring.keyring_id
            }
            AppKeyMembership::Unenrolled => {
                return Err(NookError::from(MultiDeviceError::KeyringEnrollmentRequired));
            }
        };
        let value = directory
            .keyrings()
            .iter()
            .find(|keyring| keyring.keyring_id == keyring_id)
            .cloned()
            .ok_or_else(|| {
                NookError::MultiDevice(MultiDeviceError::KeyringNotFound {
                    keyring_id: keyring_id.to_string(),
                })
            })?;
        Ok(KeyringDirectoryWrite { directory, value })
    }
}

/// Bind a vault to its verified local keyring and event checkpoint.
pub(crate) struct VaultKeyringInput<'a> {
    pub(crate) app_key: &'a nook_core::AppKey,
    pub(crate) store_id: &'a nook_core::StoreId,
    pub(crate) secrets_envelope: nook_core::AgeArmoredCiphertext,
    pub(crate) members_envelope: nook_core::AgeArmoredCiphertext,
    pub(crate) key_epoch: nook_core::KeyringVaultDekEpoch,
    pub(crate) verified_previous_key_epoch: reconciliation::VerifiedPreviousEpoch,
    pub(crate) committed_event_ids: Vec<nook_core::KeyringVaultEventId>,
    pub(crate) checkpoint_ancestors: Vec<nook_core::KeyringVaultEventId>,
    pub(crate) authorized_auth_ids: Vec<nook_core::AuthKeyId>,
}

impl NookDatabase {
    pub(crate) async fn ensure_keyring_from_vault(
        input: VaultKeyringInput<'_>,
    ) -> Result<nook_core::Keyring, NookError> {
        input.reconcile().await
    }
}

impl NookDatabase {
    pub(crate) async fn generate_vault_dek_for_keyring(
        request: KeyringDbGenerateVaultDekForKeyring<'_>,
    ) -> Result<nook_core::VaultKeys, NookError> {
        let KeyringDbGenerateVaultDekForKeyring {
            keyring_id,
            app_key,
            store_id,
        } = request;
        let keyring_id = keyring_id.clone();
        let app_key = app_key.clone();
        NookDatabase::update_keyring_directory(move |directory| {
            directory
                .open_or_generate_vault_dek_for_keyring(DirectoryOwnedVaultOpening {
                    keyring_id: &keyring_id,
                    vault: KeyringVaultKeyOpening {
                        app_key: &app_key,
                        store_id,
                    },
                })
                .map(KeyringDirectoryWrite::from)
                .map_err(|rejected| NookError::from(rejected.into_cause()))
        })
        .await
    }
}

#[cfg(test)]
impl NookDatabase {
    pub(crate) async fn clear_keyring_directory_for_test() -> Result<(), NookError> {
        NookDatabase::clear_vault_db().await
    }
}

pub(crate) use local_key_store::{
    LocalKeyStoreDbEntryForAppIdFromStore, LocalKeyStoreDbLoadForStore, LocalKeyStoreDbReadString,
    LocalKeyStoreDbValidateDirectoryBinding, LocalKeyStoreDbWrite,
};

#[cfg(test)]
mod tests {

    use crate::storage::keyring::KeyringDirectoryWrite;

    use nook_core::KeyringCreation;
    use nook_core::{AppKey, KeyringDirectory, KeyringSelection};

    use super::*;
    use rexie::{Error as RexieError, TransactionResult};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[test]
    fn keyring_writes_require_a_committed_transaction() {
        assert_eq!(
            NookDatabase::require_commit(TransactionResult::Committed),
            Ok(())
        );
        assert_eq!(
            NookDatabase::require_commit(TransactionResult::Aborted),
            Err(RexieError::TransactioncommitFailed)
        );
    }

    #[test]
    fn directory_decode_error_does_not_echo_stored_fields() {
        let invalid = r#"{"private-field":"private-value"}"#;
        assert!(matches!(
            NookDatabase::decode_directory_value(invalid),
            Err(NookError::IndexedDb(message))
                if message == "Keyring directory decode error: invalid record."
        ));
    }

    #[wasm_bindgen_test]
    async fn existing_app_key_resolution_ignores_another_tabs_selection() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let first_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let first =
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &first_key,
                label: "Personal",
            })
            .await?;
        let second_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let second_id = NookDatabase::update_keyring_directory(move |directory| {
            directory
                .create_keyring(KeyringCreation {
                    label: "Work",
                    app_key: &second_key,
                    member_label: MemberLabelState::Unnamed,
                })
                .map(KeyringDirectoryWrite::from)
                .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))
        })
        .await?;

        let resolved =
            NookDatabase::ensure_local_keyring_for_app_key(KeyringDbEnsureLocalKeyringForAppKey {
                app_key: &first_key,
                label: "Ignored",
            })
            .await?;

        assert_eq!(resolved.keyring_id, first.keyring_id);
        assert_eq!(
            NookDatabase::load_keyring_directory().await?.selection(),
            &KeyringSelection::Selected(second_id),
        );
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[wasm_bindgen_test]
    async fn valid_directory_ignores_malformed_pending_genesis_marker() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory
            .create_keyring(KeyringCreation {
                label: "Personal",
                app_key: &app_key,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        directory = resolved_keyring.directory;
        let keyring_id = resolved_keyring.keyring_id;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: KEYRING_DIRECTORY_KEY,
            value: &serde_json::to_string(&directory)
                .map_err(|error| NookError::IndexedDb(error.to_string()))?,
        })
        .await?;
        let malformed_marker = "{\"futureFormat\":true}";
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: PENDING_SIMPLE_GENESIS_KEY,
            value: malformed_marker,
        })
        .await?;

        let loaded = NookDatabase::load_keyring_directory().await?;

        assert_eq!(
            loaded
                .selected()
                .map_err(NookDatabase::map_domain_error)?
                .keyring_id,
            keyring_id
        );
        assert_eq!(
            NookDatabase::idb_get_string(PENDING_SIMPLE_GENESIS_KEY).await?,
            StoredStringRecord::Stored((malformed_marker).to_owned())
        );
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
