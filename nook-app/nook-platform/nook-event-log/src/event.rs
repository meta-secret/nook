//! Vault event envelope, typed domain operations, and signing helpers.

use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::RecordTypeDeclarationV1;
use nook_auth2::multi_device_api::{AuthEnvelopes, JoinRequest, JoinedVault};
use std::{fmt, str};

#[cfg(test)]
use crate::EpochMetadataState;
use crate::canonical::{Ed25519Signature, EventId};
use crate::signing::SigningIdentity;
use crate::{CanonicalEventBodyBytes, EventError, EventResult, EventStorageBytes};
use crate::{EpochMetadataStateV2, EpochVaultNameV1};
use crate::{SecretFingerprint, SentinelShareVersion};
use ed25519_dalek::{SigningKey, VerifyingKey};
#[cfg(test)]
use nook_auth2::StoredRecordPayload;
use nook_auth2::{
    AgeArmoredCiphertext, AppId, AuthKeyId, DevicePublicKey, DeviceSigningPublicKey,
    DeviceSigningPublicKeyV1, IsoTimestamp, MemberLabel, OpaqueCiphertext,
    SENTINEL_SHARE_RECORD_PREFIX, SecretId, SecretType, SecretTypeV1, SentinelParticipantCount,
    SentinelShareIndex, SentinelThreshold, Sha256Hex, StoreId, StoredSecretRecord,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// Supported `schema_version` values on the event wire.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[serde(transparent)]
pub struct VaultEventSchemaVersion(u32);

impl VaultEventSchemaVersion {
    pub const CHANGE_HISTORY: &'static str = include_str!("../format-history/vault-event.json");

    /// Independently declared semantic version of the current writer contract.
    pub const SCHEMA_SEMVER: Version = Version::new(3, 0, 0);

    pub const V3: Self = Self(3);
    pub const CURRENT: Self = Self::V3;

    #[must_use]
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::CURRENT)
    }

    fn require_supported(self) -> EventResult<()> {
        match self {
            version if version.is_supported() => Ok(()),
            version => Err(EventError::UnsupportedSchemaVersion { version }),
        }
    }
}

impl From<VaultEventSchemaVersion> for u32 {
    fn from(value: VaultEventSchemaVersion) -> Self {
        value.0
    }
}

impl fmt::Display for VaultEventSchemaVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Encrypted secret payload embedded in an event operation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
pub struct EncryptedSecretPayload {
    pub id: SecretId,
    #[serde(rename = "type")]
    #[tsify(type = "SecretTypeWire")]
    pub secret_type: SecretTypeV1,
    pub ciphertext: OpaqueCiphertext,
    pub identity_fingerprint: SecretFingerprint,
    pub fingerprint: SecretFingerprint,
}

impl EncryptedSecretPayload {
    #[must_use]
    pub fn from_armored(
        id: &SecretId,
        secret_type: SecretType,
        ciphertext: &str,
        identity_fingerprint: SecretFingerprint,
        fingerprint: SecretFingerprint,
    ) -> Self {
        Self {
            id: id.clone(),
            secret_type,
            ciphertext: OpaqueCiphertext::from(ciphertext.to_owned()),
            identity_fingerprint,
            fingerprint,
        }
    }
}

impl From<EncryptedSecretPayload> for StoredSecretRecord {
    fn from(secret: EncryptedSecretPayload) -> Self {
        Self {
            key: secret.id,
            secret_type: RecordTypeDeclarationV1::Secret(secret.secret_type),
            value: secret.ciphertext.into(),
        }
    }
}

impl From<&EncryptedSecretPayload> for StoredSecretRecord {
    fn from(secret: &EncryptedSecretPayload) -> Self {
        Self {
            key: secret.id.clone(),
            secret_type: RecordTypeDeclarationV1::Secret(secret.secret_type),
            value: secret.ciphertext.clone().into(),
        }
    }
}

/// One sentinel share encrypted to a participant device, recorded in the event log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[serde(rename_all = "snake_case")]
pub struct SentinelShareIssuedPayload {
    pub device_id: AppId,
    pub version: SentinelShareVersion,
    pub threshold: SentinelThreshold,
    pub required_participants: SentinelParticipantCount,
    pub share_index: SentinelShareIndex,
    pub ciphertext: AgeArmoredCiphertext,
}

