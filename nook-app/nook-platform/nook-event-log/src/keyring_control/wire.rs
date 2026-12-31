//! Signed keyring control event envelope and typed control operations.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

mod storage;

pub use storage::KeyringEventMigration;

use std::fmt;

use ed25519_dalek::{SigningKey, VerifyingKey};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::{
    AgeArmoredCiphertext, AppId, AuthKeyId, CompactToken, DevicePublicKey,
    DeviceSigningPublicKeyV1, IsoTimestamp, KeyringId, KeyringInviteId, MemberLabel,
    PublicKeyringLabel, RecoverySealedSecret, RecoveryStrengthV1, S3KeyPrefixV1,
    S3KeyPrefixVersions, StoreId,
};
use semver::Version;
use serde::{Deserialize, Serialize};

use super::KeyringProvenanceVersions;
use crate::canonical::{Ed25519Signature, EventId};
use crate::signing::SigningIdentity;
use crate::{CanonicalEventBodyBytes, EventError, EventResult};

/// Supported `schema_version` values on the keyring control wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyringEventSchemaVersion(u32);

impl KeyringEventSchemaVersion {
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
            version => Err(EventError::UnsupportedKeyringSchemaVersion { version }),
        }
    }
}

impl fmt::Display for KeyringEventSchemaVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

const PROVIDER_MOUNT_ID_PREFIX: &str = "mnt_";

/// Stable identifier of one provider mount in a keyring (`mnt_{token}`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProviderMountId(String);

impl ProviderMountId {
    pub fn generate() -> EventResult<Self> {
        let token = CompactToken::generate()
            .map_err(|error| EventError::KeyringControlInvalid(error.to_string()))?;
        Ok(Self(format!(
            "{PROVIDER_MOUNT_ID_PREFIX}{}",
            token.as_str()
        )))
    }

