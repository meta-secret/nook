//! Portable keyring collection and active-keyring selection policy.
mod invitation;
mod public_name;
mod recovery;
mod replication;
mod storage;
pub use invitation::{
    FreshKeyringNaming, JoinApplicant, JoinReservations, KeyringConnectionKey,
    KeyringConnectionKeyRequest, KeyringInvitationBinding, KeyringInvitationBindingRequest,
    LocalKeyringLog, LocalKeyringState, ProvisionalKeyring,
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
use crate::{AppKey, Keyring, KeyringId, KeyringMember, KeyringVaultKeyOpening, StoreId};

mod transition;
pub use transition::{
    DirectoryMemberSigningUpdate, DirectoryOwnedVaultOpening, KeyringCreation,
    KeyringDirectoryRejection, KeyringDirectoryResolution, KeyringDirectoryVaultKeys,
    LocalKeyRetirement,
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
                crate::DeviceIdentityFailure::DuplicateRetiredApps,
            ));
        }
        let mut app_ids = HashSet::new();
        for record in &self.keyrings {
            if !ids.insert(record.keyring_id.clone()) {
                return Err(MultiDeviceError::DuplicateKeyring);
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
                    keyring_id: keyring_id.clone(),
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
                keyring_id: request.keyring_id.clone(),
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
                crate::DeviceIdentityFailure::AppKeyMismatch,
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
                    crate::DeviceIdentityFailure::AppKeyMismatch,
                ));
            }
            matches.push(keyring.keyring_id.clone());
        }
        if matches.len() > 1 {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                crate::DeviceIdentityFailure::MultipleKeyrings,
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

    #[test]
    fn creates_and_selects_independent_keyrings() -> anyhow::Result<()> {
        let app_key = AppKey::generate();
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
        let app_key = AppKey::generate();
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
        let app_key = AppKey::generate();
        let record = Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let key = crate::DeviceSigningPublicKey::parse(&"11".repeat(32))?;
        let signed =
            record
                .clone()
                .set_member_signing_public_key(crate::KeyringMemberSigningUpdate {
                    app_id: app_key.app_id(),
                    signing_public_key: &key,
                })?;
        for (keyring, expected) in [
            (record, crate::DeviceSigningPublicKey::Unavailable),
            (signed, key),
        ] {
            let selected = KeyringSelection::Selected(keyring.keyring_id.clone());
            let directory = KeyringDirectory::from_records(vec![keyring], selected)?;
            let stored = serde_json::to_string(&directory)?;
            let read = KeyringDirectoryV1::decode(&stored)?;
            let current = KeyringDirectory::try_from(read)?;
            let [owner] = current.selected()?.members.as_slice() else {
                anyhow::bail!("a single owner should survive the directory round trip");
            };
            assert_eq!(owner.signing_public_key, expected);
            assert_eq!(current, directory);
            assert_eq!(KeyringDirectoryV1::encode(&current)?, stored);
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_persisted_state() -> anyhow::Result<()> {
        let app_key = AppKey::generate();
        let id = "idn_abcdefghijk";
        let mut record =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        record.keyring_id = KeyringId::parse(id)?;
        let invalid = KeyringDirectoryV1 {
            keyrings: vec![record.clone(), record.clone()],
            ..KeyringDirectory::empty()
        };
        assert!(matches!(
            KeyringDirectory::try_from(KeyringDirectoryV1::decode(&serde_json::to_string(
                &invalid
            )?)?),
            Err(MultiDeviceError::DuplicateKeyring)
        ));
        let private = "untrusted-keyring-name";
        let invalid_wire = serde_json::to_string(&invalid)?.replace(id, private);
        let Err(error) = KeyringDirectory::try_from(KeyringDirectoryV1::decode(&invalid_wire)?)
        else {
            anyhow::bail!("accepted duplicate ids");
        };
        assert!(matches!(error, MultiDeviceError::DuplicateKeyring));
        assert!(!format!("{error} {error:?}").contains(private));
        let duplicate = record.clone();
        assert!(
            KeyringDirectory::from_records(vec![record, duplicate], KeyringSelection::Empty,)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn replacement_cannot_change_selected_keyring() -> anyhow::Result<()> {
        let app_key = AppKey::generate();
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
        let app_key = AppKey::generate();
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

        let unenrolled = AppKey::generate();
        assert!(matches!(
            directory.validate_vault_enrollment(&unenrolled, &store_id),
            Err(MultiDeviceError::KeyringEnrollmentRequired)
        ));
        Ok(())
    }
}
