//! Guarded string updates run inside one database transaction.
use super::{ReadStringRecordRequest, StoredStringRecord, TransactionMode};
#[cfg(test)]
use crate::IdbPutStringRequest;
use crate::KeyringDbLocalKeyEntryForAppIdFromStore;
use crate::storage::keyring::StoredKeyringProtection;
use crate::{NookDatabase, NookError};
use nook_auth2::{CredentialFingerprint, CredentialLabel, WebAuthnCredentialId};
use nook_core::AppId;

pub(crate) struct IndexedDbUpdate<'a, F> {
    pub(crate) key: &'a str,
    pub(crate) guard: StringUpdateGuard<'a>,
    pub(crate) update: F,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StringUpdateGuard<'a> {
    Unconditional,
    WrappedCredentialFingerprint(&'a CredentialLabel),
    AppWrappedCredentialFingerprint {
        app_id: &'a AppId,
        expected: &'a CredentialLabel,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StringUpdateResult {
    Applied,
    GuardRejected,
}

/// Rejection owns only the transaction to close. No callback can be run
/// until the current wrapped credential has been checked in this transaction.
enum StringAdmission<'a> {
    Rejected(rexie::Transaction),
    Authorized(AuthorizedStringUpdate<'a>),
}

struct AuthorizedStringUpdate<'a> {
    _connection: NookDatabase,
    key: &'a str,
    transaction: rexie::Transaction,
    store: rexie::Store,
}

impl StringUpdateGuard<'_> {
    async fn authorize(self, key: &str) -> Result<StringAdmission<'_>, NookError> {
        NookDatabase::check_vault_key(key)?;
        let rexie = NookDatabase::open_nook_database().await?;
        // IndexedDB serializes read-write transactions that overlap one object
        // store. Keeping both operations in this transaction prevents two tabs
        // from reading the same profile and later overwriting each other's update.
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Atomic string update transaction error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Atomic string update store error: {error:?}"))
        })?;
        let (wrapped, expected) = match self {
            StringUpdateGuard::Unconditional => {
                return Ok(StringAdmission::Authorized(AuthorizedStringUpdate {
                    _connection: rexie,
                    key,
                    transaction,
                    store,
                }));
            }
            StringUpdateGuard::WrappedCredentialFingerprint(expected) => {
                match NookDatabase::selected_local_key_entry_for_store(&store).await? {
                    StoredKeyringProtection::Protected(entry) => {
                        (entry.wrapped_app_key(), expected)
                    }
                    StoredKeyringProtection::Unprotected => {
                        return Ok(StringAdmission::Rejected(transaction));
                    }
                }
            }
            StringUpdateGuard::AppWrappedCredentialFingerprint { app_id, expected } => {
                match NookDatabase::local_key_entry_for_app_id_from_store(
                    KeyringDbLocalKeyEntryForAppIdFromStore {
                        store: &store,
                        app_id,
                    },
                )
                .await?
                {
                    StoredKeyringProtection::Protected(entry) => {
                        (entry.wrapped_app_key(), expected)
                    }
                    StoredKeyringProtection::Unprotected => {
                        return Ok(StringAdmission::Rejected(transaction));
                    }
                }
            }
        };
        let authorized = WebAuthnCredentialId::try_from(&wrapped).is_ok_and(|bytes| {
            &CredentialLabel::from(CredentialFingerprint::from(&bytes)) == expected
        });
        Ok(if authorized {
            StringAdmission::Authorized(AuthorizedStringUpdate {
                _connection: rexie,
                key,
                transaction,
                store,
            })
        } else {
            StringAdmission::Rejected(transaction)
        })
    }
}

/// A serialized mutation can only be applied after admission in this transaction.
#[derive(derive_more::From)]
pub(crate) struct AtomicStringWrite(String);

impl AtomicStringWrite {
    pub(crate) async fn update<F>(
        request: IndexedDbUpdate<'_, F>,
    ) -> Result<StringUpdateResult, NookError>
    where
        F: FnOnce(StoredStringRecord) -> Result<Self, NookError>,
    {
        let IndexedDbUpdate { key, guard, update } = request;
        let admitted = match guard.authorize(key).await? {
            StringAdmission::Rejected(transaction) => {
                transaction.done().await.map_err(|error| {
                    NookError::IndexedDb(format!("Atomic string guard completion error: {error:?}"))
                })?;
                return Ok(StringUpdateResult::GuardRejected);
            }
            StringAdmission::Authorized(admitted) => admitted,
        };
        let AuthorizedStringUpdate {
            _connection,
            key,
            transaction,
            store,
        } = admitted;
        let id_key = serde_wasm_bindgen::to_value(key).map_err(|error| {
            NookError::IndexedDb(format!("Atomic string update key error: {error:?}"))
        })?;
        let current = NookDatabase::read_string_record(ReadStringRecordRequest {
            store: &store,
            key,
            context: "Atomic string update",
        })
        .await?;
        let Self(updated) = update(current)?;
        let updated_value = serde_wasm_bindgen::to_value(&updated).map_err(|error| {
            NookError::IndexedDb(format!("Atomic string update encode error: {error:?}"))
        })?;
        store
            .put(&updated_value, Some(&id_key))
            .await
            .map_err(|error| {
                NookError::IndexedDb(format!("Atomic string update write error: {error:?}"))
            })?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Atomic string update completion error: {error:?}"))
            })?;
        Ok(StringUpdateResult::Applied)
    }
}

#[cfg(test)]
impl AtomicStringWrite {
    pub(in crate::storage) fn assert_wire(&self, expected: &str) {
        let Self(value) = self;
        assert!(
            value.eq(expected),
            "stored marker must preserve its exact wire representation"
        );
    }

    pub(in crate::storage) async fn install_fixture(&self, key: &str) -> Result<(), NookError> {
        let Self(value) = self;
        NookDatabase::idb_put_string(IdbPutStringRequest { key, value }).await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::NookVaultManager;
    use nook_core::{NookFailure, ValidationKind};
    use rexie::Rexie;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn invalid_app_id_precedes_name_validation_and_preserves_atomic_write()
    -> Result<(), crate::NookError> {
        let _ = Rexie::delete("nook_db").await;
        assert_eq!(
            AtomicStringWrite::update(IndexedDbUpdate {
                key: "device_access_profile",
                guard: StringUpdateGuard::Unconditional,
                update: |value| match value {
                    StoredStringRecord::Stored(raw) =>
                        Ok(AtomicStringWrite::from(format!("{raw}-updated"))),
                    StoredStringRecord::MissingKey =>
                        Ok(AtomicStringWrite::from("-updated".to_owned())),
                }
            })
            .await?,
            StringUpdateResult::Applied
        );
        let rename = NookVaultManager::new()
            .set_device_access_passkey_name(
                "not-an-app-id".to_owned(),
                "fingerprint".to_owned(),
                "invalid\0name".to_owned(),
            )
            .await;
        assert!(matches!(
            rename,
            Err(rejection) if NookFailure::from(&rejection) == NookFailure::Validation(ValidationKind::DeviceIdInvalid)
        ));
        assert_eq!(
            NookDatabase::idb_get_string("device_access_profile").await?,
            StoredStringRecord::Stored(("-updated").to_owned())
        );

        NookDatabase::clear_vault_db().await?;
        Ok(())
    }
}
