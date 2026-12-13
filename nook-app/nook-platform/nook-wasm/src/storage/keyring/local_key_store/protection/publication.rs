//! Commit prepared keyring and signing material in transaction order.
use super::{
    KeyringDbWriteKeyringDirectory, LocalKeyStoreDbWrite, NookDatabase, NookError,
    PreparedProtectedKeyring, ProtectedLocalKeyringSave,
};
#[cfg(test)]
use crate::storage::keyring::StoredKeyringProtection;

impl PreparedProtectedKeyring<'_> {
    pub(super) async fn persist(self) -> Result<ProtectedLocalKeyringSave, NookError> {
        NookDatabase::write_local_key_store(LocalKeyStoreDbWrite {
            store: self.store,
            key_store: self.key_store,
        })
        .await?;
        NookDatabase::write_keyring_directory(KeyringDbWriteKeyringDirectory {
            store: self.store,
            directory: &self.directory,
        })
        .await?;
        let keyring = self
            .directory
            .keyrings()
            .iter()
            .find(|keyring| keyring.keyring_id == self.keyring_id)
            .cloned()
            .ok_or_else(|| NookError::Database("Protected keyring disappeared".to_owned()))?;
        Ok(ProtectedLocalKeyringSave {
            keyring,
            signing_public_key: self.signing.public_key().clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyringDbSaveNewProtectedLocalKeyring;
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
    async fn distinct_protected_keyrings_can_be_selected_independently() -> Result<(), NookError> {
        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await?;
        let first_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
        let second_key =
            AppKey::generate().map_err(|error| NookError::Database(error.to_string()))?;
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

        assert_ne!(first.keyring.keyring_id, second.keyring.keyring_id);
        assert_ne!(first_key.app_id(), second_key.app_id());
        let key_store = NookDatabase::load_local_key_store().await?;
        assert_eq!(key_store.entries().len(), 2);
        let first_signing_public_key = key_store
            .entry(&first.keyring.keyring_id)
            .require_protected()
            .map_err(NookDatabase::map_domain_error)?
            .signing_public_key(&first_key)
            .map_err(|error| NookError::Database(error.to_string()))?;
        let second_signing_public_key = key_store
            .entry(&second.keyring.keyring_id)
            .require_protected()
            .map_err(NookDatabase::map_domain_error)?
            .signing_public_key(&second_key)
            .map_err(|error| NookError::Database(error.to_string()))?;
        assert_ne!(first_signing_public_key, second_signing_public_key);
        NookDatabase::select_local_keyring(first.keyring.keyring_id.clone()).await?;
        let selected = match NookDatabase::load_selected_entry().await? {
            StoredKeyringProtection::Protected(value) => Ok(value),
            StoredKeyringProtection::Unprotected => Err(NookError::Database(
                "Selected keyring entry is missing".to_owned(),
            )),
        }?;
        assert_eq!(selected.app_id(), first_key.app_id());
        assert_eq!(
            selected
                .signing_public_key(&first_key)
                .map_err(|error| NookError::Database(error.to_string()))?,
            first.signing_public_key
        );

        NookDatabase::clear_local_key_store_for_test().await?;
        NookDatabase::clear_keyring_directory_for_test().await
    }
}
