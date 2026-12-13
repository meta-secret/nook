use super::{
    AgeArmoredCiphertext, AuthEnvelopes, Deserialize, DeviceIdentitySecret, DevicePublicKey,
    DeviceSigningPublicKey, SENTINEL_SHARE_RECORD_PREFIX, SecretId, SecretType,
    SentinelShareEnvelope, Serialize, StoredRecordPayload, StoredSecretRecord, SymmetricKey,
};
use crate::MemberLabelState;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppId, AuthKeyId, DeviceId};
use crate::{RecordTypeDeclarationV1, SecretTypeVersions};
use age::pq::Identity;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use std::collections::HashMap;

pub const MEMBER_RECORD_PREFIX: &str = "member:";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemberEntry {
    pub pk_id: AuthKeyId,
    pub pk: DevicePublicKey,
    #[serde(default, skip_serializing_if = "MemberLabelState::is_unnamed")]
    pub label: MemberLabelState,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub enrolled_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultMember {
    pub auth_id: AuthKeyId,
    pub device_id: DeviceId,
    pub public_key: DevicePublicKey,
    pub enrolled_at: String,
    pub label: MemberLabelState,
}

/// Public Sentinel roster entry retained while materializing event-only vaults.
/// Encrypted `members:` rows remain the canonical persisted projection after
/// quorum unlock; this public entry lets event replay preserve the complete
/// genesis roster before those rows can be decrypted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SentinelParticipantEntry {
    pub device_id: DeviceId,
    pub encryption_public_key: DevicePublicKey,
    pub signing_public_key: DeviceSigningPublicKey,
    pub label: String,
    pub enrolled_at: String,
}

/// Whether a flat-record key matches the `pk_id` inside the decrypted member entry.
/// YAML load normalizes `pk_id` to `key_{digest}` while legacy ciphertext may still
/// store the bare 64-hex digest — accept both forms.
impl AuthKeyId {
    pub(super) fn member_record_key_matches(&self, stored_key: &str) -> bool {
        if stored_key == self.member_record_key() {
            return true;
        }
        if let Ok(normalized) = crate::AuthKeyId::parse(self.as_str()) {
            return stored_key == normalized.member_record_key();
        }
        false
    }
}

/// Single classification site for the record kinds that share the
/// `StoredSecretRecord { key, secret_type, value }` wire shape.
///
/// `StoredSecretRecord::classify` decodes this outcome once. Consumers select
/// the typed variant rather than probing the raw record with boolean helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultMetaRecordV1 {
    /// A user-visible secret: id, its declared type, and the age-armored ciphertext.
    Secret(SecretId, crate::SecretTypeV1, StoredRecordPayload),
    /// This device's (or another enrolled device's) auth envelope pair.
    Auth(AuthKeyId, AuthEnvelopes),
    /// A pending join request awaiting approval.
    Join(DeviceId, JoinRequest),
    /// A roster entry, still encrypted with `members_key`.
    Member(AuthKeyId, StoredRecordPayload),
    /// A threshold share of the vault key bundle, encrypted to one device.
    SentinelShare(DeviceId, SentinelShareEnvelope),
}

pub type VaultMetaRecord = Current<VaultMetaRecordVersions>;

impl Versioned for VaultMetaRecordV1 {
    type Family = VaultMetaRecordVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub enum VaultMetaRecordVersions {
    V1(VaultMetaRecordV1),
}

impl VersionFamily for VaultMetaRecordVersions {
    type Current = VaultMetaRecordV1;
    const ID: ObjectId = ObjectId::VaultMetaRecord;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(record) = self;
        match record {
            VaultMetaRecordV1::Secret(id, kind, payload) => {
                VaultMetaRecord::Secret(id, SecretTypeVersions::V1(kind).curr(), payload)
            }
            VaultMetaRecordV1::Join(id, join) => VaultMetaRecord::Join(id, join.curr()),
            VaultMetaRecordV1::Auth(..)
            | VaultMetaRecordV1::Member(..)
            | VaultMetaRecordV1::SentinelShare(..) => record,
        }
    }
}

