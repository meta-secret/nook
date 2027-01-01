//! Record Devices & access metadata only after the owning operation succeeds.

use super::NookVaultManager;
use crate::NookError;
use crate::storage::device_access;
use nook_core::{AppKey, SecretPage, SecretTypeFilter, StoreId};

pub(super) enum AccessProjection<'a> {
    Connect(&'a AppKey),
    SentinelUnlock(&'a AppKey),
}

/// Only a completed query, epoch check or projection write can issue this
/// permission. Keep the session borrowed until the update has finished.
pub(super) struct VerifiedVaultAccess<'a> {
    manager: &'a NookVaultManager,
    flow: AccessProjection<'a>,
}

pub(super) struct OpenKeyringPage<'a> {
    pub(super) identity: &'a AppKey,
    pub(super) limit: u32,
}

impl NookVaultManager {
    pub(super) async fn open_keyring_page(
        &self,
        request: OpenKeyringPage<'_>,
    ) -> Result<SecretPage, NookError> {
        let page = self.query_secret_page("", SecretTypeFilter::All, 0, request.limit)?;
        VerifiedVaultAccess {
            manager: self,
            flow: AccessProjection::Connect(request.identity),
        }
        .record()
        .await;
        Ok(page)
    }

    pub(super) async fn resume_connected_access(
        &mut self,
        identity: &AppKey,
    ) -> Result<(), NookError> {
        self.resume_pending_security_epoch_rotation(identity)
            .await?;
        VerifiedVaultAccess {
            manager: self,
            flow: AccessProjection::Connect(identity),
        }
        .record()
        .await;
        Ok(())
    }

    pub(super) async fn persist_opened_access<'a>(
        &'a mut self,
        flow: AccessProjection<'a>,
    ) -> Result<VerifiedVaultAccess<'a>, NookError> {
        self.persist_projection_cache().await?;
        Ok(VerifiedVaultAccess {
            manager: self,
            flow,
        })
    }
}

impl VerifiedVaultAccess<'_> {
    pub(super) async fn record(self) {
        let identity = match self.flow {
            AccessProjection::Connect(identity) => {
                tracing::debug!(flow = "Connect", "verified vault access completed");
                identity
            }
            AccessProjection::SentinelUnlock(identity) => {
                tracing::debug!(flow = "SentinelUnlock", "verified vault access completed");
                identity
            }
        };
        let Ok(store_id) = StoreId::parse(&self.manager.vault.store_id) else {
            return;
        };
        // The dashboard is descriptive. A storage failure cannot invalidate
        // an unlock or enrollment that already succeeded.
        drop(
            device_access::VerifiedVaultAccessUpdate {
                device_id: identity.app_id(),
                store_id: &store_id,
            }
            .apply()
            .await,
        );
    }
}

#[cfg(test)]
impl AsRef<NookVaultManager> for VerifiedVaultAccess<'_> {
    fn as_ref(&self) -> &NookVaultManager {
        self.manager
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::device_access::DeviceAccessProfileKey;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn requested_flows_record_only_after_the_final_fallible_step() -> Result<(), NookError> {
        let identity = AppKey::generate()?;
        let request = || OpenKeyringPage {
            identity: &identity,
            limit: 10,
        };
        let mut manager = NookVaultManager::new();
        manager.vault.store_id = "store_testtoken11".to_owned();
        DeviceAccessProfileKey::clear_companion().await?;
        assert!(matches!(
            manager.open_keyring_page(request()).await,
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked
            ))
        ));
        assert!(
            DeviceAccessProfileKey::companion()
                .load()
                .await?
                .verified_vaults
                .is_empty()
        );

        manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
        let page = manager.open_keyring_page(request()).await?;
        assert!(page.records.is_empty());
        let profile = DeviceAccessProfileKey::companion().load().await?;
        let [verified] = profile.verified_vaults.as_slice() else {
            return Err(NookError::invariant("Expected one verified vault."));
        };
        assert_eq!(&verified.device_id, identity.app_id());
        assert_eq!(verified.store_id, StoreId::parse(&manager.vault.store_id)?);
        DeviceAccessProfileKey::clear_companion().await?;
        Ok(())
    }
}
