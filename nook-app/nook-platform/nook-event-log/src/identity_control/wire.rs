//! Signed identity control event envelope and typed control operations.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod storage;

use std::fmt;

use ed25519_dalek::{SigningKey, VerifyingKey};
use nook_app_common::{
    Current, Initial, MigrationError, Nested, Next, ObjectId, VersionFamily, Versioned,
};
use nook_auth2::{
    AgeArmoredCiphertext, AppId, AuthKeyId, CompactToken, DevicePublicKey,
    DeviceSigningPublicKeyV1, DeviceSigningPublicKeyVersions, IdentityId, IdentityInviteId,
    IsoTimestamp, MemberLabel, PublicKeyringLabel, RecoverySealedSecret, RecoveryStrengthV1,
    S3KeyPrefixV1, S3KeyPrefixVersions, StoreId,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::IdentityProvenanceVersions;
use crate::canonical::{Ed25519Signature, EventId};
use crate::signing::SigningIdentity;
use crate::{CanonicalEventBodyBytes, EventError, EventResult, EventStorageBytes};

/// Supported `schema_version` values on the identity control wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdentityEventSchemaVersion(u32);

impl IdentityEventSchemaVersion {
    pub const CHANGE_HISTORY: &'static str =
        include_str!("../../format-history/identity-event.json");

    /// Format release, separate from integer object revisions and the signed schema.
    pub const SCHEMA_SEMVER: Version = Version::new(2, 0, 0);

    pub const V1: Self = Self(1);
    pub const CURRENT: Self = Self::V1;

    #[must_use]
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::V1)
    }

    fn require_supported(self) -> EventResult<()> {
        match self {
            version if version.is_supported() => Ok(()),
            version => Err(EventError::UnsupportedIdentitySchemaVersion { version }),
        }
    }
}

impl fmt::Display for IdentityEventSchemaVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

const PROVIDER_MOUNT_ID_PREFIX: &str = "mnt_";

/// Stable identifier of one provider mount in an identity (`mnt_{token}`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProviderMountId(String);

impl ProviderMountId {
    pub fn generate() -> EventResult<Self> {
        let token = CompactToken::generate()
            .map_err(|error| EventError::IdentityControlInvalid(error.to_string()))?;
        Ok(Self(format!(
            "{PROVIDER_MOUNT_ID_PREFIX}{}",
            token.as_str()
        )))
    }