impl StoredSecretRecord {
    /// Check stored payload framing without claiming to authenticate any ciphertext.
    #[must_use]
    pub fn is_protected_for_storage(&self) -> bool {
        let Ok(record) = self.classify() else {
            return false;
        };
        match record {
            VaultMetaRecord::Member(_, payload) => {
                self.secret_type == RecordTypeDeclarationV1::Undeclared
                    && AgeArmoredCiphertext::is_armored(payload.as_str())
            }
            VaultMetaRecord::Secret(_, _, payload) => {
                AgeArmoredCiphertext::is_armored(payload.as_str())
            }
            VaultMetaRecord::Join(device_id, _) => {
                self.secret_type == RecordTypeDeclarationV1::Undeclared
                    && self.key.as_str() == device_id.as_str()
            }
            VaultMetaRecord::Auth(_, envelopes) => {
                self.secret_type == RecordTypeDeclarationV1::Undeclared
                    && AgeArmoredCiphertext::is_recipient_envelope(envelopes.secrets_key.as_str())
                    && AgeArmoredCiphertext::is_recipient_envelope(envelopes.members_key.as_str())
            }
            VaultMetaRecord::SentinelShare(_, share) => {
                self.secret_type == RecordTypeDeclarationV1::Undeclared
                    && AgeArmoredCiphertext::is_recipient_envelope(share.ciphertext.as_str())
            }
        }
    }

    pub fn classify(&self) -> MultiDeviceResult<VaultMetaRecord> {
        let record = self.classify_v1()?;
        Ok(VaultMetaRecordVersions::V1(record).curr())
    }

    fn classify_v1(&self) -> MultiDeviceResult<VaultMetaRecordV1> {
        if let Some(device_id_str) = self.key.as_str().strip_prefix(SENTINEL_SHARE_RECORD_PREFIX) {
            let device_id = DeviceId::parse(device_id_str)?;
            let share = SentinelShareEnvelope::parse_sentinel_share_envelope(self.value.as_str())?;
            return Ok(VaultMetaRecordV1::SentinelShare(device_id, share));
        }
        if let Ok(join) = JoinRequest::parse_v1(self.value.as_str()) {
            return Ok(VaultMetaRecordV1::Join(join.device_id.clone(), join));
        }
        if let Some(pk_id_str) = self.key.as_str().strip_prefix(MEMBER_RECORD_PREFIX)
            && self.value.as_str().contains("BEGIN AGE ENCRYPTED FILE")
            && let Ok(auth_id) = AuthKeyId::parse(pk_id_str)
        {
            return Ok(VaultMetaRecordV1::Member(auth_id, self.value.clone()));
        }
        if crate::AuthKeyId::is_valid(self.key.as_str())
            && let Ok(envelopes) = AuthEnvelopes::parse(self.value.as_str())
            && let Ok(auth_id) = AuthKeyId::parse(self.key.as_str())
        {
            return Ok(VaultMetaRecordV1::Auth(auth_id, envelopes));
        }
        Ok(VaultMetaRecordV1::Secret(
            self.key.clone(),
            match self.secret_type {
                RecordTypeDeclarationV1::Secret(kind) => kind,
                RecordTypeDeclarationV1::Undeclared => SecretType::SecureNote,
            },
            self.value.clone(),
        ))
    }
}

