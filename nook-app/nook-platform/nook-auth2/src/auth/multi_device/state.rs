use super::{
    AgeArmoredCiphertext, AuthEnvelopes, Deserialize, DeviceIdentitySecret, DevicePublicKey,
    DeviceSigningPublicKey, SENTINEL_SHARE_RECORD_PREFIX, SecretId, SecretType,
    SentinelShareEnvelope, Serialize, StoredRecordPayload, StoredSecretRecord, SymmetricKey,
};
use crate::MemberLabelState;
use crate::errors::{MultiDeviceError, MultiDeviceResult};
use crate::{AppId, AuthKeyId};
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
    pub enrolled_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultMember {
    pub auth_id: AuthKeyId,
    pub device_id: AppId,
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
    pub device_id: AppId,
    pub encryption_public_key: DevicePublicKey,
    pub signing_public_key: DeviceSigningPublicKey,
    pub label: String,
    pub enrolled_at: String,
}

/// Single classification site for the record kinds that share the
/// `StoredSecretRecord { key, secret_type, value }` wire shape.
///
/// `VaultMetaRecord::try_from` decodes this outcome once. Consumers select
/// the typed variant rather than probing the raw record with boolean helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultMetaRecordV2 {
    /// A user-visible secret: id, its declared type, and the age-armored ciphertext.
    Secret(SecretId, crate::SecretTypeV1, StoredRecordPayload),
    /// This device's (or another enrolled device's) auth envelope pair.
    Auth(AuthKeyId, AuthEnvelopes),
    /// A pending join request awaiting approval.
    Join(AppId, JoinRequest),
    /// A roster entry, still encrypted with `members_key`.
    Member(AuthKeyId, StoredRecordPayload),
    /// A threshold share of the vault key bundle, encrypted to one device.
    SentinelShare(AppId, SentinelShareEnvelope),
}

pub type VaultMetaRecord = Current<VaultMetaRecordVersions>;

impl Versioned for VaultMetaRecordV2 {
    type Family = VaultMetaRecordVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub enum VaultMetaRecordVersions {
    V2(VaultMetaRecordV2),
}

impl VersionFamily for VaultMetaRecordVersions {
    type Current = VaultMetaRecordV2;
    const ID: ObjectId = ObjectId::VaultMetaRecord;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(record) = self;
        match record {
            VaultMetaRecordV2::Secret(id, kind, payload) => {
                VaultMetaRecord::Secret(id, SecretTypeVersions::V1(kind).curr(), payload)
            }
            VaultMetaRecordV2::Join(..)
            | VaultMetaRecordV2::Auth(..)
            | VaultMetaRecordV2::Member(..)
            | VaultMetaRecordV2::SentinelShare(..) => record,
        }
    }
}

impl StoredSecretRecord {
    /// Check stored payload framing without claiming to authenticate any ciphertext.
    #[must_use]
    pub fn is_protected_for_storage(&self) -> bool {
        let Ok(record) = VaultMetaRecord::try_from(self) else {
            return false;
        };
        match record {
            VaultMetaRecord::Member(_, payload) | VaultMetaRecord::Secret(_, _, payload) => {
                AgeArmoredCiphertext::is_armored(payload.as_str())
            }
            VaultMetaRecord::Join(..) => true,
            VaultMetaRecord::Auth(_, envelopes) => {
                AgeArmoredCiphertext::is_recipient_envelope(envelopes.secrets_key.as_str())
                    && AgeArmoredCiphertext::is_recipient_envelope(envelopes.members_key.as_str())
            }
            VaultMetaRecord::SentinelShare(_, share) => {
                AgeArmoredCiphertext::is_recipient_envelope(share.ciphertext.as_str())
            }
        }
    }
}

impl TryFrom<&StoredSecretRecord> for VaultMetaRecordV2 {
    type Error = MultiDeviceError;

    fn try_from(record: &StoredSecretRecord) -> MultiDeviceResult<Self> {
        Ok(VaultMetaRecordVersions::try_from(record)?.curr())
    }
}

impl TryFrom<&StoredSecretRecord> for VaultMetaRecordVersions {
    type Error = MultiDeviceError;

