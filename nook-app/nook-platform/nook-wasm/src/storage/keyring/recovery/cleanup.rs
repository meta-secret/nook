//! Crash-resumable cleanup journal for destructive local keyring recovery.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::storage::indexed_db::{ReadStringRecordRequest, StoredStringRecord};
use crate::{NookDatabase, NookError};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use rexie::TransactionMode;

use super::RetiredInstallation;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RecoveryCleanupState {
    Complete,
    Pending(LocalKeyringRecovery),
}

pub(crate) const PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY: &str =
    "pending_local_identity_recovery_cleanup_v1";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalKeyringRecoveryV1 {
    pub(crate) retired_app_id: RetiredInstallation,
    #[serde(rename = "has_remaining_local_identities")]
    pub(crate) has_remaining_local_keyrings: bool,
}

impl Versioned for LocalKeyringRecoveryV1 {
    type Family = LocalKeyringRecoveryVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub(crate) type LocalKeyringRecovery = Current<LocalKeyringRecoveryVersions>;

pub(crate) enum LocalKeyringRecoveryVersions {
    V1(LocalKeyringRecoveryV1),
}

impl VersionFamily for LocalKeyringRecoveryVersions {
    type Current = LocalKeyringRecoveryV1;
    const ID: ObjectId = ObjectId::LocalKeyringRecovery;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
    }
}

// A positional array cannot identify the target of a destructive cleanup.
impl TryFrom<&str> for LocalKeyringRecoveryV1 {
    type Error = NookError;

    fn try_from(raw: &str) -> Result<Self, Self::Error> {
        if !raw.trim_start().starts_with('{') {
            return Err(NookError::IndexedDb(
                "Recovery cleanup decode error.".to_owned(),
            ));
        }
        let stored = serde_json::from_str(raw)
            .map_err(|_| NookError::IndexedDb("Recovery cleanup decode error.".to_owned()))?;
        Ok(LocalKeyringRecoveryVersions::V1(stored).curr())
    }
}
impl TryFrom<&LocalKeyringRecoveryV1> for String {
    type Error = NookError;

    fn try_from(marker: &LocalKeyringRecoveryV1) -> Result<Self, Self::Error> {
        serde_json::to_string(marker)
            .map_err(|_| NookError::IndexedDb("Recovery cleanup encode error.".to_owned()))
    }
}
impl LocalKeyringRecoveryV1 {
    pub(super) async fn load_pending(
        store: &rexie::Store,
    ) -> Result<RecoveryCleanupState, NookError> {
        match NookDatabase::read_string_record(ReadStringRecordRequest {
            store,
            key: PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            context: "Recovery cleanup",
        })
        .await?
        {
            StoredStringRecord::MissingKey => Ok(RecoveryCleanupState::Complete),
            StoredStringRecord::Stored(raw) => {
                Self::try_from(raw.as_str()).map(RecoveryCleanupState::Pending)
            }
        }
    }

    pub(crate) async fn has_pending() -> Result<bool, NookError> {
        Ok(matches!(
            NookDatabase::idb_get_string(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY).await?,
            StoredStringRecord::Stored(_)
        ))
    }

    pub(super) async fn write_pending(&self, store: &rexie::Store) -> Result<(), NookError> {
        let raw = String::try_from(self)?;
        let key = serde_wasm_bindgen::to_value(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY)
            .map_err(|error| {
                NookError::IndexedDb(format!("Recovery cleanup key error: {error:?}"))
            })?;
        let value = serde_wasm_bindgen::to_value(&raw).map_err(|error| {
            NookError::IndexedDb(format!("Recovery cleanup value error: {error:?}"))
        })?;
        store.put(&value, Some(&key)).await.map_err(|error| {
            NookError::IndexedDb(format!("Recovery cleanup write error: {error:?}"))
        })?;
        Ok(())
    }

