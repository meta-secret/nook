//! Reopening a committed vault never falls through to key generation.
use super::{
    Keyring, KeyringMemberKeyBinding, KeyringRejection, KeyringVaultAppEnvelopes,
    KeyringVaultBinding, KeyringVaultDek, KeyringVaultDekEpoch, KeyringVaultKeyOpening,
    KeyringVaultKeys,
};
use crate::{MultiDeviceError, MultiDeviceResult, StoreId, VaultKeys};

enum AuthorizedVault {
    Opened(VaultKeys),
    Unbound(StoreId),
}

/// Only a nonempty keyring without an existing grant reaches creation.
/// The same member snapshot seals both keys and receives the new entry.
struct VacantVault {
    keyring: Keyring,
    store_id: StoreId,
}

struct SealedVault {
    keys: VaultKeys,
    grant: KeyringVaultDek,
}

impl VacantVault {
    fn seal(&self) -> MultiDeviceResult<SealedVault> {
        let keys = VaultKeys::generate()?;
        let mut secrets_envelopes = Vec::with_capacity(self.keyring.members.len());
        let mut members_envelopes = Vec::with_capacity(self.keyring.members.len());
        for member in &self.keyring.members {
            let pair = member.seal_vault_keys(&keys)?;
            secrets_envelopes.push(pair.secrets);
            members_envelopes.push(pair.members);
        }
        Ok(SealedVault {
            keys,
            grant: KeyringVaultDek {
                store_id: self.store_id.clone(),
                key_epoch: KeyringVaultDekEpoch::PendingCheckpoint,
                secrets_envelopes,
                members_envelopes,
            },
        })
    }

    fn create(self) -> Result<KeyringVaultKeys, KeyringRejection> {
        match self.seal() {
            Ok(SealedVault { keys, grant }) => {
                let mut keyring = self.keyring;
                keyring.control_epoch = keyring.control_epoch.next();
                keyring.vault_deks.push(grant);
                Ok(KeyringVaultKeys { keyring, keys })
            }
            Err(cause) => Err(KeyringRejection {
                keyring: self.keyring,
                cause,
            }),
        }
    }
}

impl Keyring {
    /// Generate vault DEKs and seal both to every current member.
    pub fn generate_vault_dek(
        self,
        store_id: StoreId,
    ) -> Result<KeyringVaultKeys, KeyringRejection> {
        let [_, ..] = self.members.as_slice() else {
            return Err(KeyringRejection {
                keyring: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "keyring must have at least one app key before creating a vault".to_owned(),
                ),
            });
        };
        match self.vault_dek(&store_id) {
            KeyringVaultBinding::Bound(_) => Err(KeyringRejection {
                keyring: self,
                cause: MultiDeviceError::InvalidDeviceIdentity(
                    "keyring already holds a DEK for this vault".to_owned(),
                ),
            }),
            KeyringVaultBinding::Unbound => VacantVault {
                keyring: self,
                store_id,
            }
            .create(),
        }
    }

    fn authorize_vault(
        &self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<AuthorizedVault> {
        let KeyringVaultKeyOpening { app_key, store_id } = request;
        let member = self
            .members
            .iter()
            .find(|member| &member.app_id == app_key.app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if let KeyringMemberKeyBinding::DifferentKeyMaterial = member.binding_to_app_key(app_key) {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "existing app id has different key material".to_owned(),
            ));
        }
        let KeyringVaultBinding::Bound(grant) = self.vault_dek(&store_id) else {
            return Ok(AuthorizedVault::Unbound(store_id));
        };
        let KeyringVaultAppEnvelopes::Granted { secrets, members } =
            grant.app_envelopes(app_key.app_id())
        else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired);
        };
        Ok(AuthorizedVault::Opened(VaultKeys {
            secrets_key: app_key.decrypt_envelope(&secrets.envelope)?,
            members_key: app_key.decrypt_envelope(&members.envelope)?,
        }))
    }

    pub fn open_vault_dek(
        &self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<VaultKeys> {
        match self.authorize_vault(request)? {
            AuthorizedVault::Opened(keys) => Ok(keys),
            AuthorizedVault::Unbound(_) => Err(MultiDeviceError::KeyringEnrollmentRequired),
        }
    }

    /// Reopen a committed DEK on retry, or generate it exactly once.
    pub fn open_or_generate_vault_dek(
        self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> Result<KeyringVaultKeys, KeyringRejection> {
        match self.authorize_vault(request) {
            Ok(AuthorizedVault::Opened(keys)) => Ok(KeyringVaultKeys {
                keyring: self,
                keys,
            }),
            Ok(AuthorizedVault::Unbound(store_id)) => VacantVault {
                keyring: self,
                store_id,
            }
            .create(),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }
}