    fn try_from(record: &StoredSecretRecord) -> MultiDeviceResult<Self> {
        use crate::ids::VaultMetadataKey;
        if let RecordTypeDeclarationV1::Secret(kind) = record.secret_type {
            let id = crate::UserSecretId::try_from(record.key.clone())?;
            return Ok(Self::V2(VaultMetaRecordV2::Secret(
                id.into(),
                kind,
                record.value.clone(),
            )));
        }
        Ok(Self::V2(match VaultMetadataKey::try_from(&record.key)? {
            VaultMetadataKey::SentinelShare(id) => VaultMetaRecordV2::SentinelShare(
                id,
                SentinelShareEnvelope::try_from(&record.value)?,
            ),
            VaultMetadataKey::Member(id) => VaultMetaRecordV2::Member(id, record.value.clone()),
            VaultMetadataKey::Auth(id) => {
                VaultMetaRecordV2::Auth(id, AuthEnvelopes::try_from(&record.value)?)
            }
            VaultMetadataKey::Join(id) => {
                let join = JoinRequest::try_from(&record.value)?;
                if join.device_id != id {
                    return Err(MultiDeviceError::InvalidMemberId);
                }
                VaultMetaRecordV2::Join(id, join)
            }
        }))
    }
}

/// Encode a typed record into its storage representation.
impl TryFrom<VaultMetaRecordV2> for StoredSecretRecord {
    type Error = MultiDeviceError;

