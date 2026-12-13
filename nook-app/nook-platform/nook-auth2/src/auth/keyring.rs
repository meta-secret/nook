//! A keyring groups passkeys, app-key members, and vault DEKs.
mod vault_import;

pub enum KeyringVaultBinding<'a> {
    Bound(&'a KeyringVaultDek),
    Unbound,
}

enum CommittedVaultKeys {
    Opened(VaultKeys),
    VaultNotCreated,
}

use crate::MemberLabelState;
use std::fmt;

use crate::errors::{MultiDeviceError, MultiDeviceResult, ValidationError, ValidationResult};
use crate::{
    AgeArmoredCiphertext, AppId, AppKey, AuthKeyId, CompactToken, DevicePublicKey,
    DeviceSigningPublicKey, KeyringControlEpoch, KeyringVaultEventId, StoreId, VaultKeys,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod transition;
pub use transition::{
    KeyringMemberSigningUpdate, KeyringMemberVaultGrant, KeyringRejection, KeyringVaultImport,
    KeyringVaultKeyOpening, KeyringVaultKeys, KeyringVaultReconciliation,
};

const KEYRING_ID_PREFIX: &str = "idn_";

/// Stable keyring identifier (`idn_{compact_token}`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyringId(String);

impl KeyringId {
    pub fn generate() -> MultiDeviceResult<Self> {
        let token = CompactToken::generate()?;
        Ok(Self(format!("{KEYRING_ID_PREFIX}{}", token.as_str())))
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let trimmed = raw.trim();
        let Some(suffix) = trimmed.strip_prefix(KEYRING_ID_PREFIX) else {
            return Err(ValidationError::StoreIdInvalid);
        };
        if !crate::CompactToken::is_valid(suffix) {
            return Err(ValidationError::StoreIdInvalid);
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[cfg(test)]
    pub(crate) fn test_fixture() -> Self {
        Self(format!("{KEYRING_ID_PREFIX}abcdefghijk"))
    }
}

impl fmt::Display for KeyringId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const KEYRING_INVITE_ID_PREFIX: &str = "inv_";

/// One-time keyring invitation identifier (`inv_{compact_token}`). An
/// enrollment code carries it with the invite's signing seed; the keyring
/// log records it when a member issues the invite.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyringInviteId(String);

impl KeyringInviteId {
    pub fn generate() -> MultiDeviceResult<Self> {
        let token = CompactToken::generate()?;
        Ok(Self(format!(
            "{KEYRING_INVITE_ID_PREFIX}{}",
            token.as_str()
        )))
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let trimmed = raw.trim();
        match trimmed.strip_prefix(KEYRING_INVITE_ID_PREFIX) {
            Some(token) if CompactToken::is_valid(token) => Ok(Self(trimmed.to_owned())),
            _ => Err(ValidationError::KeyringInviteIdInvalid),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for KeyringInviteId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<KeyringInviteId> for String {
    fn from(value: KeyringInviteId) -> Self {
        value.0
    }
}

impl fmt::Display for KeyringInviteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One app-key member of a keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyringMember {
    pub app_id: AppId,
    pub auth_id: AuthKeyId,
    pub public_key: DevicePublicKey,
    // The local directory stores the original scalar, with no tag for this child.
    #[serde(
        default,
        skip_serializing_if = "crate::DeviceSigningPublicKeyV1::is_empty"
    )]
    pub signing_public_key: crate::DeviceSigningPublicKeyV1,
    #[serde(default, skip_serializing_if = "MemberLabelState::is_unnamed")]
    pub label: MemberLabelState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringMemberKeyBinding {
    Matches,
    DifferentKeyMaterial,
}
impl KeyringMember {
    pub fn binding_to_app_key(&self, app: &AppKey) -> KeyringMemberKeyBinding {
        if self.auth_id == app.auth_id() && self.public_key == app.public_key() {
            KeyringMemberKeyBinding::Matches
        } else {
            KeyringMemberKeyBinding::DifferentKeyMaterial
        }
    }
    pub(super) fn binding_to_member(&self, other: &Self) -> KeyringMemberKeyBinding {
        if self.auth_id == other.auth_id && self.public_key == other.public_key {
            KeyringMemberKeyBinding::Matches
        } else {
            KeyringMemberKeyBinding::DifferentKeyMaterial
        }
    }
}

pub enum KeyringVaultAppEnvelopes<'a> {
    NotGranted,
    Granted {
        secrets: &'a MemberDekEnvelope,
        members: &'a MemberDekEnvelope,
    },
}
impl KeyringVaultDek {
    pub fn app_envelopes(&self, app_id: &AppId) -> KeyringVaultAppEnvelopes<'_> {
        let secrets = self
            .secrets_envelopes
            .iter()
            .find(|entry| &entry.app_id == app_id);
        let members = self
            .members_envelopes
            .iter()
            .find(|entry| &entry.app_id == app_id);
        match (secrets, members) {
            (Some(secrets), Some(members)) => {
                KeyringVaultAppEnvelopes::Granted { secrets, members }
            }
            _ => KeyringVaultAppEnvelopes::NotGranted,
        }
    }
}

/// Keyring-held DEK envelopes for one vault.
///
/// Grant comparison is internal to keyring reconciliation:
/// ```compile_fail,E0624
/// use nook_auth2::{AppKey, KeyringMember, KeyringVaultDek, KeyringVaultDekEpoch, VaultKeys};
/// let compare = |grant: &KeyringVaultDek, app: &AppKey, members: &[KeyringMember],
///                keys: &VaultKeys, epoch: &KeyringVaultDekEpoch| {
///     grant.reconciliation_with(app, members, keys, epoch)
/// };
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyringVaultDek {
    pub store_id: StoreId,
    pub key_epoch: KeyringVaultDekEpoch,
    /// Age ciphertext of `secrets_key` for each member app public key.
    pub secrets_envelopes: Vec<MemberDekEnvelope>,
    /// Age ciphertext of `members_key` for each member app public key.
    pub members_envelopes: Vec<MemberDekEnvelope>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum KeyringVaultDekEpoch {
    /// Newly generated or replicated grant awaiting its first verified vault checkpoint.
    PendingCheckpoint,
    Known {
        key_epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    },
}

#[derive(Debug, Clone)]
pub enum KeyringVaultDekEpochUpdate {
    Observe {
        key_epoch: KeyringVaultDekEpoch,
        checkpoint_ancestors: Vec<KeyringVaultEventId>,
    },
    Rotate {
        previous_key_epoch: KeyringVaultEventId,
        previous_checkpoint_ancestors: Vec<KeyringVaultEventId>,
        key_epoch: KeyringVaultEventId,
        checkpoint: KeyringVaultEventId,
    },
}

impl KeyringVaultDekEpochUpdate {
    #[must_use]
    pub fn committed_epoch(&self) -> KeyringVaultDekEpoch {
        match self {
            Self::Observe { key_epoch, .. } => key_epoch.clone(),
            Self::Rotate {
                key_epoch,
                checkpoint,
                ..
            } => KeyringVaultDekEpoch::Known {
                key_epoch: key_epoch.clone(),
                checkpoint: checkpoint.clone(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct KeyringVaultDekReconciliation {
    pub secrets_envelope: AgeArmoredCiphertext,
    pub members_envelope: AgeArmoredCiphertext,
    pub epoch_update: KeyringVaultDekEpochUpdate,
    pub authorized_auth_ids: Vec<AuthKeyId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemberDekEnvelope {
    pub app_id: AppId,
    pub envelope: AgeArmoredCiphertext,
}

/// Local keyring control record. Owns per-vault DEKs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keyring {
    #[serde(rename = "identity_id")]
    pub keyring_id: KeyringId,
    pub label: String,
    pub control_epoch: KeyringControlEpoch,
    pub members: Vec<KeyringMember>,
    pub vault_deks: Vec<KeyringVaultDek>,
    /// Signed request event IDs only. A pending applicant must keep its original
    /// key until it can adopt the approved keyring, even across providers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) reserved_joins: Vec<KeyringVaultEventId>,
}

impl Keyring {
    /// Create a keyring that already has one app-key member.
    pub fn create_with_app_key(
        label: impl Into<String>,
        app_key: &AppKey,
        member_label: MemberLabelState,
    ) -> MultiDeviceResult<Self> {
        Ok(Self {
            keyring_id: KeyringId::generate()?,
            label: label.into(),
            control_epoch: KeyringControlEpoch::INITIAL,
            members: vec![KeyringMember {
                app_id: app_key.app_id().clone(),
                auth_id: app_key.auth_id(),
                public_key: app_key.public_key(),
                signing_public_key: DeviceSigningPublicKey::Unavailable,
                label: member_label,
            }],
            vault_deks: Vec::new(),
            reserved_joins: Vec::new(),
        })
    }

    #[must_use]
    pub fn has_members(&self) -> bool {
        !self.members.is_empty()
    }

    /// Whether this keyring authorizes the supplied public app-key member.
    #[must_use]
    pub fn has_app_id(&self, app_id: &AppId) -> bool {
        self.members.iter().any(|member| member.app_id == *app_id)
    }

    /// Generate vault DEKs and wrap them to every current member.
    ///
    /// A vault cannot be created until this succeeds.
    pub fn generate_vault_dek(
        mut self,
        store_id: StoreId,
    ) -> Result<KeyringVaultKeys, KeyringRejection> {
        let generated: MultiDeviceResult<VaultKeys> = (|| {
            if !self.has_members() {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "keyring must have at least one app key before creating a vault".to_owned(),
                ));
            }
            if self
                .vault_deks
                .iter()
                .any(|entry| entry.store_id == store_id)
            {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "keyring already holds a DEK for this vault".to_owned(),
                ));
            }
            let keys = VaultKeys::generate()?;
            let vault_dek =
                KeyringVaultDek::wrap_vault_keys_for_members(WrapVaultKeysForMembersRequest {
                    keys: &keys,
                    members: &self.members,
                    store_id: store_id,
                })?;
            self.control_epoch = self.control_epoch.next();
            self.vault_deks.push(vault_dek);
            Ok(keys)
        })();
        match generated {
            Ok(keys) => Ok(KeyringVaultKeys {
                keyring: self,
                keys,
            }),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    /// Reopen a previously committed DEK on retry, or generate it once.
    fn existing_vault_keys(
        &self,
        request: &KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<CommittedVaultKeys> {
        let KeyringVaultKeyOpening { app_key, store_id } = request;
        let member = self
            .members
            .iter()
            .find(|member| member.app_id == *app_key.app_id())
            .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
        if matches!(
            member.binding_to_app_key(app_key),
            KeyringMemberKeyBinding::DifferentKeyMaterial
        ) {
            return Err(MultiDeviceError::InvalidDeviceIdentity(
                "existing app id has different key material".to_owned(),
            ));
        }
        let KeyringVaultBinding::Bound(vault_dek) = self.vault_dek(&store_id) else {
            return Ok(CommittedVaultKeys::VaultNotCreated);
        };
        let KeyringVaultAppEnvelopes::Granted { secrets, members } =
            vault_dek.app_envelopes(app_key.app_id())
        else {
            return Err(MultiDeviceError::KeyringEnrollmentRequired);
        };
        Ok(CommittedVaultKeys::Opened(VaultKeys {
            secrets_key: app_key.decrypt_envelope(&secrets.envelope)?,
            members_key: app_key.decrypt_envelope(&members.envelope)?,
        }))
    }

    pub fn open_vault_dek(
        &self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> MultiDeviceResult<VaultKeys> {
        match self.existing_vault_keys(&request)? {
            CommittedVaultKeys::Opened(keys) => Ok(keys),
            CommittedVaultKeys::VaultNotCreated => Err(MultiDeviceError::KeyringEnrollmentRequired),
        }
    }

    pub fn open_or_generate_vault_dek(
        self,
        request: KeyringVaultKeyOpening<'_>,
    ) -> Result<KeyringVaultKeys, KeyringRejection> {
        match self.existing_vault_keys(&request) {
            Ok(CommittedVaultKeys::Opened(keys)) => Ok(KeyringVaultKeys {
                keyring: self,
                keys,
            }),
            Ok(CommittedVaultKeys::VaultNotCreated) => self.generate_vault_dek(request.store_id),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    /// Grant a newly authenticated member only to vaults the authorizing app
    /// key could already open. Preserve each vault's existing recipient set so
    /// keyring membership cannot resurrect a vault-level revocation.
    pub fn grant_member_to_vaults(
        mut self,
        request: KeyringMemberVaultGrant<'_>,
    ) -> Result<Self, KeyringRejection> {
        let KeyringMemberVaultGrant {
            member,
            keys_by_store,
        } = request;
        let result: MultiDeviceResult<()> = (|| {
            let mut replacements = Vec::with_capacity(keys_by_store.len());
            for (store_id, keys) in keys_by_store {
                let index = self
                    .vault_deks
                    .iter()
                    .position(|grant| grant.store_id == *store_id)
                    .ok_or_else(|| {
                        MultiDeviceError::InvalidDeviceIdentity(
                            "keyring does not own the vault being granted".to_owned(),
                        )
                    })?;
                let grant = self.vault_deks.get(index).ok_or_else(|| {
                    MultiDeviceError::InvalidDeviceIdentity(
                        "keyring does not own the vault being granted".to_owned(),
                    )
                })?;
                let authorized_app_ids = grant
                    .secrets_envelopes
                    .iter()
                    .map(|entry| entry.app_id.clone())
                    .collect::<Vec<_>>();
                let members_cover_same_apps = authorized_app_ids.len()
                    == grant.members_envelopes.len()
                    && authorized_app_ids.iter().all(|app_id| {
                        grant
                            .members_envelopes
                            .iter()
                            .filter(|entry| entry.app_id == *app_id)
                            .count()
                            == 1
                    });
                if !members_cover_same_apps {
                    return Err(MultiDeviceError::InvalidDeviceIdentity(
                        "keyring vault grant has inconsistent recipient envelopes".to_owned(),
                    ));
                }
                let mut authorized_members = authorized_app_ids
                    .iter()
                    .map(|app_id| {
                        self.members
                            .iter()
                            .find(|candidate| candidate.app_id == *app_id)
                            .cloned()
                            .ok_or_else(|| {
                                MultiDeviceError::InvalidDeviceIdentity(
                                    "vault grant references an unknown keyring member".to_owned(),
                                )
                            })
                    })
                    .collect::<MultiDeviceResult<Vec<_>>>()?;
                if authorized_members
                    .iter()
                    .all(|candidate| candidate.app_id != member.app_id)
                {
                    authorized_members.push(member.clone());
                }
                let key_epoch = grant.key_epoch.clone();
                let mut replacement =
                    KeyringVaultDek::wrap_vault_keys_for_members(WrapVaultKeysForMembersRequest {
                        keys: keys,
                        members: &authorized_members,
                        store_id: store_id.clone(),
                    })?;
                replacement.key_epoch = key_epoch;
                replacements.push((index, replacement));
            }
            for (index, replacement) in replacements {
                let grant = self.vault_deks.get_mut(index).ok_or_else(|| {
                    MultiDeviceError::InvalidDeviceIdentity(
                        "keyring does not own the vault being granted".to_owned(),
                    )
                })?;
                *grant = replacement;
            }
            if !keys_by_store.is_empty() {
                self.control_epoch = self.control_epoch.next();
            }
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    pub fn add_member(mut self, member: KeyringMember) -> Result<Self, KeyringRejection> {
        let result: MultiDeviceResult<()> = (|| {
            if self
                .members
                .iter()
                .any(|existing| existing.app_id == member.app_id)
            {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "app key is already a member of this keyring".to_owned(),
                ));
            }
            self.members.push(member);
            self.control_epoch = self.control_epoch.next();
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    pub fn set_member_signing_public_key(
        mut self,
        request: KeyringMemberSigningUpdate<'_>,
    ) -> Result<Self, KeyringRejection> {
        let KeyringMemberSigningUpdate {
            app_id,
            signing_public_key,
        } = request;
        let result: MultiDeviceResult<()> = (|| {
            let member = self
                .members
                .iter_mut()
                .find(|member| &member.app_id == app_id)
                .ok_or(MultiDeviceError::KeyringEnrollmentRequired)?;
            if member.signing_public_key != *signing_public_key {
                member.signing_public_key = signing_public_key.clone();
                self.control_epoch = self.control_epoch.next();
            }
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    pub fn remove_member(mut self, app_id: &AppId) -> Result<Self, KeyringRejection> {
        let result: MultiDeviceResult<()> = (|| {
            let Some(index) = self
                .members
                .iter()
                .position(|member| &member.app_id == app_id)
            else {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "app key is not a member of this keyring".to_owned(),
                ));
            };
            if self.members.len() == 1 {
                return Err(MultiDeviceError::InvalidDeviceIdentity(
                    "keyring must keep at least one app key".to_owned(),
                ));
            }
            for vault_dek in &mut self.vault_deks {
                vault_dek
                    .secrets_envelopes
                    .retain(|envelope| &envelope.app_id != app_id);
                vault_dek
                    .members_envelopes
                    .retain(|envelope| &envelope.app_id != app_id);
            }
            self.members.remove(index);
            self.control_epoch = self.control_epoch.next();
            Ok(())
        })();
        match result {
            Ok(()) => Ok(self),
            Err(cause) => Err(KeyringRejection {
                keyring: self,
                cause,
            }),
        }
    }

    #[must_use]
    pub fn vault_dek(&self, store_id: &StoreId) -> KeyringVaultBinding<'_> {
        match self
            .vault_deks
            .iter()
            .find(|entry| &entry.store_id == store_id)
        {
            Some(dek) => KeyringVaultBinding::Bound(dek),
            None => KeyringVaultBinding::Unbound,
        }
    }

    #[must_use]
    pub fn owns_vault(&self, store_id: &StoreId) -> bool {
        matches!(self.vault_dek(store_id), KeyringVaultBinding::Bound(_))
    }
}

/// Named values required by KeyringVaultDek::wrap_vault_keys_for_members.
struct WrapVaultKeysForMembersRequest<'a> {
    keys: &'a VaultKeys,
    members: &'a [KeyringMember],
    store_id: StoreId,
}

impl KeyringVaultDek {
    fn wrap_vault_keys_for_members(
        request: WrapVaultKeysForMembersRequest<'_>,
    ) -> MultiDeviceResult<KeyringVaultDek> {
        let WrapVaultKeysForMembersRequest {
            keys,
            members,
            store_id,
        } = request;
        let mut secrets_envelopes = Vec::with_capacity(members.len());
        let mut members_envelopes = Vec::with_capacity(members.len());
        for member in members {
            secrets_envelopes.push(MemberDekEnvelope {
                app_id: member.app_id.clone(),
                envelope: member
                    .public_key
                    .seal_bytes(keys.secrets_key.as_str().as_bytes())?,
            });
            members_envelopes.push(MemberDekEnvelope {
                app_id: member.app_id.clone(),
                envelope: member
                    .public_key
                    .seal_bytes(keys.members_key.as_str().as_bytes())?,
            });
        }
        Ok(KeyringVaultDek {
            store_id,
            key_epoch: KeyringVaultDekEpoch::PendingCheckpoint,
            secrets_envelopes,
            members_envelopes,
        })
    }
}

/// Deterministic keyring fingerprint for UI progressive disclosure.
impl KeyringId {
    #[must_use]
    pub fn keyring_fingerprint(keyring_id: &KeyringId) -> String {
        let hash = Sha256::digest(keyring_id.as_str().as_bytes());
        let mut prefix = [0_u8; 8];
        for (output, input) in prefix.iter_mut().zip(hash) {
            *output = input;
        }
        hex::encode(prefix)
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::AppKey;
    use crate::{KeyringMemberSigningUpdate, KeyringVaultKeyOpening, KeyringVaultReconciliation};

    #[test]
    fn keyring_requires_member_before_vault_dek() -> anyhow::Result<()> {
        let keyring = Keyring {
            keyring_id: KeyringId::generate()?,
            label: "Empty".to_owned(),
            control_epoch: KeyringControlEpoch::INITIAL,
            members: Vec::new(),
            vault_deks: Vec::new(),
            reserved_joins: Vec::new(),
        };
        let store = StoreId::before_genesis_placeholder();
        assert!(keyring.generate_vault_dek(store).is_err());
        Ok(())
    }

    #[test]
    fn keyring_generates_dek_for_members() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let second_key = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        keyring = keyring.add_member(KeyringMember {
            app_id: second_key.app_id().clone(),
            auth_id: second_key.auth_id(),
            public_key: second_key.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Unnamed,
        })?;
        let store = StoreId::parse("store_abcdefghijk")?;
        let opened_keyring = keyring.generate_vault_dek(store.clone())?;
        keyring = opened_keyring.keyring;
        let keys = opened_keyring.keys;
        assert!(keyring.has_app_id(app_key.app_id()));
        assert!(keyring.has_app_id(second_key.app_id()));
        assert!(keyring.owns_vault(&store));
        let KeyringVaultBinding::Bound(vault_dek) = keyring.vault_dek(&store) else {
            anyhow::bail!("keyring DEK missing after generate")
        };
        let envelope = vault_dek
            .secrets_envelopes
            .first()
            .ok_or_else(|| anyhow::anyhow!("generated vault DEK must contain an envelope"))?;
        let opened = app_key.decrypt_envelope(&envelope.envelope)?;
        assert_eq!(opened.as_str(), keys.secrets_key.as_str());
        let opened_keyring = keyring.open_or_generate_vault_dek(KeyringVaultKeyOpening {
            app_key: &app_key,
            store_id: store.clone(),
        })?;
        keyring = opened_keyring.keyring;
        let reopened = opened_keyring.keys;
        assert_eq!(reopened, keys);
        assert_eq!(keyring.vault_deks.len(), 1);
        let rotated = crate::VaultKeys::generate()?;
        keyring = keyring.reconcile_vault_member(KeyringVaultReconciliation {
            app_key: &app_key,
            store_id: &store,
            reconciliation: &KeyringVaultDekReconciliation {
                secrets_envelope: app_key
                    .public_key()
                    .seal_bytes(rotated.secrets_key.as_str().as_bytes())?,
                members_envelope: app_key
                    .public_key()
                    .seal_bytes(rotated.members_key.as_str().as_bytes())?,
                epoch_update: KeyringVaultDekEpochUpdate::Observe {
                    key_epoch: KeyringVaultDekEpoch::Known {
                        key_epoch: crate::KeyringVaultEventId::parse(&format!(
                            "sha256u:{}",
                            "e".repeat(43)
                        ))?,
                        checkpoint: crate::KeyringVaultEventId::parse(&format!(
                            "sha256u:{}",
                            "f".repeat(43)
                        ))?,
                    },
                    checkpoint_ancestors: Vec::new(),
                },
                authorized_auth_ids: vec![app_key.auth_id(), second_key.auth_id()],
            },
        })?;
        assert_eq!(
            keyring.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &app_key,
                store_id: store.clone()
            })?,
            rotated
        );
        assert_eq!(
            keyring.open_vault_dek(KeyringVaultKeyOpening {
                app_key: &second_key,
                store_id: store
            })?,
            rotated
        );
        Ok(())
    }

    #[test]
    fn member_remove_keeps_at_least_one_app_key() -> anyhow::Result<()> {
        let first = AppKey::generate()?;
        let second = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &first, MemberLabelState::Unnamed)?;
        keyring = keyring.add_member(KeyringMember {
            app_id: second.app_id().clone(),
            auth_id: second.auth_id(),
            public_key: second.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: MemberLabelState::Unnamed,
        })?;
        let store_id = crate::StoreId::generate()?;
        let opened_keyring = keyring.generate_vault_dek(store_id.clone())?;
        keyring = opened_keyring.keyring;
        keyring = keyring.remove_member(second.app_id())?;
        let KeyringVaultBinding::Bound(vault_dek) = keyring.vault_dek(&store_id) else {
            anyhow::bail!("vault DEK is missing")
        };
        assert!(
            vault_dek
                .secrets_envelopes
                .iter()
                .all(|envelope| envelope.app_id != *second.app_id())
        );
        assert!(
            vault_dek
                .members_envelopes
                .iter()
                .all(|envelope| envelope.app_id != *second.app_id())
        );
        let opened_keyring = keyring.open_or_generate_vault_dek(KeyringVaultKeyOpening {
            app_key: &first,
            store_id: store_id,
        })?;
        keyring = opened_keyring.keyring;
        assert!(keyring.remove_member(first.app_id()).is_err());
        Ok(())
    }

    #[test]
    fn new_member_signing_key_can_be_bound_and_persists() -> anyhow::Result<()> {
        let app_key = AppKey::generate()?;
        let mut keyring =
            Keyring::create_with_app_key("Personal", &app_key, MemberLabelState::Unnamed)?;
        let encoded = serde_json::to_string(&keyring)?;
        let decoded: Keyring = serde_json::from_str(&encoded)?;
        assert!(
            decoded
                .members
                .first()
                .ok_or_else(|| anyhow::anyhow!("decoded keyring must contain its owner"))?
                .signing_public_key
                .is_empty()
        );

        let signing_public_key = DeviceSigningPublicKey::parse(&"11".repeat(32))?;
        keyring = keyring.set_member_signing_public_key(KeyringMemberSigningUpdate {
            app_id: app_key.app_id(),
            signing_public_key: &signing_public_key,
        })?;
        let restored: Keyring = serde_json::from_str(&serde_json::to_string(&keyring)?)?;
        assert_eq!(
            restored
                .members
                .first()
                .ok_or_else(|| anyhow::anyhow!("restored keyring must contain its owner"))?
                .signing_public_key,
            signing_public_key
        );
        Ok(())
    }
}