impl VaultMetaRecordV1 {
    /// Wire-boundary encoding back to the shared `StoredSecretRecord` shape.
    pub fn to_stored(&self) -> MultiDeviceResult<StoredSecretRecord> {
        Ok(match self {
            Self::Secret(id, secret_type, payload) => StoredSecretRecord {
                key: id.clone(),
                secret_type: RecordTypeDeclarationV1::Secret(*secret_type),
                value: payload.clone(),
            },
            Self::Auth(auth_id, envelopes) => StoredSecretRecord {
                key: SecretId::from_vault_record(auth_id.as_str()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from_trusted(
                    serde_json::to_string(envelopes)
                        .map_err(MultiDeviceError::AuthEnvelopesSerialize)?,
                ),
            },
            Self::Join(_, join) => StoredSecretRecord {
                key: SecretId::from_vault_record(join.device_id.as_str()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from_trusted(
                    serde_json::to_string(join).map_err(MultiDeviceError::JoinRequestSerialize)?,
                ),
            },
            Self::Member(auth_id, payload) => StoredSecretRecord {
                key: SecretId::from_vault_record(&auth_id.member_record_key()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: payload.clone(),
            },
            Self::SentinelShare(device_id, share) => StoredSecretRecord {
                key: SecretId::from_vault_record(&DeviceId::sentinel_share_record_key(device_id)),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from_trusted(
                    serde_json::to_string(share)
                        .map_err(MultiDeviceError::SentinelShareSerialize)?,
                ),
            },
        })
    }
}

/// Typed replacement for the flat `armored: HashMap<String, String>` meta cache:
/// one bucket per record kind instead of four implicit kinds sharing one map.
///
/// Built from / flattened back to `StoredSecretRecord` rows at the wire
/// boundary via [`VaultMetaState::from_stored_records`] /
/// [`VaultMetaState::to_stored_records`] so on-disk YAML shape is
/// unaffected — this type only changes how the meta cache is held and
/// mutated in memory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultMetaState {
    pub secrets: HashMap<SecretId, (SecretType, StoredRecordPayload)>,
    pub auth: HashMap<AuthKeyId, AuthEnvelopes>,
    pub joins: HashMap<DeviceId, JoinRequest>,
    pub members: HashMap<AuthKeyId, StoredRecordPayload>,
    /// Live enrolled devices reconstructed from `JoinApproved` events.
    /// Encrypted `members:` rows are not replayed by event projection.
    pub enrolled_devices: HashMap<DeviceId, JoinRequest>,
    pub sentinel_shares: HashMap<DeviceId, SentinelShareEnvelope>,
    pub sentinel_participants: HashMap<DeviceId, SentinelParticipantEntry>,
}

impl VaultMetaState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
            && self.auth.is_empty()
            && self.joins.is_empty()
            && self.members.is_empty()
            && self.enrolled_devices.is_empty()
            && self.sentinel_shares.is_empty()
            && self.sentinel_participants.is_empty()
    }

    pub fn from_stored_records(records: &[StoredSecretRecord]) -> MultiDeviceResult<Self> {
        let mut state = Self::default();
        for record in records {
            state.apply_record(record)?;
        }
        Ok(state)
    }

    /// Insert or overwrite whichever bucket `record` classifies into.
    pub fn apply_record(&mut self, record: &StoredSecretRecord) -> MultiDeviceResult<()> {
        match (record).classify()? {
            VaultMetaRecord::Secret(id, secret_type, payload) => {
                self.secrets.insert(id, (secret_type, payload));
            }
            VaultMetaRecord::Auth(auth_id, envelopes) => {
                self.auth.insert(auth_id, envelopes);
            }
            VaultMetaRecord::Join(device_id, join) => {
                self.joins.insert(device_id, join);
            }
            VaultMetaRecord::Member(auth_id, payload) => {
                self.members.insert(auth_id, payload);
            }
            VaultMetaRecord::SentinelShare(device_id, share) => {
                self.sentinel_shares.insert(device_id, share);
            }
        }
        Ok(())
    }

    /// Replace the encrypted member roster rows in this typed metadata state.
    pub fn replace_member_records(
        &mut self,
        member_records: &[StoredSecretRecord],
    ) -> MultiDeviceResult<()> {
        let mut members = self.members.clone();
        members.clear();
        for record in member_records {
            if let VaultMetaRecord::Member(auth_id, payload) = (record).classify()? {
                members.insert(auth_id, payload);
            }
        }
        self.members = members;
        Ok(())
    }

