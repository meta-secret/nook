//! Vault genesis and empty-session initialization.

use super::{NookVaultManager, VaultNameState};
use crate::KeyringDbGenerateVaultDekForKeyring;
use crate::NookDatabase;
use crate::NookError;
use crate::storage::keyring;
use crate::storage::keyring::StoredKeyring;
use nook_core::{
    GenesisMembersRecordsRequest, Keyring, KeyringVaultGenesisRecordsRequest, VaultMember,
};
use nook_core::{SymmetricKey, VaultMetaState, VaultType};

impl NookVaultManager {
    /// Create vault keys through a first-class Keyring (fail closed without members).
    ///
    /// The keyring owns the DEK envelopes and genesis records the approved recipients.
    pub(in crate::manager) async fn initialize_genesis_vault_with_keyring(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<keyring::PendingSimpleGenesis, NookError> {
        // The vault's own name is set only after it connects.
        let label = match &self.vault.vault_name {
            VaultNameState::Named(name) if !name.trim().is_empty() => name.clone(),
            _ => "Personal".to_owned(),
        };
        let pending = keyring::OrdinarySimpleGenesisRequest {
            app_key: identity,
            label: &label,
        }
        .begin_or_resume()
        .await?;
        self.vault.store_id = pending.store_id.to_string();
        let keys =
            NookDatabase::generate_vault_dek_for_keyring(KeyringDbGenerateVaultDekForKeyring {
                keyring_id: &pending.keyring_id,
                app_key: identity,
                store_id: pending.store_id.clone(),
            })
            .await?;
        let keyring = match NookDatabase::load_keyring(&pending.keyring_id).await? {
            StoredKeyring::Registered(value) => Ok(value),
            StoredKeyring::NotRegistered => {
                Err({ NookError::Database("Pending genesis keyring no longer exists.".to_owned()) })
            }
        }?;
        self.apply_keyring_genesis_vault_keys(&keyring, &keys)?;
        Ok(pending)
    }

    fn apply_keyring_genesis_vault_keys(
        &mut self,
        keyring: &nook_core::Keyring,
        keys: &nook_core::VaultKeys,
    ) -> Result<(), NookError> {
        self.prepare_genesis_vault_keys(keys)?;
        if self.vault.architecture.vault_type == VaultType::Simple {
            for record in
                Keyring::keyring_vault_genesis_records(KeyringVaultGenesisRecordsRequest {
                    keyring,
                    keys,
                    enrolled_at: "genesis",
                })?
            {
                self.vault.meta.apply_record(&record)?;
            }
        }
        Ok(())
    }

    /// Test/helper path that still creates vault keys without Keyring persistence.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in crate::manager) fn initialize_genesis_vault(
        &mut self,
        identity: &nook_core::AppKey,
    ) -> Result<(), NookError> {
        let keys = nook_core::VaultKeys::generate()?;
        self.apply_genesis_vault_keys(identity, &keys)
    }

    pub(in crate::manager) fn apply_genesis_vault_keys(
        &mut self,
        identity: &nook_core::AppKey,
        keys: &nook_core::VaultKeys,
    ) -> Result<(), NookError> {
        self.prepare_genesis_vault_keys(keys)?;
        match self.vault.architecture.vault_type {
            VaultType::Simple => {
                let genesis = identity.auth_record(&keys.secrets_key, &keys.members_key)?;
                self.vault.meta.apply_record(&genesis)?;
            }
            VaultType::Sentinel => {
                // Sentinel genesis keeps vault keys in session memory only. Shares
                // are issued after the required participants are enrolled.
            }
        }
        for member in VaultMember::genesis_members_records(GenesisMembersRecordsRequest {
            identity,
            members_key: &keys.members_key,
            enrolled_at: "genesis",
        })? {
            self.vault.meta.apply_record(&member)?;
        }
        Ok(())
    }

    fn prepare_genesis_vault_keys(&mut self, keys: &nook_core::VaultKeys) -> Result<(), NookError> {
        self.vault.meta = VaultMetaState::default();
        self.apply_vault_keys(keys.secrets_key.as_str(), keys.members_key.as_str())?;
        self.vault.last_synced_content.clear();
        Ok(())
    }

    // Initialize an empty database
    pub async fn initialize_empty(&mut self) -> Result<(), crate::NookRejection> {
        drop(self.status.tx.send("INITIALIZE_START".to_owned()));
        self.vault.meta.secrets.clear();
        if self.needs_genesis_persist()? {
            let identity = self.device_identity()?;
            let secrets_key = SymmetricKey::parse(&self.vault.secrets_key)?;
            let members_key = SymmetricKey::parse(&self.vault.members_key)?;
            match self.vault.architecture.vault_type {
                VaultType::Simple => {
                    let genesis = identity.auth_record(&secrets_key, &members_key)?;
                    self.vault.meta.apply_record(&genesis)?;
                }
                VaultType::Sentinel => {
                    // Sentinel never writes per-device auth envelopes.
                }
            }
            for member in VaultMember::genesis_members_records(GenesisMembersRecordsRequest {
                identity: &identity,
                members_key: &members_key,
                enrolled_at: "genesis",
            })? {
                self.vault.meta.apply_record(&member)?;
            }
        }
        if self.vault.store_id.is_empty() {
            self.vault.store_id = nook_core::StoreId::generate()?.to_string();
        }
        if !self.event_log_has_events().await? {
            self.bootstrap_event_log_genesis().await?;
        }
        self.persist_projection_cache().await?;
        drop(self.status.tx.send("READY".to_owned()));
        Ok(())
    }
}
