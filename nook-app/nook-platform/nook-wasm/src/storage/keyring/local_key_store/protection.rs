#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Protection admission and ordered publication inside the caller's keyring transaction.
#[cfg(test)]
use super as local_key_store;
use super::ProtectedLocalKeyringSave;
use super::signing::{
    CheckedKeyringSigningMaterial, KeyringSigningEvidence, KeyringSigningSource, MemberSigner,
    SigningSeedOrigin,
};
#[cfg(test)]
use crate::IdbPutStringRequest;
use crate::KeyringDbEnsureLocalKeyringInDirectory;
#[cfg(test)]
use crate::KeyringDbSaveNewProtectedLocalKeyring;
use crate::KeyringDbWriteKeyringDirectory;
use crate::LocalKeyStoreDbLoadForStore;
use crate::LocalKeyStoreDbReadString;
use crate::LocalKeyStoreDbValidateDirectoryBinding;
use crate::LocalKeyStoreDbWrite;
use crate::storage::indexed_db;
use crate::storage::keyring::{NewKeyringScope, PENDING_SIMPLE_GENESIS_KEY, recovery};
use crate::{NookDatabase, NookError};
use nook_core::MemberLabelState;
use nook_core::{
    AppKey, KeyringDirectory, KeyringId, KeyringSelection, LocalKeyStore, LocalKeyStoreEntry,
    SigningSeedHex, WrappedDeviceIdentity,
};
use nook_core::{DirectoryMemberSigningUpdate, KeyringCreation, KeyringMemberSigningUpdate};
use rexie::Store;