    pub fn parse(raw: &str) -> EventResult<Self> {
        let trimmed = raw.trim();
        match trimmed.strip_prefix(PROVIDER_MOUNT_ID_PREFIX) {
            Some(token) if CompactToken::is_valid(token) => Ok(Self(trimmed.to_owned())),
            _ => Err(EventError::KeyringControlInvalid(format!(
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

/// Public keys of one app-key installation in a keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct KeyringMemberKeys {
    pub app_id: AppId,
    pub encryption_public_key: DevicePublicKey,
    pub signing_public_key: DeviceSigningPublicKeyV1,
    pub label: MemberLabel,
}

impl KeyringMemberKeys {
    /// Validate the key tuple and return the member's event actor id.
    pub fn signing_actor(&self) -> EventResult<AuthKeyId> {
        if self.signing_public_key.is_empty() {
            return Err(EventError::KeyringControlInvalid(
                "keyring members require an Ed25519 signing key".to_owned(),
            ));
        }
        let derived = self
            .encryption_public_key
            .try_app_id()
            .map_err(|error| EventError::KeyringControlInvalid(error.to_string()))?;
        if derived != self.app_id {
            return Err(EventError::KeyringControlInvalid(format!(
                "app id {} does not match its encryption public key",
                self.app_id
            )));
        }
        SigningIdentity::actor_id_for_public_key_hex(self.signing_public_key.as_str())
    }
}

/// The device a member's app runs on. Apps on one device are lost together
/// with it, so they protect the keyring as one device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MemberDeviceV1 {
    /// A device of its own, as far as the keyring knows.
    Own,
    /// The device of another member: the web app adds the browser extension
    /// that connects to it in the same browser.
    SameAs { app_id: AppId },
}

pub type MemberDevice = Current<MemberDeviceVersions>;

impl Versioned for MemberDeviceV1 {
    type Family = MemberDeviceVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub enum MemberDeviceVersions {
    V1(MemberDeviceV1),
}

impl VersionFamily for MemberDeviceVersions {
    const ID: ObjectId = ObjectId::MemberDevice;
    type Current = MemberDeviceV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(value) = self;
        value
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

/// The keyring's name sealed to one member's encryption public key, so a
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
pub struct KeyringVaultDekGrant {
    pub store_id: StoreId,
    pub key_epoch: EventId,
    pub secrets_key_ciphertext: AgeArmoredCiphertext,
    pub members_key_ciphertext: AgeArmoredCiphertext,
}

/// Credential-free replication target of a keyring mount.
///
/// Google Drive and iCloud mounts are always shared: each installation signs
/// in with its own authorized account, and no OAuth token enters the log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum KeyringMountTargetV1 {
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

pub type KeyringMountTarget = Current<KeyringMountTargetVersions>;

impl Versioned for KeyringMountTargetV1 {
    type Family = KeyringMountTargetVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub enum KeyringMountTargetVersions {
    V1(KeyringMountTargetV1),
}

impl VersionFamily for KeyringMountTargetVersions {
    const ID: ObjectId = ObjectId::KeyringMountTarget;
    type Current = KeyringMountTargetV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(target) = self;
        match target {
            KeyringMountTargetV1::S3(mut s3) => {
                s3.key_prefix = S3KeyPrefixVersions::V1(s3.key_prefix).curr();
                KeyringMountTargetV1::S3(s3)
            }
            KeyringMountTargetV1::Github { .. }
            | KeyringMountTargetV1::GoogleDrive { .. }
            | KeyringMountTargetV1::ICloud { .. }
            | KeyringMountTargetV1::LocalFolder { .. } => target,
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

/// One sync-provider mount owned by a keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct KeyringProviderMount {
    pub mount_id: ProviderMountId,
    pub label: String,
    pub target: KeyringMountTargetV1,
}

/// A one-time invitation a member issues with an enrollment code. The code's
/// holder may join once by proving the invite key over its own app keys.
/// `expires_at` is enforced by the joining client; the log enforces that an
/// invite is used once.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct KeyringInvite {
    pub invite_id: KeyringInviteId,
    pub signing_public_key: DeviceSigningPublicKeyV1,
    pub expires_at: IsoTimestamp,
}

/// Named values that bind an invite to the member who uses it.
pub struct KeyringInviteProof<'a> {
    pub keyring_id: &'a KeyringId,
    pub invite_id: &'a KeyringInviteId,
    pub member: &'a KeyringMemberKeys,
}

const INVITE_PROOF_PURPOSE: &str = "nook-identity-invite-join-v1";

/// The signed invitation payload excludes mutable member labels.
#[derive(Serialize)]
struct KeyringInviteMessage<'a> {
    purpose: &'static str,
    identity_id: &'a KeyringId,
    invite_id: &'a KeyringInviteId,
    app_id: &'a AppId,
    encryption_public_key: &'a DevicePublicKey,
    signing_public_key: &'a DeviceSigningPublicKeyV1,
}

impl KeyringInviteProof<'_> {
    fn message(&self) -> EventResult<CanonicalEventBodyBytes> {
        let message = KeyringInviteMessage {
            purpose: INVITE_PROOF_PURPOSE,
            identity_id: self.keyring_id,
            invite_id: self.invite_id,
            app_id: &self.member.app_id,
            encryption_public_key: &self.member.encryption_public_key,
            signing_public_key: &self.member.signing_public_key,
        };
        CanonicalEventBodyBytes::from_json(&serde_json::to_value(message)?)
    }

    /// The invite key's signature over this member's keys.
    pub fn sign(&self, invite_key: &SigningKey) -> EventResult<Ed25519Signature> {
        Ok(Ed25519Signature::sign(&self.message()?, invite_key))
    }

    /// Whether `signature` is the invite key's proof over this member.
    pub fn verify(&self, invite: &KeyringInvite, signature: &Ed25519Signature) -> EventResult<()> {
        let invite_key =
            SigningIdentity::verifying_key_from_public_key_hex(invite.signing_public_key.as_str())?;
        signature.verify(&self.message()?, &invite_key)
    }
}

/// Atomic operations recorded in the keyring control log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum KeyringControlOperationV1 {
    #[serde(rename = "identity-created")]
    KeyringCreated {
        founder: KeyringMemberKeys,
    },
    MemberJoinRequested {
        member: KeyringMemberKeys,
    },
    MemberApproved {
        member: KeyringMemberKeys,
        vault_deks: Vec<KeyringVaultDekGrant>,
        /// The device it runs on, as the approving member knows it.
        device: MemberDeviceV1,
    },
    MemberJoinDenied {
        app_id: AppId,
    },
    /// A member issued a one-time invite with an enrollment code.
    MemberInvited {
        invite: KeyringInvite,
    },
    /// The holder of an invite joins: it signs the event with its own app
    /// key, proves the invite key over that key, and records the vault DEKs
    /// the code carried, wrapped to itself. No member approves it.
    MemberJoinedByInvite {
        invite_id: KeyringInviteId,
        member: KeyringMemberKeys,
        invite_signature: Ed25519Signature,
        vault_deks: Vec<KeyringVaultDekGrant>,
    },
    /// A member adds a recovery passphrase: a member whose private keys are
    /// sealed under generated words. It receives every vault DEK like any
    /// member, may approve one new app key on its own device at a time, and
    /// is never counted as a device.
    RecoveryKeyAdded {
        member: KeyringMemberKeys,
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
    /// The vault is deleted from the keyring everywhere. Permanent: later or
    /// concurrent grants for the same store do not bring it back.
    VaultRemoved {
        store_id: StoreId,
    },
    ProviderMounted {
        mount: KeyringProviderMount,
    },
    ProviderUnmounted {
        mount_id: ProviderMountId,
    },
    /// The keyring's name, sealed to every member. The latest naming
    /// replaces any earlier one.
    #[serde(rename = "identity-named")]
    KeyringNamed {
        recipients: Vec<MemberSealedName>,
    },
    /// A display name an active app member explicitly publishes to the keyring log.
    #[serde(rename = "identity-public-name-set")]
    KeyringPublicNameSet {
        name: PublicKeyringLabel,
    },
}

pub type KeyringControlOperation = Current<KeyringControlOperationVersions>;

impl Versioned for KeyringControlOperationV1 {
    type Family = KeyringControlOperationVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub enum KeyringControlOperationVersions {
    V1(KeyringControlOperationV1),
}

impl VersionFamily for KeyringControlOperationVersions {
    const ID: ObjectId = ObjectId::KeyringControlOperation;
    type Current = KeyringControlOperationV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(operation) = self;
        operation.migrate_children()
    }
}

/// Frozen signing codec. Its operations and keys retain the schema-1 encoding
/// for signature verification and content addressing across envelope revisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct KeyringEventBody {
    pub schema_version: KeyringEventSchemaVersion,
    #[serde(rename = "identity_id")]
    pub keyring_id: KeyringId,
    pub actor_id: AuthKeyId,
    pub actor_signing_public_key: DeviceSigningPublicKeyV1,
    pub parents: Vec<EventId>,
    pub created_at: IsoTimestamp,
    pub operations: Vec<KeyringControlOperationV1>,
}

/// The envelope revision and provenance stay outside the signed body.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KeyringEventV2 {
    pub body: KeyringEventBody,
    pub signature: Ed25519Signature,
    pub provenance: KeyringProvenanceVersions,
}

pub type KeyringEvent = Current<KeyringEventVersions>;

impl Versioned for KeyringEventV2 {
    type Family = KeyringEventVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum KeyringEventVersions {
    V2(KeyringEventV2),
}

impl From<KeyringEventV2> for KeyringEventVersions {
    fn from(event: KeyringEventV2) -> Self {
        Self::V2(event)
    }
}

impl VersionFamily for KeyringEventVersions {
    const ID: ObjectId = ObjectId::KeyringEvent;
    type Current = KeyringEventV2;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(mut event) = self;
        event.provenance = event.provenance.curr().into();
        event.body = event.body.resolve_signed_fields();
        event
    }
}

impl KeyringEventV2 {
    pub fn id(&self) -> EventResult<EventId> {
        self.body.event_id()
    }

    pub fn sign(body: KeyringEventBody, signing_key: &SigningKey) -> EventResult<Self> {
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
            body,
            signature,
            provenance: KeyringProvenanceVersions::unrecorded(),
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

    /// Validate schema, keyring binding, structure, and signature. Causal
    /// authorization is checked by [`crate::KeyringControlLog`].
    pub fn validate_envelope(&self, expected: &KeyringId) -> EventResult<EventId> {
        let body = &self.body;
        body.schema_version.require_supported()?;
        if &body.keyring_id != expected {
            return Err(EventError::KeyringControlInvalid(format!(
                "event belongs to keyring {} instead of {}",
                body.keyring_id, expected
            )));
        }
        if body.operations.is_empty() {
            return Err(EventError::KeyringControlInvalid(
                "keyring events require at least one operation".to_owned(),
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
                KeyringControlOperation::MemberApproved {
                    member,
                    device: MemberDevice::SameAs { app_id },
                    ..
                } if app_id == &member.app_id
            )
        });
        if beside_itself {
            return Err(EventError::KeyringControlInvalid(
                "a member cannot share a device with itself".to_owned(),
            ));
        }
        Ok(())
    }

    /// A recovery passphrase is a member tuple like any other.
    fn check_recovery_members(&self) -> EventResult<()> {
        for operation in &self.body.operations {
            if let KeyringControlOperation::RecoveryKeyAdded { member, .. } = operation {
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
            .filter(|operation| matches!(operation, KeyringControlOperation::KeyringCreated { .. }))
            .count();
        match (body.is_genesis(), body.operations.as_slice()) {
            (true, [KeyringControlOperation::KeyringCreated { founder }]) => {
                if founder.signing_actor()? != body.actor_id {
                    return Err(EventError::KeyringControlInvalid(
                        "keyring genesis must be signed by its founder".to_owned(),
                    ));
                }
                return Ok(());
            }
            (true, _) => {
                return Err(EventError::KeyringControlInvalid(
                    "keyring genesis must be one identity-created operation".to_owned(),
                ));
            }
            (false, _) if creates > 0 => {
                return Err(EventError::KeyringControlInvalid(
                    "only the parentless genesis may create a keyring".to_owned(),
                ));
            }
            (false, _) => {}
        }
        for operation in &body.operations {
            match operation {
                KeyringControlOperation::MemberJoinRequested { member } => {
                    if body.operations.len() != 1 || member.signing_actor()? != body.actor_id {
                        return Err(EventError::KeyringControlInvalid(
                            "a join request must be the sole operation, signed by the joiner"
                                .to_owned(),
                        ));
                    }
                }
                KeyringControlOperation::MemberApproved {
                    member, vault_deks, ..
                } => {
                    member.signing_actor()?;
                    Self::check_one_grant_per_vault(vault_deks)?;
                }
                KeyringControlOperation::MemberInvited { invite } => {
                    SigningIdentity::verifying_key_from_public_key_hex(
                        invite.signing_public_key.as_str(),
                    )?;
                }
                KeyringControlOperation::MemberJoinedByInvite {
                    member, vault_deks, ..
                } => {
                    if body.operations.len() != 1 || member.signing_actor()? != body.actor_id {
                        return Err(EventError::KeyringControlInvalid(
                            "an invite join must be the sole operation, signed by the joiner"
                                .to_owned(),
                        ));
                    }
                    Self::check_one_grant_per_vault(vault_deks)?;
                }
                KeyringControlOperation::VaultRegistered { recipients, .. }
                | KeyringControlOperation::VaultDekGranted { recipients, .. } => {
                    let mut apps = recipients
                        .iter()
                        .map(|recipient| &recipient.app_id)
                        .collect::<Vec<_>>();
                    apps.sort();
                    apps.dedup();
                    if apps.len() != recipients.len() || recipients.is_empty() {
                        return Err(EventError::KeyringControlInvalid(
                            "vault DEK recipients must be non-empty and unique".to_owned(),
                        ));
                    }
                }
                KeyringControlOperation::KeyringNamed { recipients } => {
                    let mut apps = recipients
                        .iter()
                        .map(|recipient| &recipient.app_id)
                        .collect::<Vec<_>>();
                    apps.sort();
                    apps.dedup();
                    if apps.len() != recipients.len() || recipients.is_empty() {
                        return Err(EventError::KeyringControlInvalid(
                            "keyring name recipients must be non-empty and unique".to_owned(),
                        ));
                    }
                }
                KeyringControlOperation::KeyringCreated { .. }
                | KeyringControlOperation::RecoveryKeyAdded { .. }
                | KeyringControlOperation::MemberJoinDenied { .. }
                | KeyringControlOperation::MemberRevoked { .. }
                | KeyringControlOperation::MemberRenamed { .. }
                | KeyringControlOperation::KeyringPublicNameSet { .. }
                | KeyringControlOperation::VaultRemoved { .. }
                | KeyringControlOperation::ProviderMounted { .. }
                | KeyringControlOperation::ProviderUnmounted { .. } => {}
            }
        }
        Ok(())
    }

    fn check_one_grant_per_vault(vault_deks: &[KeyringVaultDekGrant]) -> EventResult<()> {
        let mut stores = vault_deks
            .iter()
            .map(|grant| &grant.store_id)
            .collect::<Vec<_>>();
        stores.sort();
        stores.dedup();
        if stores.len() != vault_deks.len() {
            return Err(EventError::KeyringControlInvalid(
                "a member is granted each vault at most once".to_owned(),
            ));
        }
        Ok(())
    }

    /// The invite join this event carries, when it is one.
    #[must_use]
    pub fn invite_join(&self) -> Option<(&KeyringInviteId, &KeyringMemberKeys, &Ed25519Signature)> {
        match self.body.operations.as_slice() {
            [
                KeyringControlOperation::MemberJoinedByInvite {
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
            [KeyringControlOperation::MemberJoinRequested { member }]
                if member.signing_actor().is_ok_and(|actor| actor == self.body.actor_id)
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::too_many_lines)]

    use crate::keyring_control::test_fixtures::*;
    use nook_auth2::{PublicKeyringLabel, S3KeyPrefix};
    use std::str;

    #[test]
    fn keyring_names_preserve_signed_fields_operation_tags_and_invite_domain() -> anyhow::Result<()>
    {
        let fixture = Fixture::new()?;
        let founder = fixture.founder.keys("Laptop");
        let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &fixture.keyring_id,
            founder: founder.clone(),
            signing: fixture.founder.signing(&fixture.at),
        })?;
        let id_field = format!(r#""identity_id":"{}""#, fixture.keyring_id.as_str());
        let body = genesis.body.to_canonical_bytes()?;
        let json = str::from_utf8(body.as_ref())?;
        assert!(json.contains(&id_field));
        assert!(json.contains(r#""type":"identity-created""#));
        assert!(!json.contains("keyring_id"));

        let proof = KeyringInviteProof {
            keyring_id: &fixture.keyring_id,
            invite_id: &KeyringInviteId::generate()?,
            member: &founder,
        }
        .message()?;
        let json = str::from_utf8(proof.as_ref())?;
        assert!(json.contains(&id_field));
        assert!(json.contains(r#""purpose":"nook-identity-invite-join-v1""#));

        for (operation, tag) in [
            (
                KeyringControlOperation::KeyringNamed { recipients: vec![] },
                "identity-named",
            ),
            (
                KeyringControlOperation::KeyringPublicNameSet {
                    name: PublicKeyringLabel::parse("Team")?,
                },
                "identity-public-name-set",
            ),
        ] {
            let wire = serde_json::to_string(&operation)?;
            assert!(wire.contains(&format!(r#""type":"{tag}""#)));
            assert_eq!(
                serde_json::from_str::<KeyringControlOperation>(&wire)?,
                operation
            );
        }
        Ok(())
    }

    #[test]
    fn storage_and_remote_union_reject_unknown_keyring_schemas() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut body = fixture
            .log
            .build_append(
                vec![rename(fixture.founder.app.app_id(), "Renamed")],
                &fixture.founder.signing(&fixture.at),
            )?
            .body;
        let future = super::KeyringEventSchemaVersion(99);
        body.schema_version = future;
        let signed = KeyringEvent::sign(body, &fixture.founder.signer)?;
        let bytes = signed.serialize_storage_yaml()?;
        assert!(matches!(
            KeyringEvent::parse_storage_bytes(&bytes),
            Err(EventError::UnsupportedKeyringSchemaVersion { version }) if version == future
        ));
        assert!(matches!(
            fixture.log.union_storage_bytes(&[bytes]),
            Err(KeyringControlRejection {
                cause: EventError::UnsupportedKeyringSchemaVersion { version }, ..
            }) if version == future
        ));
        Ok(())
    }

    #[test]
    fn guest_join_requests_round_trip_and_remain_admissible() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let guest = Installation::new()?;
        let request = fixture.log.build_append(
            vec![KeyringControlOperation::MemberJoinRequested {
                member: guest.keys("Guest"),
            }],
            &guest.signing(&fixture.at),
        )?;
        let stored = request.serialize_storage_yaml()?;
        let restored = KeyringEvent::parse_storage_bytes(&stored)?;
        assert_eq!(restored, request);
        assert_eq!(
            restored.validate_envelope(&fixture.keyring_id)?,
            request.id()?
        );
        assert!(restored.is_self_signed_join_request());
        assert_eq!(
            fixture.log.insert(restored)?.status,
            KeyringEventInsertStatus::Applied
        );
        Ok(())
    }

    #[test]
    fn envelopes_bind_to_one_keyring_and_one_founder_genesis() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let other = KeyringControlLog::from(KeyringId::generate()?);
        let foreign = fixture.log.build_append(
            vec![rename(fixture.founder.app.app_id(), "Elsewhere")],
            &fixture.founder.signing(&fixture.at),
        )?;
        assert!(other.insert(foreign).is_err());

        let impostor = Installation::new()?;
        let forged_genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &fixture.keyring_id,
            founder: fixture.founder.keys("Laptop"),
            signing: impostor.signing(&fixture.at),
        })?;
        assert!(
            KeyringControlLog::from(fixture.keyring_id.clone())
                .insert(forged_genesis)
                .is_err()
        );

        let second_genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &fixture.keyring_id,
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
            KeyringControlLog::from(fixture.keyring_id.clone())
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
            let record = KeyringMountTarget::S3(target.clone());
            let yaml = serde_yaml::to_string(&record)?;
            assert_eq!(yaml, format!("{head}{prefix}"));
            assert_eq!(serde_yaml::from_str::<KeyringMountTarget>(&yaml)?, record);
        }
        // A bare prefix string or any key material is not a mount record.
        for damaged in [
            format!("{head}key_prefix: team\n"),
            format!("{head}key_prefix:\n  state: bucketRoot\naccess_key_id: device-a\n"),
        ] {
            assert!(serde_yaml::from_str::<KeyringMountTarget>(&damaged).is_err());
        }
        let mount = KeyringProviderMount {
            mount_id: ProviderMountId::generate()?,
            label: "S3 · nook-dev/team".to_owned(),
            target: KeyringMountTarget::S3(team),
        };
        let (event, _) = fixture.append(
            &founder,
            vec![KeyringControlOperation::ProviderMounted {
                mount: mount.clone(),
            }],
        )?;
        assert_eq!(fixture.state()?.mounts, vec![mount]);
        let bytes = event.serialize_storage_yaml()?;
        let current = KeyringEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(current.validate_envelope(&fixture.keyring_id)?, event.id()?);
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
