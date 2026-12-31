//! Keyring-level membership: revocation, renaming, and mounts.

use crate::{TypedInput, TypedOutput};
use nook_core::{
    AppId, AppKey, AuthProvidersSnapshot, DeviceSigningPublicKey, KeyringControlOperation,
    KeyringControlState, KeyringMemberKeys, KeyringMountCapability, KeyringVaultDekLookup,
    MemberLabel, MemberLabelState, ProviderRows, StorageProvider, VaultKeys,
};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::{NookDatabase, NookError};

/// The unlocked app and the specific signer it will publish in this keyring.
pub(super) struct MemberKeyPublication<'a> {
    pub(super) app_key: &'a AppKey,
    pub(super) signing_public_key: DeviceSigningPublicKey,
}

impl MemberKeyPublication<'_> {
    pub(super) async fn load(self) -> Result<KeyringMemberKeys, NookError> {
        let Self {
            app_key,
            signing_public_key,
        } = self;
        let directory = NookDatabase::load_keyring_directory().await?;
        let label = directory
            .keyrings()
            .iter()
            .flat_map(|keyring| keyring.members.iter())
            .find(|member| &member.app_id == app_key.app_id())
            .map(|member| match &member.label {
                MemberLabelState::Named(label) => label.clone(),
                MemberLabelState::Unnamed => String::new(),
            })
            .ok_or(nook_core::MultiDeviceError::KeyringEnrollmentRequired)?;
        Ok(KeyringMemberKeys {
            app_id: app_key.app_id().clone(),
            encryption_public_key: app_key.public_key(),
            signing_public_key,
            label: MemberLabel::from_trusted(label),
        })
    }
}

impl NookVaultManager {
    /// Open every owned vault's current DEK through this member's own
    /// keyring envelope.
    pub(super) fn opened_keyring_vault_keys(
        &self,
        state: &KeyringControlState,
    ) -> Result<Vec<(nook_core::StoreId, nook_core::EventId, VaultKeys)>, NookError> {
        let app_key = self.unlocked_app_key()?;
        state
            .vaults
            .iter()
            .map(|vault| match vault.current_dek_for(app_key.app_id()) {
                KeyringVaultDekLookup::Granted(dek) => Ok((
                    vault.store_id.clone(),
                    vault.current_key_epoch.clone(),
                    VaultKeys {
                        secrets_key: app_key.decrypt_envelope(&dek.secrets_key_ciphertext)?,
                        members_key: app_key.decrypt_envelope(&dek.members_key_ciphertext)?,
                    },
                )),
                KeyringVaultDekLookup::NotGranted => Err(NookError::Precondition(
                    nook_core::EnginePrecondition::VaultKeyNotGranted,
                )),
            })
            .collect()
    }

    pub(super) async fn current_keyring_state(&self) -> Result<KeyringControlState, NookError> {
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        if log.is_empty() {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::KeyringLogMissing,
            ));
        }
        KeyringControlState::project(&log).map_err(Into::into)
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Revoke an app key from the keyring. The open vault rotates now; every
    /// other owned vault rotates before its next write.
    #[wasm_bindgen]
    pub async fn revoke_keyring_member(
        &mut self,
        app_id: String,
    ) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let revocation = self
            .current_keyring_state()
            .await?
            .revocation_operation(&app_id)?;
        self.append_keyring_operations(vec![revocation]).await?;
        if !self.vault.store_id.trim().is_empty() && self.vault.crypto.is_unlocked() {
            self.reconcile_open_vault_with_keyring_log().await?;
        }
        Ok(())
    }

    #[wasm_bindgen]
    pub async fn rename_keyring_member(
        &mut self,
        app_id: String,
        label: String,
    ) -> Result<(), crate::NookRejection> {
        let app_id = AppId::parse(&app_id)?;
        let state = self.current_keyring_state().await?;
        if state.member(&app_id).is_none() {
            return Err(
                NookError::Precondition(nook_core::EnginePrecondition::NotKeyringMember).into(),
            );
        }
        self.append_keyring_operations(vec![KeyringControlOperation::MemberRenamed {
            app_id,
            label: MemberLabel::from_trusted(label.trim().to_owned()),
        }])
        .await?;
        Ok(())
    }

    /// Record credential-free mount targets for remote provider rows the
    /// keyring log does not list yet.
    #[wasm_bindgen]
    pub async fn record_keyring_provider_mounts(
        &mut self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
    ) -> Result<bool, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let state = self.current_keyring_state().await?;
        let mounts = ProviderRows {
            providers: &providers,
        }
        .unrecorded_mounts(&state.mounts)?;
        if mounts.is_empty() {
            return Ok(false);
        }
        self.append_keyring_operations(
            mounts
                .into_iter()
                .map(|mount| KeyringControlOperation::ProviderMounted { mount })
                .collect(),
        )
        .await?;
        Ok(true)
    }

    /// Remove the mount record whose target matches a removed provider row.
    #[wasm_bindgen]
    pub async fn remove_keyring_provider_mount(
        &mut self,
        provider: &tsify::Ts<StorageProvider>,
    ) -> Result<bool, crate::NookRejection> {
        let provider = provider.decode()?;
        let KeyringMountCapability::Mountable(target) = provider.keyring_mount_capability() else {
            return Ok(false);
        };
        let state = self.current_keyring_state().await?;
        let removals = state
            .mounts
            .iter()
            .filter(|mount| mount.target == target)
            .map(|mount| KeyringControlOperation::ProviderUnmounted {
                mount_id: mount.mount_id.clone(),
            })
            .collect::<Vec<_>>();
        if removals.is_empty() {
            return Ok(false);
        }
        self.append_keyring_operations(removals).await?;
        Ok(true)
    }

    /// Remote provider rows that carry this keyring's control log.
    #[wasm_bindgen]
    pub async fn keyring_replication_providers(
        &self,
        snapshot: &tsify::Ts<AuthProvidersSnapshot>,
    ) -> Result<tsify::Ts<AuthProvidersSnapshot>, crate::NookRejection> {
        let providers = snapshot.decode()?.providers;
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let rows = AuthProvidersSnapshot {
            providers: ProviderRows {
                providers: &providers,
            }
            .keyring_replication(&keyring_id)
            .into_iter()
            .map(|target| target.provider)
            .collect(),
            active_vault_store_id: nook_core::ActiveVaultScope::Unselected,
        };
        Ok(rows.encode()?)
    }
}