    pub fn parse(raw: &str) -> EventResult<Self> {
        let trimmed = raw.trim();
        match trimmed.strip_prefix(PROVIDER_MOUNT_ID_PREFIX) {
            Some(token) if CompactToken::is_valid(token) => Ok(Self(trimmed.to_owned())),
            _ => Err(EventError::IdentityControlInvalid(format!(
                "invalid provider mount id {trimmed:?}"
            ))),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProviderMountId {
    type Error = EventError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ProviderMountId> for String {
    fn from(value: ProviderMountId) -> Self {
        value.0
    }
}

impl fmt::Display for ProviderMountId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Public keys of one app-key installation in an identity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct IdentityMemberKeys {
    pub app_id: AppId,
    pub encryption_public_key: DevicePublicKey,
    pub signing_public_key: DeviceSigningPublicKeyV1,
    pub label: MemberLabel,
}

impl IdentityMemberKeys {
    /// Validate the key tuple and return the member's event actor id.
    pub fn signing_actor(&self) -> EventResult<AuthKeyId> {
        if self.signing_public_key.is_empty() {
            return Err(EventError::IdentityControlInvalid(
                "identity members require an Ed25519 signing key".to_owned(),
            ));
        }
        let derived = self
            .encryption_public_key
            .try_app_id()
            .map_err(|error| EventError::IdentityControlInvalid(error.to_string()))?;
        if derived != self.app_id {
            return Err(EventError::IdentityControlInvalid(format!(
                "app id {} does not match its encryption public key",
                self.app_id
            )));
        }
        SigningIdentity::actor_id_for_public_key_hex(self.signing_public_key.as_str())
    }
}

/// The device a member's app runs on. Apps on one device are lost together
/// with it, so they protect the identity as one device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MemberDeviceV1 {
    /// A device of its own, as far as the identity knows.
    Own,
    /// The device of another member: the web app adds the browser extension
    /// that connects to it in the same browser.
    SameAs { app_id: AppId },
}

pub type MemberDevice = Current<MemberDeviceVersions>;

impl Versioned for MemberDeviceV1 {
    type Family = MemberDeviceVersions;
    const VERSION: u32 = 1;
}

pub enum MemberDeviceVersions {
    V1(MemberDeviceV1),
}

impl VersionFamily for MemberDeviceVersions {
    const ID: ObjectId = ObjectId::MemberDevice;
    type History = Initial<MemberDeviceV1>;

    fn version(&self) -> u32 {
        match self {
            Self::V1(_) => MemberDeviceV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

/// One vault DEK pair wrapped to one member's encryption public key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct MemberVaultDek {
    pub app_id: AppId,
    pub secrets_key_ciphertext: AgeArmoredCiphertext,
    pub members_key_ciphertext: AgeArmoredCiphertext,
}

/// The identity's name sealed to one member's encryption public key, so a
/// member's device can show it while the provider sees only ciphertext.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct MemberSealedName {
    pub app_id: AppId,
    pub name_ciphertext: AgeArmoredCiphertext,
}

/// A vault DEK pair at one vault key epoch, wrapped to the member being approved.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct IdentityVaultDekGrant {
    pub store_id: StoreId,
    pub key_epoch: EventId,
    pub secrets_key_ciphertext: AgeArmoredCiphertext,
    pub members_key_ciphertext: AgeArmoredCiphertext,
}

/// Credential-free replication target of an identity mount.
///
/// Google Drive and iCloud mounts are always shared: each installation signs
/// in with its own authorized account, and no OAuth token enters the log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum IdentityMountTargetV1 {
    Github {
        repository: String,
    },
    /// The vault My Drive folder whose permissions list authorized accounts.
    GoogleDrive {
        folder_id: String,
    },
    /// The `CloudKit` share whose participants are authorized accounts.
    #[serde(rename = "icloud")]
    ICloud {
        share_target: String,
    },
    /// Each installation chooses its own directory; only the name replicates.
    LocalFolder {
        directory_name: String,
    },
    S3(S3MountTarget),
}

pub type IdentityMountTarget = Current<IdentityMountTargetVersions>;

impl Versioned for IdentityMountTargetV1 {
    type Family = IdentityMountTargetVersions;
    const VERSION: u32 = 1;
}

pub enum IdentityMountTargetVersions {
    V1(IdentityMountTargetV1),
}

impl VersionFamily for IdentityMountTargetVersions {
    const ID: ObjectId = ObjectId::IdentityMountTarget;
    type History = Initial<IdentityMountTargetV1>;

    fn version(&self) -> u32 {
        match self {
            Self::V1(_) => IdentityMountTargetV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(target) = self;
        match target {
            IdentityMountTargetV1::S3(mut s3) => {
                s3.key_prefix = S3KeyPrefixVersions::V1(s3.key_prefix).curr()?;
                Ok(IdentityMountTargetV1::S3(s3))
            }
            IdentityMountTargetV1::Github { .. }
            | IdentityMountTargetV1::GoogleDrive { .. }
            | IdentityMountTargetV1::ICloud { .. }
            | IdentityMountTargetV1::LocalFolder { .. } => Ok(target),
        }
    }
}

/// An S3-compatible bucket location: endpoint, bucket, and key prefix. Each
/// installation signs with its own access key and region; neither the key id
/// nor its secret enters the log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct S3MountTarget {
    pub endpoint: String,
    pub bucket: String,
    pub key_prefix: S3KeyPrefixV1,
}

impl S3MountTarget {
    /// The location's identity, `endpoint/bucket[/prefix]`: the one formatter
    /// for an S3 location. Rows with the same identity reach the same objects,
    /// whatever key or region they sign with.
    #[must_use]
    pub fn location_identity(&self) -> String {
        format!("{}/{}", self.endpoint, self.key_prefix.below(&self.bucket))
    }
}

/// One sync-provider mount owned by an identity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct IdentityProviderMount {
    pub mount_id: ProviderMountId,
    pub label: String,
    pub target: IdentityMountTargetV1,
}

/// A one-time invitation a member issues with an enrollment code. The code's
/// holder may join once by proving the invite key over its own app keys.
/// `expires_at` is enforced by the joining client; the log enforces that an
/// invite is used once.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct IdentityInvite {
    pub invite_id: IdentityInviteId,
    pub signing_public_key: DeviceSigningPublicKeyV1,
    pub expires_at: IsoTimestamp,
}