mod admission;
pub(super) use admission::KeyringTransitionAdmission;
pub(crate) struct ProtectedKeyringPublication<'a> {
    pub(crate) store: &'a Store,
    pub(crate) directory: KeyringDirectory,
    pub(crate) app_key: &'a AppKey,
    pub(crate) wrapped_app_key: &'a WrappedDeviceIdentity,
    pub(crate) label: &'a str,
}
struct ProtectedKeyringSelection<'s> {
    key_store: LocalKeyStore,
    keyring_id: KeyringId,
    seed_origin: SigningSeedOrigin<'s>,
}
/// In-memory preparation, not transaction completion. Dropping performs no cleanup.
/// Callers cannot manufacture or reuse this private, non-Clone publication state.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::local_key_store::protection::PreparedProtectedKeyring;
/// ```
struct PreparedProtectedKeyring<'a> {
    store: &'a Store,
    directory: KeyringDirectory,
    key_store: LocalKeyStore,
    keyring_id: KeyringId,
    signing: CheckedKeyringSigningMaterial,
}
impl<'a> ProtectedKeyringPublication<'a> {
    pub(crate) async fn save_existing(
        mut self,
        signer: MemberSigner<'_>,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        KeyringTransitionAdmission { store: self.store }
            .check()
            .await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: self.store,
            directory: &self.directory,
        })
        .await?;
        // Peer-only recovery can bootstrap an independent local keyring.
        let allow_peer_only_bootstrap = key_store.entries().is_empty()
            && matches!(self.directory.selection(), KeyringSelection::Empty);
        let ensured = NookDatabase::ensure_local_keyring_in_directory(
            KeyringDbEnsureLocalKeyringInDirectory {
                directory: self.directory,
                app_key: self.app_key,
                label: self.label,
                allow_peer_only_bootstrap,
            },
        )?;
        self.directory = ensured.directory;
        self.prepare(ProtectedKeyringSelection {
            key_store,
            keyring_id: ensured.value.keyring_id,
            seed_origin: match signer {
                MemberSigner::Installation => SigningSeedOrigin::ExistingInstallation,
                MemberSigner::Passkey(seed) => SigningSeedOrigin::Passkey(seed),
            },
        })
        .await?
        .persist()
        .await
    }
    pub(crate) async fn save_new(
        mut self,
        signer: MemberSigner<'_>,
        scope: NewKeyringScope<'_>,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        KeyringTransitionAdmission { store: self.store }
            .check()
            .await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: self.store,
            directory: &self.directory,
        })
        .await?;
        // Recheck under the same write transaction as publication: a second
        // tab may have finished setup while the authenticator was open.
        if let NewKeyringScope::BesideApplicant(applicant) = scope {
            let selected = self
                .directory
                .selected()
                .map_err(NookDatabase::map_domain_error)?;
            if !selected.has_app_id(applicant) || !selected.has_reserved_join() {
                return Err(NookError::Database(
                    "The pending applicant changed during setup.".to_owned(),
                ));
            }
        }
        if matches!(scope, NewKeyringScope::FirstInvitedDevice)
            && (!self.directory.keyrings().is_empty() || !key_store.entries().is_empty())
        {
            return Err(NookError::Refusal(
                nook_core::Refusal::DeviceProtectionAuthorizationRequired,
            ));
        }
        let created = self
            .directory
            .create_keyring(KeyringCreation {
                label: self.label,
                app_key: self.app_key,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        self.directory = created.directory;
        self.prepare(ProtectedKeyringSelection {
            key_store,
            keyring_id: created.keyring_id,
            seed_origin: match signer {
                MemberSigner::Installation => SigningSeedOrigin::NewKeyring,
                MemberSigner::Passkey(seed) => SigningSeedOrigin::Passkey(seed),
            },
        })
        .await?
        .persist()
        .await
    }
    /// Protect the passkey's app key under a keyring this directory just
    /// gained from a provider, with the signer the keyring's log lists.
    pub(crate) async fn save_added(
        self,
        keyring_id: KeyringId,
        signer: &SigningSeedHex,
    ) -> Result<ProtectedLocalKeyringSave, NookError> {
        KeyringTransitionAdmission { store: self.store }
            .check()
            .await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: self.store,
            directory: &self.directory,
        })
        .await?;
        self.prepare(ProtectedKeyringSelection {
            key_store,
            keyring_id,
            seed_origin: SigningSeedOrigin::Passkey(signer),
        })
        .await?
        .persist()
        .await
    }
    async fn prepare(
        mut self,
        selection: ProtectedKeyringSelection<'_>,
    ) -> Result<PreparedProtectedKeyring<'a>, NookError> {
        let ProtectedKeyringSelection {
            key_store,
            keyring_id,
            seed_origin,
        } = selection;
        let existing = key_store.entry(&keyring_id);
        let replaces_existing = matches!(&existing, nook_core::LocalKeyProtection::Protected(_));
        let evidence = KeyringSigningEvidence {
            directory: &self.directory,
            keyring_id: &keyring_id,
            app_id: self.app_key.app_id(),
        };
        let established = evidence.public_key()?;
        let vaults = evidence.vaults()?;
        let signing = KeyringSigningSource {
            existing,
            app_key: self.app_key,
            origin: seed_origin,
            established: &established,
            vaults,
        }
        .check()?;
        let entry = LocalKeyStoreEntry::protected(
            keyring_id.clone(),
            self.app_key,
            self.wrapped_app_key.clone(),
            signing.seed(),
        )?;
        let key_store = if replaces_existing {
            key_store.replace(entry)
        } else {
            key_store.insert(entry)
        }
        .map_err(|error| NookError::Database(error.to_string()))?;
        self.directory = self
            .directory
            .set_member_signing_public_key(DirectoryMemberSigningUpdate {
                keyring_id: &keyring_id,
                member: KeyringMemberSigningUpdate {
                    app_id: self.app_key.app_id(),
                    signing_public_key: signing.public_key(),
                },
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        NookDatabase::validate_key_store_directory_binding(
            LocalKeyStoreDbValidateDirectoryBinding {
                key_store: &key_store,
                directory: &self.directory,
            },
        )?;
        Ok(PreparedProtectedKeyring {
            store: self.store,
            directory: self.directory,
            key_store,
            keyring_id,
            signing,
        })
    }
}
mod publication;
#[cfg(test)]
mod tests {

    use super::*;
    use crate::storage::keyring::{self, LocalKeyringSigner};
    use crate::storage::keyring::{recovery, simple_genesis};

    use nook_core::AppKey;

    use rexie::TransactionMode;

    use super::{
        ProtectedKeyringPublication, ProtectedKeyringSelection, ProtectedLocalKeyringSave,
        SigningSeedOrigin, local_key_store,
    };
    use crate::NookError;

    use local_key_store::LOCAL_KEY_STORE_KEY;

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
    async fn only_an_unchanged_passkey_record_can_unlock_the_signer() -> anyhow::Result<()> {
        NookDatabase::clear_vault_db().await?;
        let (app_key, wrapped, saved) = PasskeyKeyringFixture {
            label: "Historical",
        }
        .create()
        .await?;
        let changed = NookDatabase::passkey_fixture(&app_key)?;
        let signer = || LocalKeyringSigner { app_key: &app_key };
        assert!(signer().load_after_unlock(&changed).await.is_err());
        assert_eq!(
            signer().load_after_unlock(&wrapped).await?,
            saved.signing_public_key
        );
        NookDatabase::clear_vault_db().await?;
        Ok(())
    }