/// Atomic domain operations recorded in the immutable event log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[tsify(rename = "VaultOperation")]
pub enum VaultOperationV2 {
    VaultImported {
        source_content_hash: Sha256Hex,
        secrets: Vec<EncryptedSecretPayload>,
    },
    SecretCreated {
        secret: EncryptedSecretPayload,
    },
    SecretDeleted {
        secret_id: SecretId,
    },
    SecretReplaced {
        old_id: SecretId,
        new_secret: EncryptedSecretPayload,
    },
    SecretConflictResolved {
        old_id: SecretId,
        chosen_secret_id: SecretId,
        rejected_secret_ids: Vec<SecretId>,
    },
    JoinRequested {
        device_id: AppId,
        encryption_public_key: DevicePublicKey,
        #[tsify(type = "DeviceSigningPublicKey")]
        signing_public_key: DeviceSigningPublicKeyV1,
        label: MemberLabel,
    },
    JoinApproved {
        device_id: AppId,
        encryption_public_key: DevicePublicKey,
        #[tsify(type = "DeviceSigningPublicKey")]
        signing_public_key: DeviceSigningPublicKeyV1,
        label: MemberLabel,
        secrets_key_ciphertext: AgeArmoredCiphertext,
        members_key_ciphertext: AgeArmoredCiphertext,
    },
    /// Sentinel participant enrolled without a full per-device vault-key envelope.
    ///
    /// Used when `vault_type=sentinel`: the joiner is added to the roster, but
    /// vault keys remain threshold-shared rather than encrypted in full to
    /// each device.
    SentinelParticipantEnrolled {
        device_id: AppId,
        encryption_public_key: DevicePublicKey,
        #[tsify(type = "DeviceSigningPublicKey")]
        signing_public_key: DeviceSigningPublicKeyV1,
        label: MemberLabel,
    },
    /// Threshold shares of the vault key bundle, each encrypted to one device.
    SentinelSharesIssued {
        shares: Vec<SentinelShareIssuedPayload>,
    },
    JoinDenied {
        device_id: AppId,
    },
    MemberRenamed {
        device_id: AppId,
        label: MemberLabel,
    },
    DeviceRevoked {
        device_id: AppId,
    },
    VaultCleared,
    /// The vault's display name under `secrets_key`; the last in topological order wins.
    VaultNamed {
        name: OpaqueCiphertext,
    },
    EpochCheckpoint {
        secrets: Vec<EncryptedSecretPayload>,
        members_checkpoint_hash: Sha256Hex,
        #[tsify(type = "StoredSecretRecord[]")]
        rotated_meta_records: EpochMetadataStateV2,
        #[serde(
            default,
            skip_serializing_if = "crate::EpochVaultName::is_unnamed",
            serialize_with = "crate::EpochVaultName::serialize_epoch_vault_name"
        )]
        #[tsify(type = "string", optional)]
        vault_name: EpochVaultNameV1,
    },
}

pub type VaultOperation = Current<VaultOperationVersions>;

/// Consume the receipt before any further metadata change. The signed
/// operation uses the exact applicant and both committed envelopes.
impl From<JoinedVault<'_>> for VaultOperationV2 {
    fn from(approved: JoinedVault<'_>) -> Self {
        let request: &JoinRequest = (&approved).into();
        let envelopes: &AuthEnvelopes = (&approved).into();
        let label: &MemberLabel = (&approved).into();
        Self::JoinApproved {
            device_id: request.device_id.clone(),
            encryption_public_key: request.public_key.clone(),
            signing_public_key: request.signing_public_key.clone(),
            label: label.clone(),
            secrets_key_ciphertext: envelopes.secrets_key.clone(),
            members_key_ciphertext: envelopes.members_key.clone(),
        }
    }
}

impl Versioned for VaultOperationV2 {
    type Family = VaultOperationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub enum VaultOperationVersions {
    V2(VaultOperationV2),
}

impl VersionFamily for VaultOperationVersions {
    const ID: ObjectId = ObjectId::VaultOperation;
    type Current = VaultOperationV2;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(operation) = self;
        operation.migrate_children()
    }
}