/// Named values that bind an invite to the member who uses it.
pub struct IdentityInviteProof<'a> {
    pub identity_id: &'a IdentityId,
    pub invite_id: &'a IdentityInviteId,
    pub member: &'a IdentityMemberKeys,
}

const INVITE_PROOF_PURPOSE: &str = "nook-identity-invite-join-v1";

impl IdentityInviteProof<'_> {
    fn message(&self) -> EventResult<CanonicalEventBodyBytes> {
        CanonicalEventBodyBytes::from_json(&serde_json::json!({
            "purpose": INVITE_PROOF_PURPOSE,
            "identity_id": self.identity_id.as_str(),
            "invite_id": self.invite_id.as_str(),
            "app_id": self.member.app_id.as_str(),
            "encryption_public_key": self.member.encryption_public_key.as_str(),
            "signing_public_key": self.member.signing_public_key.as_str(),
        }))
    }

    /// The invite key's signature over this member's keys.
    pub fn sign(&self, invite_key: &SigningKey) -> EventResult<Ed25519Signature> {
        Ok(Ed25519Signature::sign(&self.message()?, invite_key))
    }

    /// Whether `signature` is the invite key's proof over this member.
    pub fn verify(&self, invite: &IdentityInvite, signature: &Ed25519Signature) -> EventResult<()> {
        let invite_key =
            SigningIdentity::verifying_key_from_public_key_hex(invite.signing_public_key.as_str())?;
        signature.verify(&self.message()?, &invite_key)
    }
}

/// Atomic operations recorded in the identity control log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum IdentityControlOperationV1 {
    IdentityCreated {
        founder: IdentityMemberKeys,
    },
    MemberJoinRequested {
        member: IdentityMemberKeys,
    },
    MemberApproved {
        member: IdentityMemberKeys,
        vault_deks: Vec<IdentityVaultDekGrant>,
        /// The device it runs on, as the approving member knows it.
        device: MemberDeviceV1,
    },
    MemberJoinDenied {
        app_id: AppId,
    },
    /// A member issued a one-time invite with an enrollment code.
    MemberInvited {
        invite: IdentityInvite,
    },
    /// The holder of an invite joins: it signs the event with its own app
    /// key, proves the invite key over that key, and records the vault DEKs
    /// the code carried, wrapped to itself. No member approves it.
    MemberJoinedByInvite {
        invite_id: IdentityInviteId,
        member: IdentityMemberKeys,
        invite_signature: Ed25519Signature,
        vault_deks: Vec<IdentityVaultDekGrant>,
    },
    /// A member adds a recovery passphrase: a member whose private keys are
    /// sealed under generated words. It receives every vault DEK like any
    /// member, may approve one new app key on its own device at a time, and
    /// is never counted as a device.
    RecoveryKeyAdded {
        member: IdentityMemberKeys,
        sealed_secret: RecoverySealedSecret,
        strength: RecoveryStrengthV1,
    },
    MemberRevoked {
        app_id: AppId,
    },
    MemberRenamed {
        app_id: AppId,
        label: MemberLabel,
    },
    VaultRegistered {
        store_id: StoreId,
        key_epoch: EventId,
        recipients: Vec<MemberVaultDek>,
    },
    VaultDekGranted {
        store_id: StoreId,
        key_epoch: EventId,
        recipients: Vec<MemberVaultDek>,
    },
    /// The vault is deleted from the identity everywhere. Permanent: later or
    /// concurrent grants for the same store do not bring it back.
    VaultRemoved {
        store_id: StoreId,
    },
    ProviderMounted {
        mount: IdentityProviderMount,
    },
    ProviderUnmounted {
        mount_id: ProviderMountId,
    },
    /// The identity's name, sealed to every member. The latest naming
    /// replaces any earlier one.
    IdentityNamed {
        recipients: Vec<MemberSealedName>,
    },
    /// A display name an active app member explicitly publishes to the keyring log.
    IdentityPublicNameSet {
        name: PublicKeyringLabel,
    },
}