    struct PasskeyKeyringFixture<'a> {
        label: &'a str,
    }
    impl PasskeyKeyringFixture<'_> {
        async fn create(
            self,
        ) -> Result<
            (
                AppKey,
                nook_core::WrappedDeviceIdentity,
                ProtectedLocalKeyringSave,
            ),
            NookError,
        > {
            let app_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
            let wrapped = NookDatabase::passkey_fixture(&app_key)?;
            let saved = NookDatabase::save_new_protected_local_keyring(
                KeyringDbSaveNewProtectedLocalKeyring {
                    app_key: &app_key,
                    record: &wrapped,
                    label: self.label,
                },
            )
            .await?;
            Ok((app_key, wrapped, saved))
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
    async fn dropping_prepared_publication_keeps_durable_keyring_and_signer()
    -> Result<(), NookError> {
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        let (app_key, wrapped, saved) =
            PasskeyKeyringFixture { label: "Personal" }.create().await?;
        let original_key_store = NookDatabase::idb_get_string(LOCAL_KEY_STORE_KEY).await?;
        let original_directory =
            NookDatabase::idb_get_string(keyring::KEYRING_DIRECTORY_KEY).await?;
        let db = NookDatabase::open_nook_database().await?;
        let transaction = db
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Prepared test transaction error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Prepared test store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        {
            let _prepared = ProtectedKeyringPublication {
                store: &store,
                directory,
                app_key: &app_key,
                wrapped_app_key: &wrapped,
                label: "Personal",
            }
            .prepare(ProtectedKeyringSelection {
                key_store,
                keyring_id: saved.keyring.keyring_id,
                seed_origin: SigningSeedOrigin::ExistingInstallation,
            })
            .await?;
        }
        assert_eq!(
            NookDatabase::key_store_read_string(LocalKeyStoreDbReadString {
                store: &store,
                key: LOCAL_KEY_STORE_KEY,
                context: "Test keyring"
            })
            .await?,
            original_key_store
        );
        assert_eq!(
            NookDatabase::key_store_read_string(LocalKeyStoreDbReadString {
                store: &store,
                key: keyring::KEYRING_DIRECTORY_KEY,
                context: "Test directory"
            })
            .await?,
            original_directory
        );
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Prepared test completion error: {error:?}"))
        })?;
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
    async fn final_keyring_creation_transaction_rechecks_pending_genesis() -> Result<(), NookError>
    {
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        let first_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let first_wrapped = NookDatabase::passkey_fixture(&first_key)?;
        NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
            app_key: &first_key,
            record: &first_wrapped,
            label: "Personal",
        })
        .await?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: simple_genesis::PENDING_SIMPLE_GENESIS_KEY,
            value: "pending",
        })
        .await?;
        let second_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let second_wrapped = NookDatabase::passkey_fixture(&second_key)?;

        let result =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &second_key,
                record: &second_wrapped,
                label: "Work",
            })
            .await;

        assert!(matches!(
            result,
            Err(NookError::Database(message)) if message.contains("Pending vault creation")
        ));
        assert_eq!(
            NookDatabase::load_local_key_store().await?.entries().len(),
            1
        );
        NookDatabase::idb_delete_key(simple_genesis::PENDING_SIMPLE_GENESIS_KEY).await?;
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
    async fn pending_recovery_cleanup_blocks_keyring_creation_and_activation()
    -> Result<(), NookError> {
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        let (_first_key, _, first) = PasskeyKeyringFixture { label: "Personal" }.create().await?;
        let (_second_key, _, _) = PasskeyKeyringFixture { label: "Work" }.create().await?;
        let replacement_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let replacement_wrapped = NookDatabase::passkey_fixture(&replacement_key)?;
        NookDatabase::idb_put_string(IdbPutStringRequest {
            key: recovery::PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            value: "pending",
        })
        .await?;

        let create_result =
            NookDatabase::save_new_protected_local_keyring(KeyringDbSaveNewProtectedLocalKeyring {
                app_key: &replacement_key,
                record: &replacement_wrapped,
                label: "Replacement",
            })
            .await;
        let activate_result = NookDatabase::select_local_keyring(first.keyring.keyring_id).await;

        assert!(
            matches!(create_result, Err(NookError::Database(message)) if message.contains("recovery cleanup"))
        );
        assert!(
            matches!(activate_result, Err(NookError::Database(message)) if message.contains("recovery cleanup"))
        );
        assert_eq!(
            NookDatabase::load_local_key_store().await?.entries().len(),
            2
        );

        NookDatabase::idb_delete_key(recovery::PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY).await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