impl VaultOperationV2 {
    /// Whether immutable operation history proves Sentinel architecture.
    pub(crate) fn is_sentinel_architecture_evidence(&self) -> bool {
        match self {
            Self::SentinelParticipantEnrolled { .. } | Self::SentinelSharesIssued { .. } => true,
            Self::EpochCheckpoint {
                rotated_meta_records,
                ..
            } => rotated_meta_records.records().iter().any(|record| {
                record
                    .key
                    .as_str()
                    .starts_with(SENTINEL_SHARE_RECORD_PREFIX)
            }),
            _ => false,
        }
    }
}

/// Signed event body (everything except the signature field).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[serde(rename_all = "snake_case")]
pub struct VaultEventBody {
    pub schema_version: VaultEventSchemaVersion,
    pub store_id: StoreId,
    pub actor_id: AuthKeyId,
    #[tsify(type = "DeviceSigningPublicKey")]
    pub actor_signing_public_key: DeviceSigningPublicKeyV1,
    pub parents: Vec<EventId>,
    pub created_at: IsoTimestamp,
    pub key_epoch: EventId,
    #[tsify(type = "VaultOperation[]")]
    pub operations: Vec<VaultOperationV2>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenesisImportContents {
    Other,
    Empty,
    Populated,
}
pub enum EpochCheckpointRequirement<'a> {
    NotRequired,
    SecurityRotationParent(&'a EventId),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityRotationTrigger {
    Other,
    DeviceRevoked,
}
impl VaultEventBody {
    #[must_use]
    pub fn genesis_import_contents(&self) -> GenesisImportContents {
        match self.operations.as_slice() {
            [VaultOperation::VaultImported { secrets, .. }] => {
                if secrets.is_empty() {
                    GenesisImportContents::Empty
                } else {
                    GenesisImportContents::Populated
                }
            }
            _ => GenesisImportContents::Other,
        }
    }
    #[must_use]
    pub fn security_rotation_trigger(&self) -> SecurityRotationTrigger {
        match self.operations.as_slice() {
            [VaultOperation::DeviceRevoked { .. }] => SecurityRotationTrigger::DeviceRevoked,
            _ => SecurityRotationTrigger::Other,
        }
    }
    pub fn epoch_checkpoint_requirement(&self) -> EventResult<EpochCheckpointRequirement<'_>> {
        let checkpoints = self
            .operations
            .iter()
            .filter(|op| matches!(op, VaultOperation::EpochCheckpoint { .. }))
            .count();
        if checkpoints == 0 {
            return Ok(EpochCheckpointRequirement::NotRequired);
        }
        if checkpoints != 1 || self.operations.len() != 1 {
            return Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::MultipleOperations,
            });
        }
        let [parent] = self.parents.as_slice() else {
            return Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::ParentCount,
            });
        };
        if self.key_epoch != *parent {
            return Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::EpochParentMismatch,
            });
        }
        Ok(EpochCheckpointRequirement::SecurityRotationParent(parent))
    }
}

impl VaultEventBody {
    pub fn to_canonical_value(&self) -> EventResult<Value> {
        let mut body = self.clone();
        body.parents
            .sort_by(|left, right| left.as_str().cmp(right.as_str()));
        // The generic canonical JSON writer is the signing wire boundary.
        let value = serde_json::to_value(&body).map_err(EventError::EventBodySerialize)?;
        Ok(CanonicalEventBodyBytes::canonical_value(&value))
    }

    pub fn to_canonical_bytes(&self) -> EventResult<CanonicalEventBodyBytes> {
        CanonicalEventBodyBytes::from_json(&self.to_canonical_value()?)
    }

    pub fn event_id(&self) -> EventResult<EventId> {
        Ok(EventId::from_body_bytes(&self.to_canonical_bytes()?))
    }
}

/// Full signed vault event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, tsify::Tsify)]
#[serde(rename_all = "snake_case")]
#[tsify(rename = "VaultEvent")]
pub struct VaultEventV2 {
    #[serde(flatten)]
    pub body: VaultEventBody,
    pub signature: Ed25519Signature,
}

pub type VaultEvent = Current<VaultEventVersions>;

impl Versioned for VaultEventV2 {
    type Family = VaultEventVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub enum VaultEventVersions {
    V2(VaultEventV2),
}

impl VersionFamily for VaultEventVersions {
    const ID: ObjectId = ObjectId::VaultEvent;
    type Current = VaultEventV2;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(mut event) = self;
        event.body = event.body.resolve_signed_fields();
        event
    }
}