pub type IdentityControlOperation = Current<IdentityControlOperationVersions>;

impl Versioned for IdentityControlOperationV1 {
    type Family = IdentityControlOperationVersions;
    const VERSION: u32 = 1;
}

pub enum IdentityControlOperationVersions {
    V1(IdentityControlOperationV1),
}

impl VersionFamily for IdentityControlOperationVersions {
    const ID: ObjectId = ObjectId::IdentityControlOperation;
    type History = Initial<IdentityControlOperationV1>;

    fn version(&self) -> u32 {
        match self {
            Self::V1(_) => IdentityControlOperationV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(operation) = self;
        operation.migrate_children()
    }
}

/// Frozen signing codec. Its operations and keys retain the schema-1 encoding
/// for signature verification and content addressing across envelope revisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct IdentityEventBody {
    pub schema_version: IdentityEventSchemaVersion,
    pub identity_id: IdentityId,
    pub actor_id: AuthKeyId,
    pub actor_signing_public_key: DeviceSigningPublicKeyV1,
    pub parents: Vec<EventId>,
    pub created_at: IsoTimestamp,
    pub operations: Vec<IdentityControlOperationV1>,
}

impl IdentityEventBody {
    pub fn to_canonical_bytes(&self) -> EventResult<CanonicalEventBodyBytes> {
        let mut body = self.clone();
        body.parents
            .sort_by(|left, right| left.as_str().cmp(right.as_str()));
        // The generic canonical JSON writer is the signing wire boundary.
        let value: Value = serde_json::to_value(&body).map_err(EventError::EventBodySerialize)?;
        CanonicalEventBodyBytes::from_json(&value)
    }

    pub fn event_id(&self) -> EventResult<EventId> {
        Ok(EventId::from_body_bytes(&self.to_canonical_bytes()?))
    }

    #[must_use]
    pub fn is_genesis(&self) -> bool {
        self.parents.is_empty()
    }
}

/// The original envelope, before signed creation evidence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[serde(try_from = "storage::StoredIdentityEvent")]
pub struct IdentityEventV1 {
    #[serde(flatten)]
    pub body: IdentityEventBody,
    pub signature: Ed25519Signature,
}

/// The event body and control signature have the same wire shape in both revisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[serde(try_from = "storage::StoredIdentityEvent")]
pub struct IdentityEventV2 {
    version: storage::IdentityEnvelopeVersion,
    #[serde(flatten)]
    pub body: IdentityEventBody,
    pub signature: Ed25519Signature,
    /// Separate from the canonical body so older readers can still verify its
    /// signature. Those readers omit the hint when they reserialize the event.
    #[serde(skip_serializing_if = "IdentityProvenanceVersions::unrecorded")]
    pub provenance: Nested<IdentityProvenanceVersions>,
}

pub type IdentityEvent = Current<IdentityEventVersions>;

impl Versioned for IdentityEventV1 {
    type Family = IdentityEventVersions;
    const VERSION: u32 = 1;
}

impl Versioned for IdentityEventV2 {
    type Family = IdentityEventVersions;
    const VERSION: u32 = 2;
}

pub enum IdentityEventVersions {
    V1(IdentityEventV1),
    V2(IdentityEventV2),
}

