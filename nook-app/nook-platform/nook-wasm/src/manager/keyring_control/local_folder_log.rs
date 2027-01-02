//! A local folder carries the keyring's control log beside the vaults it
//! files, as a sync provider does. Prepared storage reaches only network
//! providers, so a local-folder mount is unioned through its own handle.

use crate::TypedOutput;
use nook_core::{EventId, KeyringControlState, LocalEventWrite, PlacedNamespace};
use wasm_bindgen::prelude::wasm_bindgen;

use super::NookKeyringLogSyncOutcome;
use crate::manager::NookVaultManager;
use crate::storage::keyring_log::KeyringLogWrite;
use crate::storage::local_folder::{LocalFolderEventWrite, LocalFolderHandles};
use crate::{NookDatabase, NookError};

#[wasm_bindgen]
impl NookVaultManager {
    /// Union the current keyring's control log with a local-folder mount:
    /// events the folder holds are verified and kept here, and events only
    /// this browser holds are written to the folder.
    #[wasm_bindgen]
    pub async fn sync_keyring_log_with_local_folder(
        &mut self,
        handle_id: String,
    ) -> Result<tsify::Ts<NookKeyringLogSyncOutcome>, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let folder = LocalFolderHandles::current()
            .open_folder(&handle_id)
            .await?;
        let placed = PlacedNamespace::from(keyring_id.clone());
        let mut log = NookDatabase::load_keyring_log(&keyring_id).await?;
        let mut in_folder = Vec::new();
        let mut pulled = Vec::new();
        for file in folder.read_events(&placed).await? {
            let LocalEventWrite { event_id, bytes } = LocalEventWrite {
                event_id: EventId::parse(&file.event_id)?,
                bytes: file.content.into_bytes().into(),
            }
            .normalize_provider_copy(placed.location())?;
            let event = nook_core::KeyringEvent::parse_storage_bytes(&bytes)?;
            in_folder.push(event_id.clone());
            if log.contains(&event_id) {
                continue;
            }
            log = log.insert(event).map_err(|rejection| rejection.cause)?.log;
            pulled.push((event_id, bytes));
        }
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id: &keyring_id,
            events: &pulled,
        })
        .await?;
        let mut writes = Vec::new();
        for (event_id, bytes) in log.storage_bytes()? {
            if in_folder.contains(&event_id) {
                continue;
            }
            writes.push(LocalFolderEventWrite {
                event_id: event_id.as_str().to_owned(),
                content: String::from_utf8(Vec::from(bytes)).map_err(|error| {
                    crate::manager::ManagerError::EventDocument(error.utf8_error())
                })?,
            });
        }
        if !writes.is_empty() {
            folder.write_events(&placed, &writes).await?;
        }
        if !log.is_empty() {
            let state = KeyringControlState::project(&log)?;
            Self::apply_keyring_state_locally(&app_key, &state).await?;
        }
        let outcome = NookKeyringLogSyncOutcome {
            pulled_new_events: !pulled.is_empty(),
            pushed_new_events: !writes.is_empty(),
        };
        Ok(outcome.encode()?)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::TypedInput;
    use crate::test_fixtures::WasmFixture;
    use nook_core::KeyringId;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    async fn sync(
        manager: &mut NookVaultManager,
        handle_id: &str,
    ) -> anyhow::Result<NookKeyringLogSyncOutcome> {
        let outcome = WasmFixture::js(
            manager
                .sync_keyring_log_with_local_folder(handle_id.to_owned())
                .await,
        )?;
        Ok(outcome.decode()?)
    }

    #[wasm_bindgen_test]
    async fn the_keyring_log_reaches_a_local_folder_mount_once() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let handle_id = format!("keyring-log-{}", KeyringId::generate()?.as_str());
        LocalFolderHandles::current()
            .register_private_folder(&handle_id)
            .await?;

        let first = sync(&mut manager, &handle_id).await?;
        assert!(first.pushed_new_events);
        assert!(!first.pulled_new_events);
        let keyring_id = NookVaultManager::current_keyring_id(&manager.unlocked_app_key()?).await?;
        let in_folder = LocalFolderHandles::current()
            .open_folder(&handle_id)
            .await?
            .read_events(&PlacedNamespace::from(keyring_id.clone()))
            .await?;
        assert_eq!(
            in_folder.len(),
            NookDatabase::load_keyring_log(&keyring_id)
                .await?
                .storage_bytes()?
                .len()
        );

        // The folder and this browser hold the same log now.
        let second = sync(&mut manager, &handle_id).await?;
        assert!(!second.pushed_new_events);
        assert!(!second.pulled_new_events);
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
