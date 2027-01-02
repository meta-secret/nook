//! Reuse a projected session only when its complete validated inputs still match.
//! No announced ID, provider cursor, or persisted heads alone prove this.
use super::{
    Admission, EventId, LocalEventBytes, NookDatabase, NookError, NookVaultManager, StoreId,
    VaultSnapshotLookup,
};
use crate::storage::event_db::{InventoryCoverage, LocalInventory, StoredKeyEpoch};
use crate::storage::indexed_db::StoredStringRecord;
use nook_core::{AppId, LocalEventStore, Sha256Hex, StorageMode};
use std::collections::BTreeMap;

pub(in crate::manager) enum Coverage {
    Manifest,
    Ordinary,
}

#[derive(Default)]
pub(in crate::manager) enum PullCheckpoint {
    #[default]
    Unverified,
    Projected {
        store: StoreId,
        device: AppId,
        bodies: BTreeMap<EventId, Sha256Hex>,
        coverage: Coverage,
        heads: Vec<EventId>,
        epoch: StoredKeyEpoch,
        projection: Sha256Hex,
    },
}

impl NookVaultManager {
    pub(super) fn projected_checkpoint(
        &self,
        local: &LocalEventStore,
        admission: &Admission<'_>,
    ) -> Result<PullCheckpoint, NookError> {
        if !self.vault.crypto.is_unlocked() || self.event_log.heads.is_empty() {
            return Ok(PullCheckpoint::Unverified);
        }
        let Ok(identity) = self.device_identity() else {
            return Ok(PullCheckpoint::Unverified);
        };
        let mut bodies = BTreeMap::new();
        for id in local.event_ids() {
            let LocalEventBytes::Stored(bytes) = local.get_bytes(&id) else {
                return Ok(PullCheckpoint::Unverified);
            };
            bodies.insert(id, Sha256Hex::from_bytes(bytes.as_ref()));
        }
        let coverage = match admission {
            Admission::Manifest(ids) if ids.iter().eq(bodies.keys()) => Coverage::Manifest,
            Admission::Ordinary | Admission::LocalFolder | Admission::Manifest(_) => {
                Coverage::Ordinary
            }
        };
        Ok(PullCheckpoint::Projected {
            coverage,
            store: StoreId::parse(&self.vault.store_id)?,
            device: identity.app_id().clone(),
            bodies,
            heads: self.event_log.heads.clone(),
            epoch: self.event_log.key_epoch.clone(),
            projection: Sha256Hex::from_bytes(self.vault.last_synced_content.as_bytes()),
        })
    }

    pub(super) async fn can_retain_projection(
        &self,
        inventory: &LocalInventory,
    ) -> Result<bool, NookError> {
        let PullCheckpoint::Projected {
            store,
            device,
            bodies,
            coverage,
            heads,
            epoch,
            projection,
        } = &self.event_log.checkpoint
        else {
            return Ok(false);
        };
        if (StorageMode::from(&self.storage) != StorageMode::Local
            && !matches!(coverage, Coverage::Manifest))
            || inventory.coverage != InventoryCoverage::Complete
            || !self.vault.crypto.is_unlocked()
            || store.as_str() != self.vault.store_id
            || self.event_log.heads != *heads
            || inventory.heads != *heads
            || self.event_log.key_epoch != *epoch
            || inventory.bodies != *bodies
            || !inventory.index.iter().eq(bodies.keys())
            || !self
                .device_identity()
                .is_ok_and(|identity| identity.app_id() == device)
            || Sha256Hex::from_bytes(self.vault.last_synced_content.as_bytes()) != *projection
        {
            return Ok(false);
        }
        match (&inventory.epoch, epoch) {
            (StoredStringRecord::MissingKey, StoredKeyEpoch::NotRecorded) => {}
            (StoredStringRecord::Stored(value), StoredKeyEpoch::Recorded(expected))
                if value.trim() == value
                    && EventId::parse(value).is_ok_and(|id| &id == expected) => {}
            _ => return Ok(false),
        }
        if self
            .session_projection_yaml(&self.vault.last_synced_content)?
            .as_str()
            != self.vault.last_synced_content
        {
            return Ok(false);
        }
        Ok(
            matches!(NookDatabase::load_vault_blob(store.as_str()).await?,
            VaultSnapshotLookup::Stored(yaml) if yaml == self.vault.last_synced_content),
        )
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use crate::storage::event_db::VaultEventPersistence;
    use crate::storage::indexed_db::SetLocalVaultLabelRequest;
    use crate::test_fixtures::FixtureFailure;
    use anyhow::Context as _;
    use std::mem;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn pull_proof_requires_the_live_durable_and_projected_session() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager
            .delete_local_browser_data()
            .await
            .map_err(FixtureFailure::from)
            .context("clean fixture")?;
        manager
            .protect_passkey_fixture()
            .await
            .map_err(FixtureFailure::from)
            .context("protect fixture")?;
        manager.initialize_genesis_vault(&manager.device_identity()?)?;
        manager.vault.store_id = StoreId::generate()?.to_string();
        manager.bootstrap_event_log_genesis().await?;
        manager
            .set_vault_name("  Named test vault  ")
            .await
            .map_err(FixtureFailure::from)
            .context("name fixture")?;
        manager
            .persist_merged_remote_events(&[], Admission::Ordinary, super::super::PullPurpose::Sync)
            .await?;
        let mut inventory = VaultEventPersistence::from(manager.vault.store_id.as_str())
            .inventory()
            .await?;
        assert!(manager.can_retain_projection(&inventory).await?);
        assert!(
            NookDatabase::list_vault_registry_entries()
                .await?
                .iter()
                .any(|entry| entry.store_id == manager.vault.store_id
                    && entry.label == "Named test vault")
        );
        NookDatabase::set_local_vault_label(SetLocalVaultLabelRequest {
            store_id: &manager.vault.store_id,
            label: "External rename",
        })
        .await?;
        assert!(!manager.can_retain_projection(&inventory).await?);
        manager.persist_projection_cache().await?;
        assert!(manager.can_retain_projection(&inventory).await?);
        let heads = mem::take(&mut inventory.heads);
        assert!(!manager.can_retain_projection(&inventory).await?);
        inventory.heads = heads;
        let epoch = mem::replace(&mut inventory.epoch, StoredStringRecord::MissingKey);
        assert!(!manager.can_retain_projection(&inventory).await?);
        let StoredStringRecord::Stored(value) = &epoch else {
            anyhow::bail!("expected a durable epoch");
        };
        inventory.epoch = StoredStringRecord::Stored(format!(" {value}"));
        assert!(!manager.can_retain_projection(&inventory).await?);
        inventory.epoch = epoch;
        assert!(manager.can_retain_projection(&inventory).await?);
        let saved = mem::take(&mut manager.vault.meta);
        assert!(!manager.can_retain_projection(&inventory).await?);
        manager.vault.meta = saved;
        let id = inventory
            .bodies
            .keys()
            .next()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("missing genesis"))?;
        inventory
            .bodies
            .insert(id, Sha256Hex::from_bytes(b"different body"));
        assert!(!manager.can_retain_projection(&inventory).await?);
        manager.clear_vault_keys();
        assert!(matches!(
            manager.event_log.checkpoint,
            PullCheckpoint::Unverified
        ));
        manager
            .delete_local_browser_data()
            .await
            .map_err(FixtureFailure::from)
            .context("clear fixture")?;
        Ok(())
    }
}
