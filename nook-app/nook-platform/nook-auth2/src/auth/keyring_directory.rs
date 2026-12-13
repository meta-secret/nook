//! Portable keyring collection and active-keyring selection policy.
mod invitation;
mod public_name;
mod recovery;
mod replication;
mod storage;
pub use invitation::{
    FreshKeyringNaming, KeyringConnectionKey, KeyringConnectionKeyRequest,
    KeyringInvitationBinding, KeyringInvitationBindingRequest, LocalKeyringLog,
};
pub use public_name::{
    KeyringPublicName, PublicKeyringLabel, PublicKeyringLabelError, PublicKeyringLabelErrorKind,
};
pub use recovery::RecoveryRetirement;
pub use replication::{
    AdoptedKeyringLabel, ReplicatedKeyringAddition, ReplicatedKeyringAdoption,
    ReplicatedKeyringMembership, ReplicatedVaultGrant,
};

/// Membership of an admitted app key in the local keyring directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppKeyMembership {
    Enrolled(KeyringId),
    Unenrolled,
}

use std::collections::HashSet;

use nook_app_common::Current;
use serde::{Deserialize, Serialize};

use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{
    AppKey, Keyring, KeyringId, KeyringMember, KeyringVaultImport, KeyringVaultKeyOpening,
    KeyringVaultReconciliation, StoreId,
};

mod transition;
pub use transition::{
    DirectoryMemberSigningUpdate, DirectoryOwnedVaultOpening, DirectoryVaultImport,
    KeyringCreation, KeyringDirectoryRejection, KeyringDirectoryResolution,
    KeyringDirectoryVaultKeys, LocalKeyRetirement,
};

/// Explicit local keyring-selection state. A directory may retain peer-only
/// keyrings without selecting one as this installation's active keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "identityId", rename_all = "kebab-case")]
pub enum KeyringSelection {
    Empty,
    Selected(KeyringId),
}

/// Browser-independent collection of keyrings available to one installation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KeyringDirectoryV1 {
    #[serde(rename = "identities")]
    keyrings: Vec<Keyring>,
    selection: KeyringSelection,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retired_app_ids: Vec<crate::AppId>,
}

pub enum KeyringDirectoryVersions {
    V1(KeyringDirectoryV1),
}

pub type KeyringDirectory = Current<KeyringDirectoryVersions>;

enum VaultImportDestination {
    VaultOwner(KeyringId),
    AppKeyOwner(KeyringId),
}