impl From<IdentityEventV1> for IdentityEventV2 {
    fn from(event: IdentityEventV1) -> Self {
        Self {
            version: storage::IdentityEnvelopeVersion,
            body: event.body,
            signature: event.signature,
            provenance: IdentityProvenanceVersions::missing(),
        }
    }
}

impl From<IdentityEventV2> for IdentityEventVersions {
    fn from(event: IdentityEventV2) -> Self {
        Self::V2(event)
    }
}

impl TryFrom<IdentityEventVersions> for IdentityEventV1 {
    type Error = MigrationError;

    fn try_from(value: IdentityEventVersions) -> Result<Self, Self::Error> {
        match value {
            IdentityEventVersions::V1(event) => Ok(event),
            other @ IdentityEventVersions::V2(_) => Err(MigrationError::TargetMismatch {
                requested: Self::VERSION,
                actual: other.version(),
            }),
        }
    }
}

const _: () = IdentityEventVersions::CHECK;

impl VersionFamily for IdentityEventVersions {
    const ID: ObjectId = ObjectId::IdentityEvent;
    type History = Next<Initial<IdentityEventV1>, IdentityEventV2>;

    fn version(&self) -> u32 {
        match self {
            Self::V1(_) => IdentityEventV1::VERSION,
            Self::V2(_) => IdentityEventV2::VERSION,
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V2(mut event) = self else {
            return Err(MigrationError::TargetMismatch {
                requested: Self::CURRENT,
                actual: self.version(),
            });
        };
        event.provenance = Nested::new(IdentityProvenanceVersions::V2(event.provenance.curr()?));
        event.body.actor_signing_public_key =
            DeviceSigningPublicKeyVersions::V1(event.body.actor_signing_public_key).curr()?;
        event.body.operations = event
            .body
            .operations
            .into_iter()
            .map(IdentityControlOperationVersions::V1)
            .map(VersionFamily::curr)
            .collect::<Result<_, _>>()?;
        Ok(event)
    }
}

impl IdentityEventV2 {
    pub fn id(&self) -> EventResult<EventId> {
        self.body.event_id()
    }

    pub fn sign(body: IdentityEventBody, signing_key: &SigningKey) -> EventResult<Self> {
        let actor = SigningIdentity::actor_id_for_verifying_key(&signing_key.verifying_key())?;
        if actor != body.actor_id {
            return Err(EventError::ActorSigningKeyMismatch {
                actor_id: body.actor_id.as_str().to_owned(),
                signing_key_actor_id: actor.as_str().to_owned(),
            });
        }
        let bytes = body.to_canonical_bytes()?;
        let signature = Ed25519Signature::sign(&bytes, signing_key);
        Ok(Self {
            version: storage::IdentityEnvelopeVersion,
            body,
            signature,
            provenance: IdentityProvenanceVersions::missing(),
        })
    }

    fn verify_actor_signature(&self) -> EventResult<()> {
        let public_key = &self.body.actor_signing_public_key;
        if public_key.is_empty() {
            return Err(EventError::MissingActorSigningPublicKey);
        }
        let verifying_key: VerifyingKey =
            SigningIdentity::verifying_key_from_public_key_hex(public_key.as_str())?;
        let signing_actor = SigningIdentity::actor_id_for_verifying_key(&verifying_key)?;
        if signing_actor != self.body.actor_id {
            return Err(EventError::ActorSigningKeyMismatch {
                actor_id: self.body.actor_id.as_str().to_owned(),
                signing_key_actor_id: signing_actor.as_str().to_owned(),
            });
        }
        self.signature
            .verify(&self.body.to_canonical_bytes()?, &verifying_key)?;
        self.verify_provenance(&verifying_key)
    }

