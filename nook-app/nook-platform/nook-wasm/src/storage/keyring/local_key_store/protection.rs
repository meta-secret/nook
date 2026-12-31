#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Protection admission and ordered publication inside the caller's keyring transaction.
#[cfg(test)]
use super as local_key_store;
use super::ProtectedLocalKeyringSave;
use super::signing::{KeyringMemberSigner, KeyringSigningEvidence, MemberSigner};
#[cfg(test)]
use crate::IdbPutStringRequest;
use crate::KeyringDbEnsureLocalKeyringInDirectory;
#[cfg(test)]
use crate::KeyringDbSaveNewProtectedLocalKeyring;
use crate::KeyringDbWriteKeyringDirectory;
use crate::LocalKeyStoreDbLoadForStore;
use crate::LocalKeyStoreDbValidateDirectoryBinding;
use crate::LocalKeyStoreDbWrite;
use crate::storage::indexed_db;
use crate::storage::keyring::{
    LocalKeyringBootstrap, NewKeyringScope, PENDING_SIMPLE_GENESIS_KEY, recovery,
};
use crate::{NookDatabase, NookError};
use nook_core::MemberLabelState;
use nook_core::{
    AppKey, KeyringDirectory, KeyringId, LocalKeyProtection, LocalKeyStore, SigningSeedHex,
    WrappedDeviceIdentity,
};
use nook_core::{DirectoryMemberSigningUpdate, KeyringCreation, KeyringMemberSigningUpdate};
use rexie::Store;

mod admission;
pub(super) use admission::KeyringTransitionAdmission;
pub(in crate::storage::keyring) struct ProtectedKeyringPublication<'a> {
    pub(in crate::storage::keyring) store: &'a Store,
    pub(in crate::storage::keyring) directory: KeyringDirectory,
    pub(in crate::storage::keyring) app_key: &'a AppKey,
    pub(in crate::storage::keyring) wrapped_app_key: &'a WrappedDeviceIdentity,
}

/// Provider imports cannot supply an installation signer or a replacement label.
pub(in crate::storage::keyring) enum ProtectionTarget<'a> {
    Existing {
        label: &'a str,
        signer: MemberSigner<'a>,
    },
    New {
        label: &'a str,
        signer: MemberSigner<'a>,
        scope: NewKeyringScope<'a>,
    },
    Added {
        keyring_id: KeyringId,
        signer: &'a SigningSeedHex,
    },
}

struct AdmittedProtection<'a> {
    publication: ProtectedKeyringPublication<'a>,
    key_store: LocalKeyStore,
}

struct NewKeyringProposal<'a> {
    protection: AdmittedProtection<'a>,
    label: &'a str,
    signer: MemberSigner<'a>,
}

struct SelectedProtection<'a> {
    publication: ProtectedKeyringPublication<'a>,
    key_store: LocalKeyStore,
    keyring_id: KeyringId,
    signer: MemberSigner<'a>,
}

/// In-memory preparation, not transaction completion. Dropping performs no cleanup.
/// Callers cannot manufacture or reuse this private, non-Clone publication state.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::local_key_store::protection::PreparedProtectedKeyring;
/// ```
pub(in crate::storage::keyring) struct PreparedProtectedKeyring<'a> {
    store: &'a Store,
    directory: KeyringDirectory,
    key_store: LocalKeyStore,
    saved: ProtectedLocalKeyringSave,
}

impl<'a> ProtectedKeyringPublication<'a> {
    pub(in crate::storage::keyring) async fn prepare(
        self,
        target: ProtectionTarget<'a>,
    ) -> Result<PreparedProtectedKeyring<'a>, NookError> {
        self.admit().await?.select(target)?.protect()
    }

    async fn admit(self) -> Result<AdmittedProtection<'a>, NookError> {
        KeyringTransitionAdmission { store: self.store }
            .check()
            .await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: self.store,
            directory: &self.directory,
        })
        .await?;
        Ok(AdmittedProtection {
            publication: self,
            key_store,
        })
    }
}

impl NewKeyringScope<'_> {
    fn admit<'a>(
        self,
        proposal: NewKeyringProposal<'a>,
    ) -> Result<SelectedProtection<'a>, NookError> {
        let NewKeyringProposal {
            protection:
                AdmittedProtection {
                    mut publication,
                    key_store,
                },
            label,
            signer,
        } = proposal;
        // A second tab may finish setup while the authenticator is open.
        match self {
            Self::BesideApplicant(applicant) => {
                match publication
                    .directory
                    .selected()
                    .map_err(NookDatabase::map_domain_error)?
                {
                    selected
                        if selected.has_app_id(applicant)
                            && !matches!(
                                selected.reservations(),
                                nook_auth2::JoinReservations::Clear
                            ) => {}
                    _ => {
                        return Err(NookError::Database(
                            "The pending applicant changed during setup.".to_owned(),
                        ));
                    }
                }
            }
            Self::FirstDevice
                if !publication.directory.keyrings().is_empty()
                    || !key_store.entries().is_empty() =>
            {
                return Err(NookError::Refusal(
                    nook_core::Refusal::DeviceProtectionAuthorizationRequired,
                ));
            }
            Self::Additional | Self::FirstDevice => {}
        }
        let created = publication
            .directory
            .create_keyring(KeyringCreation {
                label,
                app_key: publication.app_key,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        publication.directory = created.directory;
        Ok(SelectedProtection {
            publication,
            key_store,
            keyring_id: created.keyring_id,
            signer,
        })
    }
}