impl KeyringDirectoryV1 {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            keyrings: Vec::new(),
            selection: KeyringSelection::Empty,
            retired_app_ids: Vec::new(),
        }
    }

    pub fn from_records(
        keyrings: Vec<Keyring>,
        selection: KeyringSelection,
    ) -> MultiDeviceResult<Self> {
        let directory = Self {
            keyrings,
            selection,
            retired_app_ids: Vec::new(),
        };
        directory.validate()?;
        Ok(directory)
    }

    pub fn validate(&self) -> MultiDeviceResult<()> {
        let mut ids = HashSet::with_capacity(self.keyrings.len());
        let mut vaults = HashSet::new();
        let retired: HashSet<_> = self.retired_app_ids.iter().collect();
        if retired.len() != self.retired_app_ids.len() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "keyring directory contains duplicate retired app ids".to_owned(),
            ));
        }
        let mut app_ids = HashSet::new();
        for record in &self.keyrings {
            if !ids.insert(record.keyring_id.clone()) {
                return Err(MultiDeviceError::DuplicateKeyring {
                    keyring_id: record.keyring_id.to_string(),
                });
            }
            if record
                .members
                .iter()
                .any(|member| retired.contains(&member.app_id))
            {
                return Err(MultiDeviceError::RetiredAppKey);
            }
            for member in &record.members {
                if !app_ids.insert(&member.app_id) {
                    return Err(MultiDeviceError::DuplicateAppKeyOwnership {
                        app_id: member.app_id.to_string(),
                    });
                }
            }
            for store_id in record.vault_deks.iter().map(|vault| &vault.store_id) {
                if !vaults.insert(store_id) {
                    return Err(MultiDeviceError::DuplicateVaultOwnership {
                        store_id: store_id.to_string(),
                    });
                }
            }
        }
        match (&self.selection, self.keyrings.is_empty()) {
            (KeyringSelection::Empty, _) => Ok(()),
            (KeyringSelection::Selected(keyring_id), false) if ids.contains(keyring_id) => Ok(()),
            _ => Err(MultiDeviceError::InvalidKeyringSelection),
        }
    }

    #[must_use]
    pub fn keyrings(&self) -> &[Keyring] {
        &self.keyrings
    }

    #[must_use]
    pub fn selection(&self) -> &KeyringSelection {
        &self.selection
    }

    #[must_use]
    pub fn retired_app_ids(&self) -> &[crate::AppId] {
        &self.retired_app_ids
    }

    pub fn create_keyring(
        mut self,
        request: KeyringCreation<'_>,
    ) -> Result<KeyringDirectoryResolution, KeyringDirectoryRejection> {
        let KeyringCreation {
            label,
            app_key,
            member_label,
        } = request;
        let created: MultiDeviceResult<KeyringId> = (|| {
            self.ensure_app_key_active(app_key)?;
            let label = label.trim();
            if label.is_empty() {
                return Err(MultiDeviceError::KeyringLabelEmpty);
            }
            let record = Keyring::create_with_app_key(label, app_key, member_label)?;
            let keyring_id = record.keyring_id.clone();
            self.keyrings.push(record);
            self.selection = KeyringSelection::Selected(keyring_id.clone());
            Ok(keyring_id)
        })();
        match created {
            Ok(keyring_id) => Ok(KeyringDirectoryResolution {
                directory: self,
                keyring_id,
            }),
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
        }
    }

    pub fn select(mut self, keyring_id: &KeyringId) -> Result<Self, KeyringDirectoryRejection> {
        let selected: MultiDeviceResult<()> = (|| {
            if !self
                .keyrings
                .iter()
                .any(|record| &record.keyring_id == keyring_id)
            {
                return Err(MultiDeviceError::KeyringNotFound {
                    keyring_id: keyring_id.to_string(),
                });
            }
            self.selection = KeyringSelection::Selected(keyring_id.clone());
            Ok(())
        })();
        match selected {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
        }
    }

    /// Import the current vault grants into an existing, enrolled keyring.
    pub fn import_vault(
        self,
        request: DirectoryVaultImport<'_>,
    ) -> Result<KeyringDirectoryResolution, KeyringDirectoryRejection> {
        match self.vault_import_destination(&request) {
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
            Ok(VaultImportDestination::VaultOwner(keyring_id)) => {
                let directory = self.take_keyring(&keyring_id)?.update(|keyring| {
                    keyring.reconcile_vault_member(KeyringVaultReconciliation {
                        app_key: request.app_key,
                        store_id: &request.store_id,
                        reconciliation: &request.reconciliation,
                    })
                })?;
                Ok(KeyringDirectoryResolution {
                    directory,
                    keyring_id,
                }
                .select())
            }
            Ok(VaultImportDestination::AppKeyOwner(keyring_id)) => {
                let directory = self.take_keyring(&keyring_id)?.update(|keyring| {
                    keyring.import_vault(KeyringVaultImport {
                        app_key: request.app_key,
                        store_id: request.store_id,
                        reconciliation: &request.reconciliation,
                    })
                })?;
                Ok(KeyringDirectoryResolution {
                    directory,
                    keyring_id,
                }
                .select())
            }
        }
    }

    fn vault_import_destination(
        &self,
        request: &DirectoryVaultImport<'_>,
    ) -> MultiDeviceResult<VaultImportDestination> {
        self.ensure_app_key_active(request.app_key)?;
        match self
            .keyrings
            .iter()
            .find(|record| record.owns_vault(&request.store_id))
        {
            Some(record) => Ok(VaultImportDestination::VaultOwner(
                record.keyring_id.clone(),
            )),
            None => match self.keyring_for_app_key(request.app_key)? {
                AppKeyMembership::Enrolled(keyring_id) => {
                    Ok(VaultImportDestination::AppKeyOwner(keyring_id))
                }
                AppKeyMembership::Unenrolled => Err(MultiDeviceError::KeyringEnrollmentRequired),
            },
        }
    }

    pub fn reconcile_vault_dek(
        self,
        request: KeyringVaultReconciliation<'_>,
    ) -> Result<KeyringDirectoryResolution, KeyringDirectoryRejection> {
        match self.reconciliation_owner(&request) {
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
            Ok(keyring_id) => {
                let directory = self
                    .take_keyring(&keyring_id)?
                    .update(|keyring| keyring.reconcile_vault_member(request))?;
                Ok(KeyringDirectoryResolution {
                    directory,
                    keyring_id,
                })
            }
        }
    }

    fn reconciliation_owner(
        &self,
        request: &KeyringVaultReconciliation<'_>,
    ) -> MultiDeviceResult<KeyringId> {
        self.ensure_app_key_active(request.app_key)?;
        self.keyrings
            .iter()
            .find(|record| record.owns_vault(request.store_id))
            .map(|record| record.keyring_id.clone())
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: format!("vault:{}", request.store_id),
            })
    }

    pub fn open_vault_dek(
        &self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<crate::VaultKeys> {
        self.ensure_app_key_active(request.app_key)?;
        let owner = match self
            .keyrings
            .iter()
            .find(|keyring| keyring.owns_vault(&request.store_id))
        {
            Some(owner) => owner,
            None => self.selected()?,
        };
        owner.open_vault_dek(request)
    }

    pub fn open_or_generate_vault_dek(
        self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> Result<KeyringDirectoryVaultKeys, KeyringDirectoryRejection> {
        match self.vault_opening_keyring(&request) {
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
            Ok(keyring_id) => self
                .take_keyring(&keyring_id)?
                .open_keys(|keyring| keyring.open_or_generate_vault_dek(request)),
        }
    }

    fn vault_opening_keyring(
        &self,
        request: &KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<KeyringId> {
        self.ensure_app_key_active(request.app_key)?;
        let owner = match self
            .keyrings
            .iter()
            .find(|keyring| keyring.owns_vault(&request.store_id))
        {
            Some(owner) => owner,
            None => self.selected()?,
        };
        Ok(owner.keyring_id.clone())
    }

    pub fn open_vault_dek_for_keyring(
        &self,
        request: DirectoryOwnedVaultOpening<'_>,
    ) -> MultiDeviceResult<crate::VaultKeys> {
        self.ensure_app_key_active(request.vault.app_key)?;
        if self.keyrings.iter().any(|keyring| {
            keyring.owns_vault(&request.vault.store_id) && keyring.keyring_id != *request.keyring_id
        }) {
            return Err(MultiDeviceError::DuplicateVaultOwnership {
                store_id: request.vault.store_id.to_string(),
            });
        }
        let owner = self
            .keyrings
            .iter()
            .find(|keyring| keyring.keyring_id == *request.keyring_id)
            .ok_or_else(|| MultiDeviceError::KeyringNotFound {
                keyring_id: request.keyring_id.to_string(),
            })?;
        owner.open_vault_dek(request.vault)
    }

    pub fn open_or_generate_vault_dek_for_keyring(
        self,
        request: DirectoryOwnedVaultOpening<'_>,
    ) -> Result<KeyringDirectoryVaultKeys, KeyringDirectoryRejection> {
        match self.admit_owned_vault_opening(&request) {
            Err(cause) => Err(KeyringDirectoryRejection {
                directory: self,
                cause,
            }),
            Ok(()) => self
                .take_keyring(request.keyring_id)?
                .open_keys(|keyring| keyring.open_or_generate_vault_dek(request.vault)),
        }
    }

    fn admit_owned_vault_opening(
        &self,
        request: &DirectoryOwnedVaultOpening<'_>,
    ) -> MultiDeviceResult<()> {
        self.ensure_app_key_active(request.vault.app_key)?;
        if self.keyrings.iter().any(|keyring| {
            keyring.owns_vault(&request.vault.store_id) && keyring.keyring_id != *request.keyring_id
        }) {
            return Err(MultiDeviceError::DuplicateVaultOwnership {
                store_id: request.vault.store_id.to_string(),
            });
        }
        Ok(())
    }

    pub fn validate_vault_enrollment(
        &self,
        app_key: &AppKey,
        store_id: &StoreId,
    ) -> MultiDeviceResult<()> {
        self.ensure_app_key_active(app_key)?;
        let Some(owner) = self
            .keyrings
            .iter()
            .find(|record| record.owns_vault(store_id))
        else {
            return Ok(());
        };
        let member = owner
            .members
            .iter()
            .find(|member| member.app_id == *app_key.app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if member.auth_id != app_key.auth_id() || member.public_key != app_key.public_key() {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "existing app id has different key material".to_owned(),
            ));
        }
        Ok(())
    }

    pub fn keyring_for_app_key(&self, app_key: &AppKey) -> MultiDeviceResult<AppKeyMembership> {
        self.ensure_app_key_active(app_key)?;
        let mut matches = Vec::new();
        for keyring in &self.keyrings {
            let Some(member) = keyring
                .members
                .iter()
                .find(|member| member.app_id == *app_key.app_id())
            else {
                continue;
            };
            if member.auth_id != app_key.auth_id() || member.public_key != app_key.public_key() {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "existing app id has different key material".to_owned(),
                ));
            }
            matches.push(keyring.keyring_id.clone());
        }
        if matches.len() > 1 {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "app key belongs to multiple local keyrings".to_owned(),
            ));
        }
        Ok(match matches.pop() {
            Some(keyring_id) => AppKeyMembership::Enrolled(keyring_id),
            None => AppKeyMembership::Unenrolled,
        })
    }

    pub fn set_member_signing_public_key(
        self,
        request: DirectoryMemberSigningUpdate<'_>,
    ) -> Result<Self, KeyringDirectoryRejection> {
        self.take_keyring(request.keyring_id)?
            .update(|keyring| keyring.set_member_signing_public_key(request.member))
    }

    fn ensure_app_key_active(&self, app_key: &AppKey) -> MultiDeviceResult<()> {
        if self.retired_app_ids.contains(app_key.app_id()) {
            return Err(MultiDeviceError::RetiredAppKey);
        }
        Ok(())
    }

    pub fn selected(&self) -> MultiDeviceResult<&Keyring> {
        let KeyringSelection::Selected(keyring_id) = &self.selection else {
            return Err(MultiDeviceError::InvalidKeyringSelection);
        };
        self.keyrings
            .iter()
            .find(|record| &record.keyring_id == keyring_id)
            .ok_or(MultiDeviceError::InvalidKeyringSelection)
    }

    pub fn add_selected_member(
        self,
        member: KeyringMember,
    ) -> Result<Self, KeyringDirectoryRejection> {
        let keyring_id = match self.selected() {
            Ok(keyring) => keyring.keyring_id.clone(),
            Err(cause) => {
                return Err(KeyringDirectoryRejection {
                    directory: self,
                    cause,
                });
            }
        };
        self.take_keyring(&keyring_id)?
            .update(|keyring| keyring.add_member(member))
    }

    pub fn replace_selected(mut self, record: Keyring) -> Result<Self, KeyringDirectoryRejection> {
        let valid_selection = matches!(&self.selection, KeyringSelection::Selected(keyring_id) if keyring_id == &record.keyring_id);
        if !valid_selection {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::InvalidKeyringSelection,
            });
        }
        if record
            .members
            .iter()
            .any(|member| self.retired_app_ids.contains(&member.app_id))
        {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::RetiredAppKey,
            });
        }
        let Some(index) = self
            .keyrings
            .iter()
            .position(|keyring| keyring.keyring_id == record.keyring_id)
        else {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::InvalidKeyringSelection,
            });
        };
        let Some(selected) = self.keyrings.get_mut(index) else {
            return Err(KeyringDirectoryRejection {
                directory: self,
                cause: MultiDeviceError::InvalidKeyringSelection,
            });
        };
        *selected = record;
        Ok(self)
    }
}