    pub(crate) async fn complete(self) -> Result<(), NookError> {
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| {
                NookError::IndexedDb(format!("Recovery cleanup completion error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!(
                "Recovery cleanup completion store error: {error:?}"
            ))
        })?;
        if let RecoveryCleanupState::Pending(pending) = Self::load_pending(&store).await? {
            if pending != self {
                return Err(NookError::Database(
                    "Recovery cleanup target changed before completion".to_owned(),
                ));
            }
            let key = serde_wasm_bindgen::to_value(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY)
                .map_err(|error| {
                    NookError::IndexedDb(format!("Recovery cleanup delete key error: {error:?}"))
                })?;
            store.delete(key).await.map_err(|error| {
                NookError::IndexedDb(format!("Recovery cleanup delete error: {error:?}"))
            })?;
        }
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| {
                NookError::IndexedDb(format!("Recovery cleanup completion error: {error:?}"))
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use nook_core::AppKey;
    use serde_wasm_bindgen::Serializer;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[test]
    fn cleanup_key_preserves_nullable_target_and_rejects_unknown_schema() -> anyhow::Result<()> {
        let marker = LocalKeyringRecovery {
            retired_app_id: RetiredInstallation::Unattributed,
            has_remaining_local_keyrings: true,
        };
        assert_eq!(
            PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY,
            "pending_local_identity_recovery_cleanup_v1"
        );
        let encoded = String::try_from(&marker)?;
        assert_eq!(
            encoded,
            r#"{"retired_app_id":null,"has_remaining_local_identities":true}"#
        );
        assert_eq!(LocalKeyringRecovery::try_from(encoded.as_str())?, marker);
        for invalid in [
            r#"{"has_remaining_local_identities":true}"#,
            "[null,false]",
            r#"{"version":2,"retired_app_id":null,"has_remaining_local_identities":true}"#,
            r#"{"retired_app_id":null,"has_remaining_local_identities":true,"has_remaining_local_identities":false}"#,
            r#"{"retired_app_id":null,"has_remaining_local_identities":false}{}"#,
        ] {
            assert!(LocalKeyringRecovery::try_from(invalid).is_err());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn completion_preserves_changed_targets_and_clears_only_the_matching_marker()
    -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate()?;
        let recovery = LocalKeyringRecovery {
            retired_app_id: RetiredInstallation::App(app_key.app_id().clone()),
            has_remaining_local_keyrings: true,
        };
        let database = NookDatabase::open_nook_database().await?;
        let transaction = database
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        recovery.write_pending(&store).await?;
        transaction
            .done()
            .await
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let original =
            match NookDatabase::idb_get_string(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY).await? {
                StoredStringRecord::Stored(value) => Ok(value),
                StoredStringRecord::MissingKey => {
                    Err(NookError::Database("Cleanup marker is missing.".to_owned()))
                }
            }?;
        assert!(LocalKeyringRecovery::has_pending().await?);
        for changed in [
            LocalKeyringRecovery {
                retired_app_id: RetiredInstallation::Unattributed,
                ..recovery.clone()
            },
            LocalKeyringRecovery {
                has_remaining_local_keyrings: false,
                ..recovery.clone()
            },
        ] {
            match changed.complete().await {
                Err(NookError::Database(message)) => {
                    assert_eq!(message, "Recovery cleanup target changed before completion");
                }
                Err(error) => return Err(error),
                Ok(()) => {
                    return Err(NookError::Database(
                        "Changed cleanup target was accepted.".to_owned(),
                    ));
                }
            }
            assert_eq!(
                NookDatabase::idb_get_string(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY).await?,
                StoredStringRecord::Stored(original.clone())
            );
        }
        let absent = recovery.clone();
        recovery.complete().await?;
        assert!(!LocalKeyringRecovery::has_pending().await?);
        absent.complete().await?;
        assert!(!LocalKeyringRecovery::has_pending().await?);
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn pending_marker_round_trips_and_rejects_non_text_rows() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let app_key = AppKey::generate()?;
        let recovery = LocalKeyringRecovery {
            retired_app_id: RetiredInstallation::App(app_key.app_id().clone()),
            has_remaining_local_keyrings: false,
        };
        let database = NookDatabase::open_nook_database().await?;
        let transaction = database
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let key = serde_wasm_bindgen::to_value(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let absent = None::<String>;
        let null = absent
            .serialize(&Serializer::json_compatible())
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let undefined = serde_wasm_bindgen::to_value(&absent)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        assert!(null.is_null());
        assert!(undefined.is_undefined());
        for value in [null, undefined] {
            store
                .put(&value, Some(&key))
                .await
                .map_err(|error| NookError::IndexedDb(error.to_string()))?;
            assert!(LocalKeyringRecovery::load_pending(&store).await.is_err());
        }
        recovery.write_pending(&store).await?;
        assert_eq!(
            LocalKeyringRecovery::load_pending(&store).await?,
            RecoveryCleanupState::Pending(recovery)
        );
        transaction
            .done()
            .await
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        NookDatabase::clear_keyring_directory_for_test().await
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn pending_marker_rejects_malformed_json() -> Result<(), NookError> {
        NookDatabase::clear_keyring_directory_for_test().await?;
        let database = NookDatabase::open_nook_database().await?;
        let transaction = database
            .transaction(&["vault"], TransactionMode::ReadWrite)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let key = serde_wasm_bindgen::to_value(PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY)
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let malformed = serde_wasm_bindgen::to_value("{not-json")
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        store
            .put(&malformed, Some(&key))
            .await
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        let Err(error) = LocalKeyringRecovery::load_pending(&store).await else {
            return Err(NookError::IndexedDb(
                "malformed cleanup marker must be rejected".to_owned(),
            ));
        };
        assert!(
            matches!(error, NookError::IndexedDb(ref message) if message.contains("Recovery cleanup decode error")),
            "unexpected error: {error}"
        );
        transaction
            .done()
            .await
            .map_err(|error| NookError::IndexedDb(error.to_string()))?;
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