impl<'a> AdmittedProtection<'a> {
    fn select(mut self, target: ProtectionTarget<'a>) -> Result<SelectedProtection<'a>, NookError> {
        let (keyring_id, signer) = match target {
            ProtectionTarget::Existing { label, signer } => {
                let ensured = NookDatabase::ensure_local_keyring_in_directory(
                    KeyringDbEnsureLocalKeyringInDirectory {
                        directory: self.publication.directory,
                        app_key: self.publication.app_key,
                        label,
                        bootstrap: LocalKeyringBootstrap::Protecting(&self.key_store),
                    },
                )?;
                self.publication.directory = ensured.directory;
                (ensured.keyring.keyring_id, signer)
            }
            ProtectionTarget::New {
                label,
                signer,
                scope,
            } => {
                return scope.admit(NewKeyringProposal {
                    protection: self,
                    label,
                    signer,
                });
            }
            ProtectionTarget::Added { keyring_id, signer } => {
                if !self
                    .publication
                    .directory
                    .keyrings()
                    .iter()
                    .any(|keyring| keyring.keyring_id == keyring_id)
                {
                    return Err(NookError::Database("Added keyring disappeared".to_owned()));
                }
                (keyring_id, MemberSigner::Passkey(signer))
            }
        };
        Ok(SelectedProtection {
            publication: self.publication,
            key_store: self.key_store,
            keyring_id,
            signer,
        })
    }
}

impl<'a> SelectedProtection<'a> {
    fn protect(self) -> Result<PreparedProtectedKeyring<'a>, NookError> {
        let Self {
            publication,
            key_store,
            keyring_id,
            signer,
        } = self;
        let ProtectedKeyringPublication {
            store,
            directory,
            app_key,
            wrapped_app_key,
        } = publication;
        let member = KeyringMemberSigner::try_from(KeyringSigningEvidence {
            directory: &directory,
            keyring_id: &keyring_id,
            app_key,
        })?;
        let (updated, signing_public_key) = match key_store.entry(&keyring_id) {
            LocalKeyProtection::Protected(entry) => {
                let signing = member.open(entry)?;
                let (entry, public_key) =
                    signing.protect(app_key.prepare_local_protection(wrapped_app_key.clone())?)?;
                (key_store.replace(entry), public_key)
            }
            LocalKeyProtection::Unprotected => {
                let signing = member.provision(signer)?;
                let (entry, public_key) =
                    signing.protect(app_key.prepare_local_protection(wrapped_app_key.clone())?)?;
                (key_store.insert(entry), public_key)
            }
        };
        let key_store = updated.map_err(|error| NookError::Database(error.to_string()))?;
        let directory = directory
            .set_member_signing_public_key(DirectoryMemberSigningUpdate {
                keyring_id: &keyring_id,
                member: KeyringMemberSigningUpdate {
                    app_id: app_key.app_id(),
                    signing_public_key: &signing_public_key,
                },
            })
            .map_err(|rejected| NookDatabase::map_domain_error(rejected.into_cause()))?;
        NookDatabase::validate_key_store_directory_binding(
            LocalKeyStoreDbValidateDirectoryBinding {
                key_store: &key_store,
                directory: &directory,
            },
        )?;
        let keyring = directory
            .keyrings()
            .iter()
            .find(|keyring| keyring.keyring_id == keyring_id)
            .cloned()
            .ok_or_else(|| NookError::Database("Protected keyring disappeared".to_owned()))?;
        Ok(PreparedProtectedKeyring {
            store,
            directory,
            key_store,
            saved: ProtectedLocalKeyringSave {
                keyring,
                signing_public_key,
            },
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

    use super::local_key_store;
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
        {
            let prepared = ProtectedKeyringPublication {
                store: &store,
                directory,
                app_key: &app_key,
                wrapped_app_key: &wrapped,
            }
            .prepare(ProtectionTarget::Existing {
                label: "Personal",
                signer: MemberSigner::Installation,
            })
            .await?;
            assert_eq!(prepared.saved.keyring.keyring_id, saved.keyring.keyring_id);
        }
        assert_eq!(
            NookDatabase::read_string_record(indexed_db::ReadStringRecordRequest {
                store: &store,
                key: LOCAL_KEY_STORE_KEY,
                context: "Test keyring"
            })
            .await?,
            original_key_store
        );
        assert_eq!(
            NookDatabase::read_string_record(indexed_db::ReadStringRecordRequest {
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