impl Default for KeyringDirectoryV1 {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemberLabelState;

    fn known_epoch(epoch: char, checkpoint: char) -> anyhow::Result<crate::KeyringVaultDekEpoch> {
        let id = |fill: char| {
            crate::KeyringVaultEventId::parse(&format!("sha256u:{}", fill.to_string().repeat(43)))
        };
        Ok(crate::KeyringVaultDekEpoch::Known {
            key_epoch: id(epoch)?,
            checkpoint: id(checkpoint)?,
        })
    }

    #[test]
    fn creates_and_selects_independent_keyrings() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: " Personal ",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let personal = resolved_keyring.keyring_id;
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Work",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let work = resolved_keyring.keyring_id;

        assert_eq!(directory.keyrings().len(), 2);
        assert_eq!(directory.selected()?.keyring_id, work);
        assert_eq!(
            directory
                .keyrings()
                .first()
                .ok_or_else(|| anyhow::anyhow!("personal keyring must remain"))?
                .label,
            "Personal"
        );

        directory = directory.select(&personal)?;
        assert_eq!(directory.selected()?.keyring_id, personal);
        Ok(())
    }

    #[test]
    fn rejects_empty_labels_and_unknown_selection() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let rejected = match directory.create_keyring(KeyringCreation {
            label: "   ",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        }) {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Empty label was accepted"),
        };
        directory = rejected.directory;
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::KeyringLabelEmpty
        ));
        assert!(directory.select(&KeyringId::generate()?).is_err());
        Ok(())
    }

    #[test]
    fn directory_read_preserves_omitted_and_scalar_signing_keys() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let record = Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let key = crate::DeviceSigningPublicKey::parse(&"11".repeat(32))?;
        let signed =
            record
                .clone()
                .set_member_signing_public_key(crate::KeyringMemberSigningUpdate {
                    app_id: app_key.app_id(),
                    signing_public_key: &key,
                })?;
        for keyring in [record, signed] {
            let selected = KeyringSelection::Selected(keyring.keyring_id.clone());
            let directory = KeyringDirectory::from_records(vec![keyring], selected)?;
            let stored = serde_json::to_string(&directory)?;
            let read = KeyringDirectoryV1::decode(&stored)?;
            let current = read.into_validated()?;
            assert_eq!(current, directory);
            assert_eq!(KeyringDirectoryV1::encode(&current)?, stored);
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_persisted_state() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let record = Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let invalid = KeyringDirectoryV1 {
            keyrings: vec![record.clone(), record.clone()],
            ..KeyringDirectory::empty()
        };
        assert!(matches!(
            KeyringDirectoryV1::decode(&serde_json::to_string(&invalid)?)?.into_validated(),
            Err(MultiDeviceError::DuplicateKeyring { .. })
        ));
        let duplicate = record.clone();
        assert!(
            KeyringDirectory::from_records(vec![record, duplicate], KeyringSelection::Empty,)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn replacement_cannot_change_selected_keyring() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let other = Keyring::create_with_app_key("Other", &app_key, MemberLabelState::Unnamed)?;
        assert!(directory.replace_selected(other).is_err());
        Ok(())
    }

    #[test]
    fn genesis_retry_reopens_original_owner_after_selection_changes() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let owner_id = resolved_keyring.keyring_id;
        let store_id = crate::StoreId::generate()?;
        let opened_keyring = directory.open_or_generate_vault_dek(KeyringVaultKeyOpening {
            app_key: &app_key,
            store_id: store_id.clone(),
        })?;
        directory = opened_keyring.directory;
        let original = opened_keyring.keys;
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Work",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;

        let opened_keyring = directory.open_or_generate_vault_dek(KeyringVaultKeyOpening {
            app_key: &app_key,
            store_id: store_id.clone(),
        })?;
        directory = opened_keyring.directory;
        let reopened = opened_keyring.keys;
        assert_eq!(reopened, original);
        let owner = directory
            .keyrings()
            .iter()
            .find(|keyring| keyring.keyring_id == owner_id)
            .ok_or_else(|| anyhow::anyhow!("original owner missing"))?;
        assert!(owner.owns_vault(&store_id));
        assert_eq!(directory.selected()?.label, "Work");

        let unenrolled = AppKey::generate()?;
        assert!(matches!(
            directory.validate_vault_enrollment(&unenrolled, &store_id),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        Ok(())
    }

    #[test]
    #[allow(
        unknown_lints,
        non_local_effect_before_unhandled_error,
        reason = "the contract intentionally exercises rejected vault reconciliation and verifies that state stays unchanged"
    )]
    fn imported_vault_reuses_matching_keyring_without_enrolling_unrelated_key() -> anyhow::Result<()>
    {
        let app_key = AppKey::generate()?;
        let mut directory = KeyringDirectory::empty();
        let resolved_keyring = directory.create_keyring(KeyringCreation {
            label: "Personal",
            app_key: &app_key,
            member_label: MemberLabelState::Unnamed,
        })?;
        directory = resolved_keyring.directory;
        let personal = resolved_keyring.keyring_id;
        let store_id = crate::StoreId::generate()?;
        let keys = crate::VaultKeys::generate()?;
        let secrets_envelope = app_key
            .public_key()
            .seal_bytes(keys.secrets_key.as_str().as_bytes())?;
        let members_envelope = app_key
            .public_key()
            .seal_bytes(keys.members_key.as_str().as_bytes())?;
        let unbound = KeyringDirectory::empty().import_vault(DirectoryVaultImport {
            app_key: &app_key,
            store_id: store_id.clone(),
            reconciliation: observed_reconciliation(
                &app_key,
                secrets_envelope.clone(),
                members_envelope.clone(),
            )?,
        });
        assert!(matches!(
            unbound,
            Err(KeyringDirectoryRejection {
                cause: MultiDeviceError::KeyringEnrollmentRequired,
                ..
            })
        ));

        let resolved_keyring = directory.import_vault(DirectoryVaultImport {
            app_key: &app_key,
            store_id: store_id.clone(),
            reconciliation: observed_reconciliation(
                &app_key,
                secrets_envelope.clone(),
                members_envelope.clone(),
            )?,
        })?;
        directory = resolved_keyring.directory;
        let imported_id = resolved_keyring.keyring_id;
        assert_eq!(imported_id, personal);
        assert_eq!(directory.keyrings().len(), 1);
        assert_eq!(directory.selected()?.keyring_id, imported_id);
        assert_eq!(
            directory
                .selected()?
                .vault_deks
                .first()
                .ok_or_else(|| anyhow::anyhow!("imported keyring must contain its vault DEK"))?
                .key_epoch,
            known_epoch('e', 'f')?
        );

        let resolved_keyring = directory.import_vault(DirectoryVaultImport {
            app_key: &app_key,
            store_id: store_id,
            reconciliation: observed_reconciliation(&app_key, secrets_envelope, members_envelope)?,
        })?;
        directory = resolved_keyring.directory;
        let same_id = resolved_keyring.keyring_id;
        assert_eq!(same_id, imported_id);
        assert_eq!(directory.keyrings().len(), 1);

        directory = directory
            .open_or_generate_vault_dek(KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: crate::StoreId::generate()?,
            })?
            .directory;
        let recovered_app_key = AppKey::generate()?;
        let imported_vault = directory
            .selected()?
            .vault_deks
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("selected keyring must contain its imported vault"))?;
        let recovered_secrets_envelope = recovered_app_key
            .public_key()
            .seal_bytes(keys.secrets_key.as_str().as_bytes())?;
        let recovered_members_envelope = recovered_app_key
            .public_key()
            .seal_bytes(keys.members_key.as_str().as_bytes())?;
        let result = directory.import_vault(DirectoryVaultImport {
            app_key: &recovered_app_key,
            store_id: imported_vault.store_id,
            reconciliation: observed_reconciliation(
                &recovered_app_key,
                recovered_secrets_envelope,
                recovered_members_envelope,
            )?,
        });
        let rejected = match result {
            Err(rejected) => rejected,
            Ok(_) => anyhow::bail!("Unenrolled import was accepted"),
        };
        directory = rejected.directory;
        assert!(matches!(
            rejected.cause,
            MultiDeviceError::KeyringEnrollmentRequired
        ));
        let selected = directory.selected()?;
        assert_eq!(selected.vault_deks.len(), 2);
        assert!(
            !selected
                .members
                .iter()
                .any(|member| member.app_id == *recovered_app_key.app_id())
        );
        assert!(
            !selected
                .vault_deks
                .first()
                .ok_or_else(|| anyhow::anyhow!("selected keyring must retain its first vault"))?
                .secrets_envelopes
                .iter()
                .any(|entry| entry.app_id == *recovered_app_key.app_id())
        );
        Ok(())
    }

    fn observed_reconciliation(
        app_key: &AppKey,
        secrets_envelope: crate::AgeArmoredCiphertext,
        members_envelope: crate::AgeArmoredCiphertext,
    ) -> anyhow::Result<crate::KeyringVaultDekReconciliation> {
        Ok(crate::KeyringVaultDekReconciliation {
            secrets_envelope,
            members_envelope,
            epoch_update: crate::KeyringVaultDekEpochUpdate::Observe {
                key_epoch: known_epoch('e', 'f')?,
                checkpoint_ancestors: Vec::new(),
            },
            authorized_auth_ids: vec![app_key.auth_id()],
        })
    }
}