/// Named values required by `VaultEvent::build_genesis_import_event`.
pub struct GenesisImportRequest<'a> {
    pub store_id: &'a StoreId,
    pub actor_id: &'a AuthKeyId,
    pub key_epoch: &'a EventId,
    pub payload: GenesisImportPayload,
    pub created_at: &'a IsoTimestamp,
    pub signing_key: &'a SigningKey,
}

impl VaultEventV2 {
    pub fn id(&self) -> EventResult<EventId> {
        self.body.event_id()
    }

    pub fn sign(body: VaultEventBody, signing_key: &SigningKey) -> EventResult<Self> {
        let body_bytes = body.to_canonical_bytes()?;
        let signature = Ed25519Signature::sign(&body_bytes, signing_key);
        Ok(Self { body, signature })
    }

    pub fn verify_signature(&self, verifying_key: &VerifyingKey) -> EventResult<()> {
        let body_bytes = self.body.to_canonical_bytes()?;
        self.signature.verify(&body_bytes, verifying_key)
    }

    pub fn validate_actor_signature(&self) -> EventResult<()> {
        let public_key = &self.body.actor_signing_public_key;
        if public_key.is_empty() {
            return Err(EventError::MissingActorSigningPublicKey);
        }
        let verifying_key =
            SigningIdentity::verifying_key_from_public_key_hex(public_key.as_str())?;
        let signing_key_actor_id = SigningIdentity::actor_id_for_verifying_key(&verifying_key)?;
        if signing_key_actor_id != self.body.actor_id {
            return Err(EventError::ActorSigningKeyMismatch {
                actor_id: self.body.actor_id.as_str().to_owned(),
                signing_key_actor_id: signing_key_actor_id.as_str().to_owned(),
            });
        }
        self.verify_signature(&verifying_key)
    }

    pub fn validate_envelope(&self, expected_store_id: &StoreId) -> EventResult<EventId> {
        self.body.schema_version.require_supported()?;
        if &self.body.store_id != expected_store_id {
            return Err(EventError::EventStoreIdMismatch {
                expected: expected_store_id.as_str().to_owned(),
                actual: self.body.store_id.as_str().to_owned(),
            });
        }
        if self.body.parents.is_empty()
            && !self
                .body
                .operations
                .iter()
                .any(|operation| matches!(operation, VaultOperation::VaultImported { .. }))
        {
            return Err(EventError::MissingEventParents);
        }
        self.validate_actor_signature()?;
        self.id()
    }
}

/// Serialize an event for provider/local storage.
///
/// Event ids and signatures still use canonical compact JSON body bytes. The
/// persisted event envelope is pretty YAML so humans can inspect provider files.
impl VaultEventV2 {
    pub fn serialize_event_storage_yaml(event: &VaultEvent) -> EventResult<EventStorageBytes> {
        let mut yaml =
            serde_yaml::to_string(event).map_err(|e| EventError::EventSerialize(e.to_string()))?;
        if !yaml.ends_with('\n') {
            yaml.push('\n');
        }
        Ok(yaml.into_bytes().into())
    }
}

/// Parse a stored event from YAML bytes.
impl VaultEventV2 {
    pub fn parse_event_storage_bytes(bytes: &EventStorageBytes) -> EventResult<VaultEvent> {
        let text = str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("event storage bytes are not UTF-8: {e}"))
        })?;
        let stored = serde_yaml::from_str::<VaultEventV2>(text)?;
        stored.body.schema_version.require_supported()?;
        Ok(VaultEventVersions::V2(stored).curr())
    }
}

/// Parse a remote event and classify errors for provider sync.
impl VaultEventV2 {
    pub fn parse_remote_event_storage_bytes(bytes: &EventStorageBytes) -> EventResult<VaultEvent> {
        VaultEvent::parse_event_storage_bytes(bytes).map_err(|error| match error {
            EventError::ParseStoredEvent(message) => EventError::ParseRemoteEvent(message),
            other => other,
        })
    }
}

/// Build a genesis import event from encrypted snapshot data.
pub struct GenesisImportPayload {
    pub source_content_hash: Sha256Hex,
    pub secrets: Vec<EncryptedSecretPayload>,
}

