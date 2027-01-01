//! Session-independent local materialized projection helpers.

use crate::NookDatabase;
use crate::TypedOutput;
use crate::VaultSnapshotLookup;
use nook_core::{VaultContentHash, VaultSyncSnapshot};

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn read_local_vault_yaml() -> Result<String, crate::NookRejection> {
    Ok(
        match NookDatabase::load_from_indexed_db()
            .await?
        {
            VaultSnapshotLookup::Stored(content) => content,
            VaultSnapshotLookup::NotStored => String::new(),
        },
    )
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub async fn write_local_vault_yaml(content: String) -> Result<(), crate::NookRejection> {
    NookDatabase::save_to_indexed_db(&content)
        .await
        .map_err(Into::into)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn vault_content_hash(
    content: String,
) -> Result<tsify::Ts<VaultContentHash>, crate::NookRejection> {
    Ok(VaultSyncSnapshot::try_from(content)?
        .content_hash()
        .encode()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare_vault_sync;
    use nook_core::{StoredCheckpointText, VaultSyncAction};
    use wasm_bindgen_test::wasm_bindgen_test;

    struct SyncFixture;

    impl SyncFixture {
        const PROJECTION: &'static str =
            include_str!("../../nook-core/fixtures/nook-projection.example.yaml");
    }

    #[wasm_bindgen_test]
    fn published_hash_is_the_stored_checkpoint_for_an_assigned_vault()
    -> Result<(), crate::NookRejection> {
        let published = vault_content_hash(SyncFixture::PROJECTION.to_owned())?;
        let checkpoint: StoredCheckpointText = serde_wasm_bindgen::from_value(published.into())?;
        let admitted = VaultSyncSnapshot::try_from(SyncFixture::PROJECTION.to_owned())?;
        assert_eq!(
            checkpoint,
            StoredCheckpointText::from(admitted.content_hash())
        );
        assert_ne!(
            checkpoint,
            StoredCheckpointText::from(VaultSyncSnapshot::Empty.content_hash())
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn published_actions_keep_their_provider_labels() -> Result<(), crate::NookRejection> {
        let unchanged = compare_vault_sync(
            SyncFixture::PROJECTION.to_owned(),
            SyncFixture::PROJECTION.to_owned(),
        )?;
        let push = compare_vault_sync(SyncFixture::PROJECTION.to_owned(), String::new())?;
        let adopt = compare_vault_sync(String::new(), SyncFixture::PROJECTION.to_owned())?;
        let conflict = VaultSyncAction::Conflict.encode()?;
        for (published, label) in [
            (unchanged, "unchanged"),
            (push, "push_local"),
            (adopt, "adopt_remote"),
            (conflict, "conflict"),
        ] {
            assert!(js_sys::Object::is(&published.into(), &label.into()));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn vault_content_hash_admits_absence_and_rejects_malformed_content()
    -> Result<(), crate::NookRejection> {
        use nook_core::{NookFailure, VaultFailure, VaultFormatErrorKind};
        vault_content_hash(String::new())?;
        let Err(rejection) = vault_content_hash("not yaml".to_owned()) else {
            return Err(crate::NookError::invariant("invalid vault accepted").into());
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Vault(VaultFailure::VaultFormat(
                VaultFormatErrorKind::YamlMissingSections
            ))
        );
        Ok(())
    }
}