    /// Remove whichever bucket a raw on-disk key refers to (join rows are
    /// removed by device id; everything else by its own key encoding).
    pub fn remove_key(&mut self, key: &str) {
        if let Ok(device_id) = DeviceId::parse(key) {
            self.joins.remove(&device_id);
        }
        if let Some(pk_id_str) = key.strip_prefix(MEMBER_RECORD_PREFIX)
            && let Ok(auth_id) = AuthKeyId::parse(pk_id_str)
        {
            self.members.remove(&auth_id);
        }
        if let Ok(auth_id) = AuthKeyId::parse(key) {
            self.auth.remove(&auth_id);
        }
        if let Some(device_id_str) = key.strip_prefix(SENTINEL_SHARE_RECORD_PREFIX)
            && let Ok(device_id) = DeviceId::parse(device_id_str)
        {
            self.sentinel_shares.remove(&device_id);
        }
        self.secrets.remove(&SecretId::from_vault_record(key));
    }

    #[must_use]
    pub fn to_stored_records(&self) -> Vec<StoredSecretRecord> {
        let mut records = Vec::with_capacity(
            self.secrets.len()
                + self.auth.len()
                + self.joins.len()
                + self.members.len()
                + self.sentinel_shares.len(),
        );
        for (id, (secret_type, payload)) in &self.secrets {
            records.push(StoredSecretRecord {
                key: id.clone(),
                secret_type: RecordTypeDeclarationV1::Secret(*secret_type),
                value: payload.clone(),
            });
        }
        for (auth_id, envelopes) in &self.auth {
            if let Ok(record) =
                VaultMetaRecord::Auth(auth_id.clone(), envelopes.clone()).to_stored()
            {
                records.push(record);
            }
        }
        for join in self.joins.values() {
            if let Ok(record) =
                VaultMetaRecord::Join(join.device_id.clone(), join.clone()).to_stored()
            {
                records.push(record);
            }
        }
        for (auth_id, payload) in &self.members {
            records.push(StoredSecretRecord {
                key: SecretId::from_vault_record(&auth_id.member_record_key()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: payload.clone(),
            });
        }
        for (device_id, share) in &self.sentinel_shares {
            if let Ok(record) =
                VaultMetaRecord::SentinelShare(device_id.clone(), share.clone()).to_stored()
            {
                records.push(record);
            }
        }
        records.sort_by(|a, b| a.key.as_str().cmp(b.key.as_str()));
        records
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JoinRequest {
    pub device_id: DeviceId,
    pub public_key: DevicePublicKey,
    #[serde(default, skip_serializing_if = "DeviceSigningPublicKey::is_empty")]
    pub signing_public_key: crate::DeviceSigningPublicKeyV1,
    pub requested_at: String,
}

/// Installation-local age PQ app key used to unwrap vault DEK envelopes.
///
/// Historical name was `DeviceIdentity`. New code must use [`AppKey`].
#[derive(Clone)]
pub struct AppKey {
    identity: Identity,
    app_id: AppId,
}

/// Migration alias for [`AppKey`].
pub type DeviceIdentity = AppKey;

impl AppKey {
    pub fn generate() -> MultiDeviceResult<Self> {
        let identity = Identity::generate();
        let app_id = super::key_actions::AppKeyDerivation::app_id(&identity.to_public());
        Ok(Self { identity, app_id })
    }

    pub fn from_secret_str(secret: &DeviceIdentitySecret) -> MultiDeviceResult<Self> {
        let identity = secret
            .as_str()
            .parse::<Identity>()
            .map_err(|e| MultiDeviceError::InvalidDeviceIdentity(e.to_string()))?;
        let app_id = super::key_actions::AppKeyDerivation::app_id(&identity.to_public());
        Ok(Self { identity, app_id })
    }

    #[must_use]
    pub fn app_id(&self) -> &AppId {
        &self.app_id
    }

    /// Migration alias for [`AppKey::app_id`].
    #[must_use]
    pub fn device_id(&self) -> &AppId {
        self.app_id()
    }

    #[must_use]
    pub fn public_key(&self) -> DevicePublicKey {
        DevicePublicKey::from_trusted(self.identity.to_public().to_string())
    }

    #[must_use]
    pub fn secret_string(&self) -> DeviceIdentitySecret {
        DeviceIdentitySecret::from_identity(&self.identity)
    }

    #[must_use]
    pub fn auth_id(&self) -> AuthKeyId {
        super::key_actions::AppKeyDerivation::auth_id(&self.identity.to_public())
    }

    pub fn decrypt_envelope(
        &self,
        envelope: &AgeArmoredCiphertext,
    ) -> MultiDeviceResult<SymmetricKey> {
        let plaintext = Self::open_identity_bytes(envelope, &self.identity)?;
        SymmetricKey::try_from(plaintext.into_inner()).map_err(MultiDeviceError::Validation)
    }

    /// Seal an arbitrary UTF-8 string to this device's own public key so only
    /// this device (holding the matching identity secret) can open it later.
    /// Used to keep sync-provider credentials encrypted at rest in `IndexedDB`.
    pub fn seal_utf8(&self, plaintext: &str) -> MultiDeviceResult<AgeArmoredCiphertext> {
        Self::seal_recipient_bytes(plaintext.as_bytes(), &self.identity.to_public())
    }

    /// Open a string previously sealed with [`AppKey::seal_utf8`].
    pub fn open_utf8(
        &self,
        ciphertext: &AgeArmoredCiphertext,
    ) -> MultiDeviceResult<crate::DecryptedPlaintext> {
        Self::open_identity_bytes(ciphertext, &self.identity)
    }

    /// Open bytes sealed to this device's public key; sibling modules decode them.
    pub(super) fn open_sealed_bytes(
        &self,
        ciphertext: &AgeArmoredCiphertext,
    ) -> MultiDeviceResult<zeroize::Zeroizing<Vec<u8>>> {
        Self::open_identity_raw_bytes(ciphertext, &self.identity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JoinRequestIssuance;

    #[test]
    fn sealed_text_is_redacted_and_invalid_utf8_does_not_echo_plaintext() -> anyhow::Result<()> {
        let key = AppKey::generate()?;
        let marker = "private-test-marker";
        let mut opened = key.open_utf8(&key.seal_utf8(marker)?)?;
        assert_eq!(opened.as_str().cmp(marker), std::cmp::Ordering::Equal);
        assert!(!format!("{opened:?}").contains(marker));
        opened.zeroize_plaintext();
        assert!(opened.as_str().is_empty());
        let invalid = key.public_key().seal_bytes(b"private-test-marker\xff")?;
        let Err(error) = key.open_utf8(&invalid) else {
            anyhow::bail!("invalid UTF-8 was admitted");
        };
        assert!(!format!("{error:?} {error}").contains(marker));
        Ok(())
    }

    #[test]
    fn vault_key_storage_rejects_marker_only_envelopes() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let row = app.auth_record(&SymmetricKey::generate()?, &SymmetricKey::generate()?)?;
        assert!(row.is_protected_for_storage());
        let VaultMetaRecord::Auth(id, mut envelopes) = row.classify()? else {
            anyhow::bail!("expected auth row");
        };
        envelopes.secrets_key =
            AgeArmoredCiphertext::from_trusted("BEGIN AGE ENCRYPTED FILE".to_owned());
        let malformed = VaultMetaRecord::Auth(id, envelopes).to_stored()?;
        assert!(!malformed.is_protected_for_storage());
        Ok(())
    }

    #[test]
    fn migrating_a_join_preserves_the_device_signer_and_stored_row() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let signer = DeviceSigningPublicKey::parse(&"ab".repeat(32))?;
        let row =
            JoinRequestIssuance::with_signing_key(&app, "2026-06-21T00:00:00Z", &signer).issue()?;
        assert!(row.is_protected_for_storage());
        let mut mislabeled = row.clone();
        mislabeled.secret_type = RecordTypeDeclarationV1::Secret(SecretType::Login);
        assert!(!mislabeled.is_protected_for_storage());
        let current = row.classify()?;
        let VaultMetaRecord::Join(_, request) = &current else {
            anyhow::bail!("expected a join request");
        };
        assert_eq!(request.signing_public_key, signer);
        assert_eq!(&JoinRequest::parse_json(row.value.as_str())?, request);
        assert_eq!(current.to_stored()?, row);
        Ok(())
    }
}