    /// Validate schema, identity binding, structure, and signature. Causal
    /// authorization is checked by [`crate::IdentityControlLog`].
    pub fn validate_envelope(&self, expected: &IdentityId) -> EventResult<EventId> {
        let body = &self.body;
        body.schema_version.require_supported()?;
        if &body.identity_id != expected {
            return Err(EventError::IdentityControlInvalid(format!(
                "event belongs to identity {} instead of {}",
                body.identity_id, expected
            )));
        }
        if body.operations.is_empty() {
            return Err(EventError::IdentityControlInvalid(
                "identity events require at least one operation".to_owned(),
            ));
        }
        for parent in &body.parents {
            EventId::parse(parent.as_str())?;
        }
        self.validate_operation_structure()?;
        self.check_member_devices()?;
        self.check_recovery_members()?;
        self.verify_actor_signature()?;
        self.id()
    }

    /// An approved member runs beside another app, never beside itself.
    fn check_member_devices(&self) -> EventResult<()> {
        let beside_itself = self.body.operations.iter().any(|operation| {
            matches!(
                operation,
                IdentityControlOperation::MemberApproved {
                    member,
                    device: MemberDevice::SameAs { app_id },
                    ..
                } if app_id == &member.app_id
            )
        });
        if beside_itself {
            return Err(EventError::IdentityControlInvalid(
                "a member cannot share a device with itself".to_owned(),
            ));
        }
        Ok(())
    }

    /// A recovery passphrase is a member tuple like any other.
    fn check_recovery_members(&self) -> EventResult<()> {
        for operation in &self.body.operations {
            if let IdentityControlOperation::RecoveryKeyAdded { member, .. } = operation {
                member.signing_actor()?;
            }
        }
        Ok(())
    }

    fn validate_operation_structure(&self) -> EventResult<()> {
        let body = &self.body;
        let creates = body
            .operations
            .iter()
            .filter(|operation| {
                matches!(operation, IdentityControlOperation::IdentityCreated { .. })
            })
            .count();
        match (body.is_genesis(), body.operations.as_slice()) {
            (true, [IdentityControlOperation::IdentityCreated { founder }]) => {
                if founder.signing_actor()? != body.actor_id {
                    return Err(EventError::IdentityControlInvalid(
                        "identity genesis must be signed by its founder".to_owned(),
                    ));
                }
                return Ok(());
            }
            (true, _) => {
                return Err(EventError::IdentityControlInvalid(
                    "identity genesis must be one identity-created operation".to_owned(),
                ));
            }
            (false, _) if creates > 0 => {
                return Err(EventError::IdentityControlInvalid(
                    "only the parentless genesis may create an identity".to_owned(),
                ));
            }
            (false, _) => {}
        }
        for operation in &body.operations {
            match operation {
                IdentityControlOperation::MemberJoinRequested { member } => {
                    if body.operations.len() != 1 || member.signing_actor()? != body.actor_id {
                        return Err(EventError::IdentityControlInvalid(
                            "a join request must be the sole operation, signed by the joiner"
                                .to_owned(),
                        ));
                    }
                }
                IdentityControlOperation::MemberApproved {
                    member, vault_deks, ..
                } => {
                    member.signing_actor()?;
                    Self::check_one_grant_per_vault(vault_deks)?;
                }
                IdentityControlOperation::MemberInvited { invite } => {
                    SigningIdentity::verifying_key_from_public_key_hex(
                        invite.signing_public_key.as_str(),
                    )?;
                }
                IdentityControlOperation::MemberJoinedByInvite {
                    member, vault_deks, ..
                } => {
                    if body.operations.len() != 1 || member.signing_actor()? != body.actor_id {
                        return Err(EventError::IdentityControlInvalid(
                            "an invite join must be the sole operation, signed by the joiner"
                                .to_owned(),
                        ));
                    }
                    Self::check_one_grant_per_vault(vault_deks)?;
                }
                IdentityControlOperation::VaultRegistered { recipients, .. }
                | IdentityControlOperation::VaultDekGranted { recipients, .. } => {
                    let mut apps = recipients
                        .iter()
                        .map(|recipient| &recipient.app_id)
                        .collect::<Vec<_>>();
                    apps.sort();
                    apps.dedup();
                    if apps.len() != recipients.len() || recipients.is_empty() {
                        return Err(EventError::IdentityControlInvalid(
                            "vault DEK recipients must be non-empty and unique".to_owned(),
                        ));
                    }
                }
                IdentityControlOperation::IdentityNamed { recipients } => {
                    let mut apps = recipients
                        .iter()
                        .map(|recipient| &recipient.app_id)
                        .collect::<Vec<_>>();
                    apps.sort();
                    apps.dedup();
                    if apps.len() != recipients.len() || recipients.is_empty() {
                        return Err(EventError::IdentityControlInvalid(
                            "identity name recipients must be non-empty and unique".to_owned(),
                        ));
                    }
                }
                IdentityControlOperation::IdentityCreated { .. }
                | IdentityControlOperation::RecoveryKeyAdded { .. }
                | IdentityControlOperation::MemberJoinDenied { .. }
                | IdentityControlOperation::MemberRevoked { .. }
                | IdentityControlOperation::MemberRenamed { .. }
                | IdentityControlOperation::IdentityPublicNameSet { .. }
                | IdentityControlOperation::VaultRemoved { .. }
                | IdentityControlOperation::ProviderMounted { .. }
                | IdentityControlOperation::ProviderUnmounted { .. } => {}
            }
        }
        Ok(())
    }

