//! Recovery directory evidence and fail-closed full-reset selection.
use super::{RecoveryPlanning, keyring};
use crate::storage::keyring::{KeyringOperationError, KeyringStoreError};
use crate::{NookDatabase, NookError};
use nook_core::KeyringDirectory;
pub(super) enum RecoveryDirectory {
    Readable(KeyringDirectory),
    FullReset(KeyringDirectory),
}
impl RecoveryPlanning<'_> {
    pub(super) async fn directory(&self) -> Result<RecoveryDirectory, NookError> {
        let store = self.store;
        let directory_key = serde_wasm_bindgen::to_value(keyring::KEYRING_DIRECTORY_KEY)
            .map_err(|error| KeyringStoreError::ResetKey(error.into()))?;
        // Recovery needs independent key-store evidence when the directory is
        // missing or malformed. An I/O failure is never evidence of corruption.
        let mut recovery = match store
            .get(directory_key)
            .await
            .map_err(|error| KeyringStoreError::ResetRead(error.into()))?
            .and_then(|value| value.as_string())
        {
            Some(raw) => match NookDatabase::decode_directory_value(&raw) {
                Ok(directory) => RecoveryDirectory::Readable(directory),
                Err(
                    NookError::KeyringOperation(KeyringOperationError::DirectoryDecode(_))
                    | NookError::MultiDevice(_),
                ) => RecoveryDirectory::FullReset(KeyringDirectory::empty()),
                Err(error) => return Err(error),
            },
            None => RecoveryDirectory::FullReset(KeyringDirectory::empty()),
        };
        // The committed reset replaces a malformed retirement ledger with
        // validated evidence. A failed read must leave that ledger intact.
        let retired = match NookDatabase::load_retired_app_ids(store).await {
            Ok(retired) => retired,
            Err(NookError::KeyringOperation(
                KeyringOperationError::RetiredDecode(_)
                | KeyringOperationError::Store(KeyringStoreError::RetiredValue(_)),
            )) => return Ok(recovery),
            Err(error) => return Err(error),
        };
        for app_id in retired {
            recovery = match recovery {
                RecoveryDirectory::Readable(directory) => {
                    RecoveryDirectory::Readable(directory.retire_app_id(app_id))
                }
                RecoveryDirectory::FullReset(directory) => {
                    RecoveryDirectory::FullReset(directory.retire_app_id(app_id))
                }
            };
        }
        Ok(recovery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::keyring::RecoveryTarget;
    use crate::storage::keyring::{KEYRING_DIRECTORY_KEY, recovery::LocalKeyringRecoveryRequest};
    use crate::{IdbPutStringRequest, KeyringDbSaveNewProtectedLocalKeyring};
    use nook_core::AppKey;
    use wasm_bindgen_test::wasm_bindgen_test;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    #[wasm_bindgen_test]
    async fn corrupt_directory_with_valid_key_store_uses_safe_full_reset() -> Result<(), NookError>
    {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate();
        let second_key = AppKey::generate();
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
            key: KEYRING_DIRECTORY_KEY,
            value: "{future-or-corrupt",
        })
        .await?;

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(first_key.app_id().clone()),
        }
        .execute()
        .await?;

        assert!(!recovery.has_remaining_local_keyrings);
        assert!(
            NookDatabase::load_local_key_store()
                .await?
                .entries()
                .is_empty()
        );
        let directory = NookDatabase::load_keyring_directory().await?;
        assert!(directory.keyrings().is_empty());
        assert!(directory.retired_app_ids().contains(first_key.app_id()));
        assert!(directory.retired_app_ids().contains(second_key.app_id()));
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
    async fn missing_directory_with_valid_key_store_uses_safe_full_reset() -> Result<(), NookError>
    {
        NookDatabase::clear_keyring_directory_for_test().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        let first_key = AppKey::generate();
        let second_key = AppKey::generate();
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
        NookDatabase::idb_delete_key(KEYRING_DIRECTORY_KEY).await?;

        let recovery = LocalKeyringRecoveryRequest {
            target: RecoveryTarget::App(first_key.app_id().clone()),
        }
        .execute()
        .await?;

        assert!(!recovery.has_remaining_local_keyrings);
        assert!(
            NookDatabase::load_local_key_store()
                .await?
                .entries()
                .is_empty()
        );
        let directory = NookDatabase::load_keyring_directory().await?;
        assert!(directory.keyrings().is_empty());
        assert!(directory.retired_app_ids().contains(first_key.app_id()));
        assert!(directory.retired_app_ids().contains(second_key.app_id()));
        recovery.complete().await?;
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
