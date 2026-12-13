//! An installation's membership across keyrings, as the browser extension
//! keeps it: which vaults of its keyring it still has to pair, and which
//! app key connects it to one more keyring.

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppKeyMembership, AuthProvidersSnapshot, KeyringConnectionKey, KeyringConnectionKeyRequest,
    KeyringVaultPairingPlan, KeyringVaultPairingRequest, LocalKeyringLog,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::{NookDatabase, NookError};

/// Store ids of the vaults this installation already holds pairing grants for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookPairedVaults {
    pub store_ids: Vec<String>,
}

/// How connecting one more keyring starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum NookKeyringConnectionStart {
    /// The unlocked app key joins the next keyring itself.
    CurrentKey,
    /// The unlocked app key belongs to a replicated keyring: a new local keyring is
    /// staged, and protecting it creates the app key that joins.
    NewKeyStaged,
}

impl NookVaultManager {
    async fn connection_key(&self) -> Result<KeyringConnectionKey, NookError> {
        let app_key = self.unlocked_app_key()?;
        let directory = NookDatabase::load_keyring_directory().await?;
        let local_log = match directory
            .keyring_for_app_key(&app_key)
            .map_err(NookDatabase::map_domain_error)?
        {
            AppKeyMembership::Unenrolled => LocalKeyringLog::Empty,
            AppKeyMembership::Enrolled(_) => Self::local_keyring_log(&app_key).await?,
        };
        directory
            .connection_key(&KeyringConnectionKeyRequest {
                app_key: &app_key,
                local_log,
            })
            .map_err(NookDatabase::map_domain_error)
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// The vaults of the current keyring this installation still has to
    /// pair, from the keyring log it holds now. Sync the log first.
    #[wasm_bindgen]
    pub async fn keyring_vault_pairing_plan(
        &self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
        paired: &tsify::Ts<NookPairedVaults>,
    ) -> Result<tsify::Ts<KeyringVaultPairingPlan>, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let paired = paired.decode()?;
        let keyring = self.current_keyring_snapshot(&providers).await?;
        let plan = KeyringVaultPairingRequest {
            snapshot: &keyring,
            paired_store_ids: &paired.store_ids,
        }
        .plan();
        Ok(plan.encode()?)
    }

    /// Start connecting one more keyring. While the unlocked app key is
    /// in no replicated keyring it joins itself; once it is, the next
    /// keyring gets its own app key, as on the web app, so a new local
    /// keyring named `label` is staged for its protection ceremony.
    #[wasm_bindgen]
    pub async fn begin_keyring_connection(
        &mut self,
        label: &str,
    ) -> Result<tsify::Ts<NookKeyringConnectionStart>, crate::NookRejection> {
        let start = match self.connection_key().await? {
            KeyringConnectionKey::CurrentAppKey => NookKeyringConnectionStart::CurrentKey,
            KeyringConnectionKey::NewAppKey => {
                self.stage_local_keyring_creation(label).await?;
                NookKeyringConnectionStart::NewKeyStaged
            }
        };
        Ok(start.encode()?)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    async fn begin(
        manager: &mut NookVaultManager,
        label: &str,
    ) -> anyhow::Result<NookKeyringConnectionStart> {
        Ok(manager
            .begin_keyring_connection(label)
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .decode()?)
    }

    #[wasm_bindgen_test]
    async fn a_fresh_key_connects_itself_and_a_key_in_use_stages_another() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;

        // Nothing ties the key to a keyring yet: it connects the first one.
        assert_eq!(
            begin(&mut manager, "Personal").await?,
            NookKeyringConnectionStart::CurrentKey
        );
        // Its keyring has a log now, so the next keyring gets its own key.
        manager
            .ensure_keyring_control_log()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(
            begin(&mut manager, "Work").await?,
            NookKeyringConnectionStart::NewKeyStaged
        );
        manager
            .delete_local_browser_data()
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        Ok(())
    }
}