    fn check_one_grant_per_vault(vault_deks: &[IdentityVaultDekGrant]) -> EventResult<()> {
        let mut stores = vault_deks
            .iter()
            .map(|grant| &grant.store_id)
            .collect::<Vec<_>>();
        stores.sort();
        stores.dedup();
        if stores.len() != vault_deks.len() {
            return Err(EventError::IdentityControlInvalid(
                "a member is granted each vault at most once".to_owned(),
            ));
        }
        Ok(())
    }

    /// The invite join this event carries, when it is one.
    #[must_use]
    pub fn invite_join(
        &self,
    ) -> Option<(&IdentityInviteId, &IdentityMemberKeys, &Ed25519Signature)> {
        match self.body.operations.as_slice() {
            [
                IdentityControlOperation::MemberJoinedByInvite {
                    invite_id,
                    member,
                    invite_signature,
                    ..
                },
            ] => Some((invite_id, member, invite_signature)),
            _ => None,
        }
    }

    /// Self-signed join requests are the only operations an unauthorized
    /// actor may publish.
    #[must_use]
    pub fn is_self_signed_join_request(&self) -> bool {
        matches!(
            self.body.operations.as_slice(),
            [IdentityControlOperation::MemberJoinRequested { member }]
                if member.signing_actor().is_ok_and(|actor| actor == self.body.actor_id)
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]

    use crate::identity_control::test_fixtures::*;
    use nook_auth2::S3KeyPrefix;

    #[test]
    fn storage_and_remote_union_reject_unknown_identity_schemas() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut body = fixture
            .log
            .build_append(
                vec![rename(fixture.founder.app.app_id(), "Renamed")],
                &fixture.founder.signing(&fixture.at),
            )?
            .body;
        let future = super::IdentityEventSchemaVersion(99);
        body.schema_version = future;
        let signed = IdentityEvent::sign(body, &fixture.founder.signer)?;
        let bytes = signed.serialize_storage_yaml()?;
        assert!(matches!(
            IdentityEvent::parse_storage_bytes(&bytes),
            Err(EventError::UnsupportedIdentitySchemaVersion { version }) if version == future
        ));
        assert!(matches!(
            fixture.log.union_storage_bytes(&[bytes]),
            Err(IdentityControlRejection {
                cause: EventError::UnsupportedIdentitySchemaVersion { version }, ..
            }) if version == future
        ));
        Ok(())
    }

    #[test]
    fn envelopes_bind_to_one_identity_and_one_founder_genesis() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let other = IdentityControlLog::new(IdentityId::generate()?);
        let foreign = fixture.log.build_append(
            vec![rename(fixture.founder.app.app_id(), "Elsewhere")],
            &fixture.founder.signing(&fixture.at),
        )?;
        assert!(other.insert(foreign).is_err());