impl VaultEventV2 {
    pub fn build_genesis_import_event(
        request: GenesisImportRequest<'_>,
    ) -> EventResult<VaultEvent> {
        let GenesisImportRequest {
            store_id,
            actor_id,
            key_epoch,
            payload,
            created_at,
            signing_key,
        } = request;
        let signing_actor_id =
            SigningIdentity::actor_id_for_verifying_key(&signing_key.verifying_key())?;
        if signing_actor_id != *actor_id {
            return Err(EventError::ActorSigningKeyMismatch {
                actor_id: actor_id.as_str().to_owned(),
                signing_key_actor_id: signing_actor_id.as_str().to_owned(),
            });
        }
        let body = VaultEventBody {
            schema_version: VaultEventSchemaVersion::CURRENT,
            store_id: store_id.clone(),
            actor_id: actor_id.clone(),
            actor_signing_public_key: DeviceSigningPublicKey::from_trusted(hex::encode(
                signing_key.verifying_key().as_bytes(),
            )),
            parents: Vec::new(),
            created_at: created_at.clone(),
            key_epoch: key_epoch.clone(),
            operations: vec![VaultOperation::VaultImported {
                source_content_hash: payload.source_content_hash,
                secrets: payload.secrets,
            }],
        };
        VaultEvent::sign(body, signing_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{actor, epoch, signing_key as test_signing_key, store};
    use anyhow::Context;
    use ed25519_dalek::SigningKey;

    fn empty_genesis_event(signing_key: &SigningKey) -> EventResult<VaultEvent> {
        VaultEvent::build_genesis_import_event(GenesisImportRequest {
            store_id: &store()?,
            actor_id: &actor(signing_key)?,
            key_epoch: &epoch()?,
            payload: GenesisImportPayload {
                source_content_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                secrets: Vec::new(),
            },
            created_at: &IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
            signing_key,
        })
    }

    #[test]
    fn genesis_rejects_an_independently_claimed_actor() -> EventResult<()> {
        let claimed_actor = actor(&test_signing_key())?;
        let signer = test_signing_key();
        assert!(matches!(
            VaultEvent::build_genesis_import_event(GenesisImportRequest {
                store_id: &store()?,
                actor_id: &claimed_actor,
                key_epoch: &epoch()?,
                payload: GenesisImportPayload {
                    source_content_hash: Sha256Hex::from_bytes(b"source"),
                    secrets: Vec::new()
                },
                created_at: &IsoTimestamp::parse("2026-06-28T00:00:00Z")?,
                signing_key: &signer,
            }),
            Err(EventError::ActorSigningKeyMismatch { .. })
        ));
        Ok(())
    }

    // Independently signed fixture in the v3.6.0 schema-3 wire format.
    #[test]
    fn historical_vault_genesis_requires_no_rewrite() -> anyhow::Result<()> {
        let bytes = include_bytes!("../tests/fixtures/v3.6.0/vault-event.yaml")
            .to_vec()
            .into();
        let event = VaultEvent::parse_event_storage_bytes(&bytes)?;
        assert_eq!(
            event.validate_envelope(&StoreId::parse("store_testtoken11")?)?,
            EventId::parse("sha256u:MxWoa3c9ytFUOVuu8NMH4UVmASZDDcJdfwov7r-3ASs")?
        );
        Ok(())
    }

    #[test]
    fn current_checkpoints_preserve_signed_schema_and_storage_bytes() -> anyhow::Result<()> {
        let signing_key = test_signing_key();
        let genesis = empty_genesis_event(&signing_key)?;
        let parent = genesis.id()?;
        for name in [
            EpochVaultNameV1::Unnamed,
            EpochVaultNameV1::Named(OpaqueCiphertext::from("ciphertext".to_owned())),
        ] {
            let body = VaultEventBody {
                schema_version: VaultEventSchemaVersion::CURRENT,
                parents: vec![parent.clone()],
                key_epoch: parent.clone(),
                operations: vec![VaultOperationV2::EpochCheckpoint {
                    vault_name: name,
                    secrets: Vec::new(),
                    members_checkpoint_hash: Sha256Hex::from_trusted("0".repeat(64)),
                    rotated_meta_records: EpochMetadataState::from(Vec::new()),
                }],
                ..genesis.body.clone()
            };
            let signed = VaultEventV2::sign(body, &signing_key)?;
            let bytes = VaultEventV2::serialize_event_storage_yaml(&signed)?;
            let current = VaultEvent::parse_remote_event_storage_bytes(&bytes)?;
            assert_eq!(current.validate_envelope(&store()?)?, signed.id()?);
            assert_eq!(
                current.body.schema_version,
                VaultEventSchemaVersion::CURRENT
            );
            assert_eq!(
                current.body.to_canonical_bytes()?,
                signed.body.to_canonical_bytes()?
            );
            assert_eq!(current.signature, signed.signature);
            assert_eq!(VaultEvent::serialize_event_storage_yaml(&current)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn an_operation_cannot_migrate_to_an_unimplemented_object_revision() {
        use nook_app_common::{Migration, MigrationError};
        let requested = Migration {
            from: VaultOperationV2::VERSION,
            to: ObjectVersion::new(1),
        };
        let operation = VaultOperationVersions::V2(VaultOperationV2::VaultCleared);
        assert!(matches!(
            operation.migrate(requested),
            Err(MigrationError::Unsupported(route)) if route == requested
        ));
    }

    #[test]
    fn checkpoint_requires_metadata_even_when_replacement_is_empty() -> anyhow::Result<()> {
        let mut checkpoint = json!({
            "type": "epoch-checkpoint",
            "secrets": [],
            "members_checkpoint_hash": "00".repeat(32)
        });
        assert!(serde_json::from_value::<VaultOperation>(checkpoint.clone()).is_err());
        let Some(fields) = checkpoint.as_object_mut() else {
            anyhow::bail!("expected a checkpoint object");
        };
        fields.insert("rotated_meta_records".to_owned(), json!(null));
        assert!(serde_json::from_value::<VaultOperation>(checkpoint.clone()).is_err());
        let Some(records) = checkpoint.get_mut("rotated_meta_records") else {
            anyhow::bail!("missing metadata");
        };
        *records = json!([]);
        let operation: VaultOperation = serde_json::from_value(checkpoint.clone())?;
        assert_eq!(serde_json::to_value(&operation)?, checkpoint);
        assert!(matches!(
            operation,
            VaultOperation::EpochCheckpoint {
                rotated_meta_records,
                ..
            } if rotated_meta_records.records().is_empty()
        ));
        Ok(())
    }

    #[test]
    fn reserved_sentinel_checkpoint_key_is_architecture_evidence() {
        let malformed_share = StoredSecretRecord {
            key: SecretId::from_vault_record("sentinel_share:not-a-device"),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from("malformed".to_owned()),
        };
        let operation = VaultOperation::EpochCheckpoint {
            vault_name: crate::EpochVaultName::Unnamed,
            secrets: Vec::new(),
            members_checkpoint_hash: Sha256Hex::from_trusted("0".repeat(64)),
            rotated_meta_records: EpochMetadataState::from(vec![malformed_share]),
        };

        assert!(operation.is_sentinel_architecture_evidence());
    }

    #[test]
    fn event_body_classifies_import_rotation_and_checkpoint_states() -> anyhow::Result<()> {
        let signing_key = test_signing_key();
        let mut body = empty_genesis_event(&signing_key)?.body;
        assert_eq!(body.genesis_import_contents(), GenesisImportContents::Empty);
        assert_eq!(
            body.security_rotation_trigger(),
            SecurityRotationTrigger::Other
        );
        assert!(matches!(
            body.epoch_checkpoint_requirement()?,
            EpochCheckpointRequirement::NotRequired
        ));

        let Some(VaultOperation::VaultImported { secrets, .. }) = body.operations.first_mut()
        else {
            return Err(anyhow::anyhow!("fixture must contain a genesis import"));
        };
        secrets.push(EncryptedSecretPayload {
            id: SecretId::from_vault_record("secret_abc12345678"),
            secret_type: SecretType::Login,
            ciphertext: OpaqueCiphertext::from("cipher".to_owned()),
            identity_fingerprint: SecretFingerprint::from_trusted("identity".to_owned()),
            fingerprint: SecretFingerprint::from_trusted("version".to_owned()),
        });
        assert_eq!(
            body.genesis_import_contents(),
            GenesisImportContents::Populated
        );

        let parent = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        body.parents = vec![parent.clone()];
        body.key_epoch = parent.clone();
        body.operations = vec![VaultOperation::DeviceRevoked {
            device_id: AppId::parse("0123456789abcdef")?,
        }];
        assert_eq!(body.genesis_import_contents(), GenesisImportContents::Other);
        assert_eq!(
            body.security_rotation_trigger(),
            SecurityRotationTrigger::DeviceRevoked
        );

        body.operations = vec![VaultOperation::EpochCheckpoint {
            vault_name: crate::EpochVaultName::Unnamed,
            secrets: Vec::new(),
            members_checkpoint_hash: Sha256Hex::from_trusted("0".repeat(64)),
            rotated_meta_records: EpochMetadataState::from(Vec::new()),
        }];
        assert!(matches!(
            body.epoch_checkpoint_requirement()?,
            EpochCheckpointRequirement::SecurityRotationParent(id) if id == &parent
        ));

        body.parents.clear();
        assert!(matches!(
            body.epoch_checkpoint_requirement(),
            Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::ParentCount
            })
        ));
        body.parents.push(parent);
        body.operations.push(VaultOperation::VaultCleared);
        assert!(matches!(
            body.epoch_checkpoint_requirement(),
            Err(EventError::InvalidEpochCheckpointStructure {
                reason: crate::EpochCheckpointIssue::MultipleOperations
            })
        ));
        Ok(())
    }

    #[test]
    fn storage_and_remote_admission_reject_unknown_vault_schemas() -> anyhow::Result<()> {
        let key = test_signing_key();
        let mut body = empty_genesis_event(&key)?.body;
        for unsupported in [
            VaultEventSchemaVersion(1),
            VaultEventSchemaVersion(2),
            VaultEventSchemaVersion(99),
        ] {
            body.schema_version = unsupported;
            let signed = VaultEventV2::sign(body.clone(), &key)?;
            assert!(
                matches!(signed.validate_envelope(&store()?), Err(EventError::UnsupportedSchemaVersion { version }) if version == unsupported)
            );
            let bytes = VaultEventV2::serialize_event_storage_yaml(&signed)?;
            assert!(matches!(
                VaultEvent::parse_event_storage_bytes(&bytes),
                Err(EventError::UnsupportedSchemaVersion { version }) if version == unsupported
            ));
            assert!(matches!(
                VaultEvent::parse_remote_event_storage_bytes(&bytes),
                Err(EventError::UnsupportedSchemaVersion { version }) if version == unsupported
            ));
            assert!(matches!(
                crate::CheckedRemoteEvent::parse(&signed.id()?, &bytes),
                Err(EventError::UnsupportedSchemaVersion { version }) if version == unsupported
            ));
        }
        Ok(())
    }

    #[test]
    fn event_id_changes_when_parents_change() -> anyhow::Result<()> {
        let signing_key = test_signing_key();
        let epoch = EventId::parse("sha256u:zMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMw")?;
        let mut body = VaultEventBody {
            schema_version: VaultEventSchemaVersion::CURRENT,
            store_id: StoreId::parse("store_testtoken11")?,
            actor_id: actor(&signing_key)?,
            actor_signing_public_key: nook_auth2::DeviceSigningPublicKey::from(&signing_key),
            parents: vec![epoch.clone()],
            created_at: IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
            key_epoch: epoch.clone(),
            operations: vec![VaultOperation::SecretCreated {
                secret: EncryptedSecretPayload {
                    id: SecretId::from_vault_record("secret_abc12345678"),
                    secret_type: SecretType::Login,
                    ciphertext: OpaqueCiphertext::from("cipher".to_owned()),
                    identity_fingerprint: SecretFingerprint::from_trusted(
                        "test-identity".to_owned(),
                    ),
                    fingerprint: SecretFingerprint::from_trusted("test-version".to_owned()),
                },
            }],
        };
        let id_a = body.event_id()?;
        body.parents.push(EventId::parse(
            "sha256u:7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u7u4",
        )?);
        body.parents.sort();
        let id_b = body.event_id()?;
        assert_ne!(id_a, id_b);
        Ok(())
    }

    #[test]
    fn event_storage_is_pretty_yaml_and_roundtrips() -> anyhow::Result<()> {
        let signing_key = test_signing_key();
        let epoch = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let event = VaultEvent::build_genesis_import_event(GenesisImportRequest {
            store_id: &StoreId::parse("store_testtoken11")?,
            actor_id: &actor(&signing_key)?,
            key_epoch: &epoch,
            payload: GenesisImportPayload {
                source_content_hash: Sha256Hex::from_trusted("deadbeef".repeat(8)),
                secrets: vec![EncryptedSecretPayload {
                    id: SecretId::from_vault_record("secret_abc12345678"),
                    secret_type: SecretType::Login,
                    ciphertext: OpaqueCiphertext::from("cipher".to_owned()),
                    identity_fingerprint: SecretFingerprint::from_trusted(format!(
                        "hmac-sha256:v1:{}",
                        "cd".repeat(32)
                    )),
                    fingerprint: SecretFingerprint::from_trusted(format!(
                        "hmac-sha256:v2:{}",
                        "ab".repeat(32)
                    )),
                }],
            },
            created_at: &IsoTimestamp::from_trusted("2026-06-28T00:00:00Z".to_owned()),
            signing_key: &signing_key,
        })?;

        assert!(event.body.parents.is_empty());
        event.verify_signature(&signing_key.verifying_key())?;
        let yaml = String::from_utf8(VaultEvent::serialize_event_storage_yaml(&event)?.into())?;
        assert!(yaml.starts_with("schema_version: 3\n"));
        assert!(yaml.contains("operations:\n- type: vault-imported\n"));
        assert!(yaml.contains("\n  secrets:\n  - id: secret_abc12345678\n"));
        assert!(yaml.contains("identity_fingerprint: hmac-sha256:v1:"));
        assert!(yaml.contains("fingerprint: hmac-sha256:v2:"));
        assert!(yaml.contains("\nsignature: ed25519:"));
        assert!(yaml.ends_with('\n'));
        assert!(!yaml.trim_start().starts_with('{'));
        assert_eq!(
            VaultEvent::parse_event_storage_bytes(&yaml.as_bytes().to_vec().into())?.id()?,
            event.id()?
        );
        assert!(matches!(
            VaultEvent::parse_event_storage_bytes(&vec![0xff].into()),
            Err(EventError::ParseStoredEvent(_))
        ));
        assert!(matches!(
            VaultEvent::parse_remote_event_storage_bytes(&b"not event yaml".to_vec().into()),
            Err(EventError::ParseRemoteEvent(_))
        ));
        Ok(())
    }

    #[test]
    fn encrypted_secret_payload_requires_non_empty_fingerprints() -> anyhow::Result<()> {
        let valid = serde_json::json!({
            "id": "secret_abc12345678",
            "type": "login",
            "ciphertext": "cipher",
            "identity_fingerprint": "hmac-sha256:v1:identity",
            "fingerprint": "hmac-sha256:v2:version"
        });
        assert!(serde_json::from_value::<EncryptedSecretPayload>(valid.clone()).is_ok());

        let mut missing = valid.clone();
        missing
            .as_object_mut()
            .context("encrypted secret fixture must be an object")?
            .remove("identity_fingerprint");
        assert!(serde_json::from_value::<EncryptedSecretPayload>(missing).is_err());

        let mut empty = valid;
        empty
            .as_object_mut()
            .context("encrypted secret fixture must be an object")?
            .insert("fingerprint".to_owned(), serde_json::json!(""));
        assert!(serde_json::from_value::<EncryptedSecretPayload>(empty).is_err());
        Ok(())
    }

    #[test]
    fn current_event_requires_actor_signing_key_field_and_value() -> anyhow::Result<()> {
        let signing_key = test_signing_key();
        let valid = empty_genesis_event(&signing_key)?;
        let mut missing = serde_json::to_value(&valid)?;
        missing
            .as_object_mut()
            .context("event fixture must be an object")?
            .remove("actor_signing_public_key");
        assert!(serde_json::from_value::<VaultEvent>(missing).is_err());

        let mut mismatched = valid.body.clone();
        mismatched.actor_id = actor(&test_signing_key())?;
        let signed = VaultEvent::sign(mismatched, &signing_key)?;
        let bytes = VaultEvent::serialize_event_storage_yaml(&signed)?;
        assert!(matches!(
            crate::CheckedRemoteEvent::parse(&signed.id()?, &bytes),
            Err(EventError::ActorSigningKeyMismatch { .. })
        ));

        let mut unavailable_body = valid.body;
        unavailable_body.actor_signing_public_key = DeviceSigningPublicKey::Unavailable;
        let unavailable = VaultEvent::sign(unavailable_body, &signing_key)?;
        assert!(matches!(
            unavailable
                .validate_envelope(&StoreId::parse("store_testtoken11")?)
                .err()
                .ok_or_else(|| anyhow::anyhow!("event test should reject invalid input"))?,
            EventError::MissingActorSigningPublicKey
        ));
        Ok(())
    }
}
