//! Bridge the vault-backed app inventory into the existing dashboard contract.

use super::{CurrentAppId, LocalAppProtection, NookKeyringMemberSnapshot, NookKeyringSnapshot};
use crate::NookDatabase;
use crate::NookError;
use crate::types::TypedBoundaryError;
use nook_core::{Keyring, KeyringAppInventory, KeyringVaultAppInventoryRequest};

pub(super) struct BrowserKeyringVaultAppInventory<'a> {
    pub(super) keyring: &'a Keyring,
    pub(super) current_app: &'a CurrentAppId,
    pub(super) local_protections: &'a [LocalAppProtection<'a>],
}

impl NookKeyringSnapshot {
    #[must_use = "Use the snapshot containing the locally recorded vault apps"]
    pub(super) async fn with_vault_app_inventory(
        mut self,
        request: BrowserKeyringVaultAppInventory<'_>,
    ) -> Result<Self, NookError> {
        let mut inventory = KeyringAppInventory::new(request.keyring);
        for vault in &request.keyring.vault_deks {
            let store =
                NookDatabase::load_local_event_store_strict(vault.store_id.as_str()).await?;
            let graph = store
                .load_graph(vault.store_id.as_str())
                .map_err(NookError::from)?;
            inventory = inventory
                .include_vault(&KeyringVaultAppInventoryRequest {
                    store_id: &vault.store_id,
                    graph: &graph,
                })
                .map_err(NookError::from)?;
        }
        self.members = inventory
            .into_members()
            .iter()
            .map(|member| {
                NookKeyringMemberSnapshot::from_member(
                    member,
                    request.current_app,
                    request.local_protections,
                )
            })
            .collect();
        self.app_key_count =
            u32::try_from(self.members.len()).map_err(|_| TypedBoundaryError::Output)?;
        Ok(self)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub mod tests {
    use super::*;
    use crate::TypedOutput;
    use crate::keyring::NookKeyringMemberLabelKind;
    use crate::manager::NookVaultManager;
    use nook_core::{AppKey, DeviceAccessKeyringState, DeviceAccessProtectionKind};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn local_vault_roster_is_visible_without_sync_after_lock_and_reload() -> anyhow::Result<()>
    {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("clear data: {error:?}"))?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|error| anyhow::anyhow!("protect browser: {error:?}"))?;
        manager
            .connect_fresh(&nook_core::StorageConnection::Local.encode()?)
            .await
            .map_err(|error| anyhow::anyhow!("create vault: {error:?}"))?;
        let extension = AppKey::generate()?;
        let signing_key = manager
            .device_signing_public_key_js()
            .await
            .map_err(|error| anyhow::anyhow!("read signing key: {error:?}"))?;
        manager
            .approve_extension_device(
                extension.app_id().to_string(),
                String::from(extension.public_key()),
                signing_key,
                "Nook Extension".to_owned(),
            )
            .await
            .map_err(|error| anyhow::anyhow!("approve extension: {error:?}"))?;
        let before = NookDatabase::load_keyring_directory().await?;
        manager.lock_device_identity();
        let reloaded = NookVaultManager::new();
        let request = reloaded
            .keyring_directory_snapshot_request()
            .map_err(|error| anyhow::anyhow!("request inventory: {error:?}"))?;
        let snapshot = request
            .resolve()
            .await
            .map_err(|error| anyhow::anyhow!("read inventory: {error:?}"))?;
        assert_eq!(snapshot.length(), 1);
        assert_eq!(
            snapshot.device_access().keyring_state(),
            DeviceAccessKeyringState::Locked
        );
        let keyring = snapshot
            .keyring(0)
            .map_err(|error| anyhow::anyhow!("read keyring: {error:?}"))?;
        assert_eq!(keyring.app_key_count(), 2);
        assert_eq!(keyring.members().len(), 2);
        assert_eq!(keyring.vault_count(), 1);
        let observed_extension = keyring
            .members()
            .into_iter()
            .find(|member| member.app_id() == extension.app_id().as_str())
            .ok_or_else(|| anyhow::anyhow!("extension missing from inventory"))?;
        assert_eq!(
            observed_extension.label_kind(),
            NookKeyringMemberLabelKind::Known
        );
        assert_eq!(
            observed_extension
                .label()
                .map_err(|error| anyhow::anyhow!("read extension label: {error:?}"))?,
            "Nook Extension"
        );
        assert_eq!(
            observed_extension.local_protection(),
            DeviceAccessProtectionKind::Missing
        );
        assert!(!observed_extension.current_browser());
        assert_eq!(NookDatabase::load_keyring_directory().await?, before);
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("clear data: {error:?}"))?;
        Ok(())
    }
}