        let impostor = Installation::new()?;
        let forged_genesis = IdentityEvent::genesis(IdentityGenesisRequest {
            identity_id: &fixture.identity_id,
            founder: fixture.founder.keys("Laptop"),
            signing: impostor.signing(&fixture.at),
        })?;
        assert!(
            IdentityControlLog::new(fixture.identity_id.clone())
                .insert(forged_genesis)
                .is_err()
        );

        let second_genesis = IdentityEvent::genesis(IdentityGenesisRequest {
            identity_id: &fixture.identity_id,
            founder: impostor.keys("Other"),
            signing: impostor.signing(&fixture.at),
        })?;
        assert!(matches!(
            fixture.log.clone().insert(second_genesis),
            Err(rejection) if matches!(rejection.cause, EventError::MultipleGenesisRoots)
        ));

        let mut bytes = fixture
            .log
            .storage_bytes()?
            .into_iter()
            .map(|(_, bytes)| bytes)
            .collect::<Vec<_>>();
        let tampered = String::from_utf8(Vec::from(bytes.remove(0)))?.replace("Laptop", "Stolen");
        assert!(
            IdentityControlLog::new(fixture.identity_id.clone())
                .union_storage_bytes(&[tampered.into_bytes().into()])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn an_s3_mount_records_its_bucket_location_and_no_key() -> anyhow::Result<()> {
        let mut fixture = Fixture::new()?;
        let founder = fixture.founder();
        let location = |key_prefix| S3MountTarget {
            endpoint: "http://127.0.0.1:8333".to_owned(),
            bucket: "nook-dev".to_owned(),
            key_prefix,
        };
        let team = location(S3KeyPrefix::parse("team")?);
        let root = location(S3KeyPrefix::BucketRoot);
        assert_eq!(
            team.location_identity(),
            "http://127.0.0.1:8333/nook-dev/team"
        );
        assert_eq!(root.location_identity(), "http://127.0.0.1:8333/nook-dev");
        let head = "kind: s3\nendpoint: http://127.0.0.1:8333\nbucket: nook-dev\n";
        for (target, prefix) in [
            (&team, "key_prefix:\n  state: prefix\n  value: team\n"),
            (&root, "key_prefix:\n  state: bucketRoot\n"),
        ] {
            let record = IdentityMountTarget::S3(target.clone());
            let yaml = serde_yaml::to_string(&record)?;
            assert_eq!(yaml, format!("{head}{prefix}"));
            assert_eq!(serde_yaml::from_str::<IdentityMountTarget>(&yaml)?, record);
        }
        // A bare prefix string or any key material is not a mount record.
        for damaged in [
            format!("{head}key_prefix: team\n"),
            format!("{head}key_prefix:\n  state: bucketRoot\naccess_key_id: device-a\n"),
        ] {
            assert!(serde_yaml::from_str::<IdentityMountTarget>(&damaged).is_err());
        }
        let mount = IdentityProviderMount {
            mount_id: ProviderMountId::generate()?,
            label: "S3 · nook-dev/team".to_owned(),
            target: IdentityMountTarget::S3(team),
        };
        let (event, _) = fixture.append(
            &founder,
            vec![IdentityControlOperation::ProviderMounted {
                mount: mount.clone(),
            }],
        )?;
        assert_eq!(fixture.state()?.mounts, vec![mount]);
        let bytes = event.serialize_storage_yaml()?;
        let current = IdentityEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(
            current.validate_envelope(&fixture.identity_id)?,
            event.id()?
        );
        assert_eq!(
            current.body.to_canonical_bytes()?,
            event.body.to_canonical_bytes()?
        );
        assert_eq!(current.signature, event.signature);
        assert_eq!(current.serialize_storage_yaml()?, bytes);
        let stored = String::from_utf8(Vec::from(bytes))?;
        assert!(stored.contains("kind: s3"));
        assert!(stored.contains("state: prefix"));
        assert!(stored.contains("value: team"));
        assert!(!stored.contains("access_key"));
        Ok(())
    }
}