    fn try_from(record: VaultMetaRecordV2) -> MultiDeviceResult<Self> {
        Ok(match record {
            VaultMetaRecordV2::Secret(id, secret_type, payload) => Self {
                key: id,
                secret_type: RecordTypeDeclarationV1::Secret(secret_type),
                value: payload,
            },
            VaultMetaRecordV2::Auth(auth_id, envelopes) => Self {
                key: SecretId::from(auth_id),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from(
                    serde_json::to_string(&envelopes)
                        .map_err(|error| MultiDeviceError::AuthEnvelopesSerialize(error.into()))?,
                ),
            },
            VaultMetaRecordV2::Join(id, join) => {
                join.validate()?;
                if id != join.device_id {
                    return Err(MultiDeviceError::InvalidMemberId);
                }
                Self {
                    key: SecretId::from(&join.device_id),
                    secret_type: RecordTypeDeclarationV1::Undeclared,
                    value: StoredRecordPayload::from(
                        serde_json::to_string(&join)
                            .map_err(MultiDeviceError::JoinRequestSerialize)?,
                    ),
                }
            }
            VaultMetaRecordV2::Member(auth_id, payload) => Self {
                key: SecretId::from_vault_record(&auth_id.member_record_key()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: payload,
            },
            VaultMetaRecordV2::SentinelShare(device_id, share) => Self {
                key: SecretId::from_vault_record(&AppId::sentinel_share_record_key(&device_id)),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: StoredRecordPayload::from(
                    serde_json::to_string(&share)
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
/// boundary via [`VaultMetaState::try_from`] /
/// [`VaultMetaState::to_stored_records`] so on-disk YAML shape is
/// unaffected — this type only changes how the meta cache is held and
/// mutated in memory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultMetaState {
    pub secrets: HashMap<SecretId, (SecretType, StoredRecordPayload)>,
    pub auth: HashMap<AuthKeyId, AuthEnvelopes>,
    pub joins: HashMap<AppId, JoinRequest>,
    pub members: HashMap<AuthKeyId, StoredRecordPayload>,
    /// Live enrolled devices reconstructed from `JoinApproved` events.
    /// Encrypted `members:` rows are not replayed by event projection.
    pub enrolled_devices: HashMap<AppId, JoinRequest>,
    pub sentinel_shares: HashMap<AppId, SentinelShareEnvelope>,
    pub sentinel_participants: HashMap<AppId, SentinelParticipantEntry>,
}

/// All rows have been classified before the encrypted roster can be replaced.
pub(super) struct CheckedMemberRecords {
    members: HashMap<AuthKeyId, StoredRecordPayload>,
}

impl TryFrom<&[StoredSecretRecord]> for CheckedMemberRecords {
    type Error = MultiDeviceError;

    fn try_from(records: &[StoredSecretRecord]) -> MultiDeviceResult<Self> {
        let mut members = HashMap::new();
        for record in records {
            if let VaultMetaRecord::Member(auth_id, payload) = VaultMetaRecord::try_from(record)? {
                members.insert(auth_id, payload);
            }
        }
        Ok(Self { members })
    }
}

impl CheckedMemberRecords {
    pub(super) fn install(self, state: &mut VaultMetaState) {
        state.members = self.members;
    }
}

impl TryFrom<&[StoredSecretRecord]> for VaultMetaState {
    type Error = MultiDeviceError;

    fn try_from(records: &[StoredSecretRecord]) -> MultiDeviceResult<Self> {
        let mut state = Self::default();
        for record in records {
            state.apply_record(record)?;
        }
        Ok(state)
    }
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

    /// Insert or overwrite whichever bucket `record` classifies into.
    pub fn apply_record(&mut self, record: &StoredSecretRecord) -> MultiDeviceResult<()> {
        match VaultMetaRecord::try_from(record)? {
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
        CheckedMemberRecords::try_from(member_records)?.install(self);
        Ok(())
    }

    /// Remove whichever bucket a raw on-disk key refers to (join rows are
    /// removed by device id; everything else by its own key encoding).
    pub fn remove_key(&mut self, key: &str) {
        if let Ok(device_id) = AppId::parse(key) {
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
            && let Ok(device_id) = AppId::parse(device_id_str)
        {
            self.sentinel_shares.remove(&device_id);
        }
        self.secrets.remove(&SecretId::from_vault_record(key));
    }

    /// A rejected row fails the whole snapshot to prevent silent data loss.
    pub fn to_stored_records(&self) -> MultiDeviceResult<Vec<StoredSecretRecord>> {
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
            records.push(StoredSecretRecord::try_from(VaultMetaRecord::Auth(
                auth_id.clone(),
                envelopes.clone(),
            ))?);
        }
        for join in self.joins.values() {
            records.push(StoredSecretRecord::try_from(VaultMetaRecord::Join(
                join.device_id.clone(),
                join.clone(),
            ))?);
        }
        for (auth_id, payload) in &self.members {
            records.push(StoredSecretRecord {
                key: SecretId::from_vault_record(&auth_id.member_record_key()),
                secret_type: RecordTypeDeclarationV1::Undeclared,
                value: payload.clone(),
            });
        }
        for (device_id, share) in &self.sentinel_shares {
            records.push(StoredSecretRecord::try_from(
                VaultMetaRecord::SentinelShare(device_id.clone(), share.clone()),
            )?);
        }
        records.sort_by(|a, b| a.key.as_str().cmp(b.key.as_str()));
        Ok(records)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JoinRequest {
    pub device_id: AppId,
    pub public_key: DevicePublicKey,
    pub signing_public_key: crate::DeviceSigningPublicKeyV1,
    pub requested_at: String,
}

/// Installation-local age PQ app key used to unwrap vault DEK envelopes.
#[derive(Clone)]
pub struct AppKey {
    identity: Identity,
    app_id: AppId,
}

impl AppKey {
    pub(crate) fn derive_app_id(identity: Identity) -> Self {
        let app_id = super::key_actions::AppKeyDerivation::app_id(&identity.to_public());
        Self { identity, app_id }
    }

    #[must_use]
    pub fn generate() -> Self {
        Self::derive_app_id(Identity::generate())
    }

    #[must_use]
    pub fn app_id(&self) -> &AppId {
        &self.app_id
    }

    #[must_use]
    pub fn public_key(&self) -> DevicePublicKey {
        self.identity.to_public().into()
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
        SymmetricKey::try_from(plaintext).map_err(MultiDeviceError::Validation)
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
    use crate::{JoinRequestIssuance, SymmetricKeyError, ValidationError};
    use std::cmp::Ordering;
    use std::error::Error;
    use std::str::Utf8Error;

    #[test]
    fn sealed_text_is_redacted_and_invalid_utf8_does_not_echo_plaintext() -> anyhow::Result<()> {
        let key = AppKey::generate();
        let marker = "private-test-marker";
        let envelope = key.seal_utf8(marker)?;
        assert!(matches!(
            key.decrypt_envelope(&envelope),
            Err(MultiDeviceError::Validation(
                ValidationError::SymmetricKeyInvalid(SymmetricKeyError::Encoding)
            ))
        ));
        let mut opened = key.open_utf8(&envelope)?;
        assert_eq!(opened.as_str().cmp(marker), Ordering::Equal);
        assert!(!format!("{opened:?}").contains(marker));
        opened.zeroize_plaintext();
        assert!(opened.as_str().is_empty());
        let invalid = key.public_key().seal_bytes(b"private-test-marker\xff")?;
        let Err(error) = key.open_utf8(&invalid) else {
            anyhow::bail!("invalid UTF-8 was admitted");
        };
        let cause = error
            .source()
            .and_then(Error::source)
            .and_then(Error::source)
            .and_then(|failure| failure.downcast_ref::<Utf8Error>())
            .ok_or_else(|| anyhow::anyhow!("missing UTF-8 validation error"))?;
        assert_eq!(cause.valid_up_to(), marker.len());
        assert!(!format!("{error:?} {error} {cause:?} {cause}").contains(marker));
        Ok(())
    }

    #[test]
    fn vault_key_storage_rejects_marker_only_envelopes() -> anyhow::Result<()> {
        let app = AppKey::generate();
        let row = app.auth_record(&SymmetricKey::generate()?, &SymmetricKey::generate()?)?;
        assert!(row.is_protected_for_storage());
        let VaultMetaRecord::Auth(id, mut envelopes) = VaultMetaRecord::try_from(&row)? else {
            anyhow::bail!("expected auth row");
        };
        envelopes.secrets_key =
            AgeArmoredCiphertext::from_trusted("BEGIN AGE ENCRYPTED FILE".to_owned());
        let malformed = StoredSecretRecord::try_from(VaultMetaRecord::Auth(id, envelopes))?;
        assert!(!malformed.is_protected_for_storage());
        Ok(())
    }

    #[test]
    fn invalid_join_rejects_the_snapshot_instead_of_omitting_its_row() -> anyhow::Result<()> {
        let app = AppKey::generate();
        let auth = app.auth_record(&SymmetricKey::generate()?, &SymmetricKey::generate()?)?;
        let signer = DeviceSigningPublicKey::parse(&"ab".repeat(32))?;
        let join =
            JoinRequestIssuance::with_signing_key(&app, "2026-06-21T00:00:00Z", &signer).issue()?;
        let mut state = VaultMetaState::try_from([auth, join].as_slice())?;
        assert_eq!(state.to_stored_records()?.len(), 2);
        state
            .joins
            .get_mut(app.app_id())
            .ok_or_else(|| anyhow::anyhow!("missing join"))?
            .signing_public_key = DeviceSigningPublicKey::Unavailable;
        assert!(matches!(
            state.to_stored_records(),
            Err(MultiDeviceError::Validation(
                ValidationError::DeviceSigningPublicKeyInvalid
            ))
        ));
        Ok(())
    }

    #[test]
    fn projecting_a_join_preserves_the_device_signer_and_stored_row() -> anyhow::Result<()> {
        let app = AppKey::generate();
        let signer = DeviceSigningPublicKey::parse(&"ab".repeat(32))?;
        let row =
            JoinRequestIssuance::with_signing_key(&app, "2026-06-21T00:00:00Z", &signer).issue()?;
        assert!(row.is_protected_for_storage());
        let mut mislabeled = row.clone();
        mislabeled.secret_type = RecordTypeDeclarationV1::Secret(SecretType::Login);
        assert!(!mislabeled.is_protected_for_storage());
        let current = VaultMetaRecord::try_from(&row)?;
        let VaultMetaRecord::Join(_, request) = &current else {
            anyhow::bail!("expected a join request");
        };
        assert_eq!(request.signing_public_key, signer);
        assert_eq!(&JoinRequest::try_from(&row.value)?, request);
        let other = AppKey::generate();
        let mismatched = StoredSecretRecord {
            key: SecretId::from(other.app_id()),
            ..row.clone()
        };
        assert!(matches!(
            VaultMetaRecord::try_from(&mismatched),
            Err(MultiDeviceError::InvalidMemberId)
        ));
        assert_eq!(StoredSecretRecord::try_from(current)?, row);
        Ok(())
    }
}
