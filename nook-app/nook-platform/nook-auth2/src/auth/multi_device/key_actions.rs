//! Owned multi-device key and flat-record actions.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use super::{
    AppKey, AuthEnvelopes, JoinRequest, StoredSecretRecord, SymmetricKey, VaultKeys,
    VaultMetaRecord, VaultMetaState,
};
use crate::errors::{
    AgeCryptoError, MultiDeviceError, MultiDeviceResult, ValidationError, ValidationResult,
};
use crate::{AgeArmoredCiphertext, AppId, AuthKeyId, CompactToken, SecretId, StoredRecordPayload};
use crate::{DeviceSigningPublicKeyVersions, RecordTypeDeclarationV1};
use age::pq::{Identity, Recipient};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use nook_app_common::VersionFamily;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Write},
    iter,
};

impl CompactToken {
    /// Generate the compact, URL-safe random suffix used by persisted ids.
    pub fn generate() -> MultiDeviceResult<Self> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes)
            .map_err(|error| MultiDeviceError::GenerateId(error.to_string()))?;
        Self::parse(&URL_SAFE_NO_PAD.encode(bytes)).map_err(MultiDeviceError::Validation)
    }
}

impl VaultKeys {
    /// Generate independent secrets and member encryption keys.
    pub fn generate() -> MultiDeviceResult<Self> {
        Ok(Self {
            secrets_key: SymmetricKey::generate()?,
            members_key: SymmetricKey::generate()?,
        })
    }
}

impl AuthEnvelopes {
    pub fn parse(value: &str) -> MultiDeviceResult<Self> {
        serde_json::from_str(value).map_err(MultiDeviceError::AuthEnvelopeJson)
    }
}

impl JoinRequest {
    pub fn parse_json(value: &str) -> MultiDeviceResult<Self> {
        let join: Self = serde_json::from_str(value).map_err(MultiDeviceError::JoinRequestJson)?;
        join.validate()?;
        Ok(join.curr())
    }

    pub(super) fn validate(&self) -> MultiDeviceResult<()> {
        if self.public_key.try_app_id()? != self.device_id {
            return Err(MultiDeviceError::InvalidMemberId);
        }
        if self.signing_public_key.is_empty() {
            return Err(crate::ValidationError::DeviceSigningPublicKeyInvalid.into());
        }
        crate::DeviceSigningPublicKey::parse(self.signing_public_key.as_str())?;
        Ok(())
    }

    #[must_use]
    pub(super) fn curr(mut self) -> Self {
        self.signing_public_key =
            DeviceSigningPublicKeyVersions::V1(self.signing_public_key).curr();
        self
    }
}

/// Preserve the validated spelling for signed records. Derive IDs from the age recipient.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct DevicePublicKey(String);

impl From<Recipient> for DevicePublicKey {
    fn from(recipient: Recipient) -> Self {
        Self(recipient.to_string())
    }
}

impl TryFrom<String> for DevicePublicKey {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

/// The JavaScript device public key property requires the encoded recipient.
impl From<DevicePublicKey> for String {
    fn from(value: DevicePublicKey) -> Self {
        let DevicePublicKey(encoded) = value;
        encoded
    }
}

impl DevicePublicKey {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let key = raw.trim();
        key.parse::<Recipient>()
            .map(|_| Self(key.to_owned()))
            .map_err(|_| ValidationError::DevicePublicKeyInvalid)
    }

    /// Authorization requires the exact wire value, without trimming or re-encoding.
    #[expect(
        clippy::match_bool,
        reason = "exact wire equality maps directly to a key validation result"
    )]
    pub fn require_matching_wire_key(&self, encoded: &str) -> ValidationResult<()> {
        let Self(validated) = self;
        match validated == encoded {
            true => Ok(()),
            false => Err(ValidationError::DevicePublicKeyInvalid),
        }
    }

    fn recipient(&self) -> MultiDeviceResult<Recipient> {
        let Self(encoded) = self;
        encoded
            .parse::<Recipient>()
            .map_err(|error| MultiDeviceError::InvalidRecipientPublicKey(error.to_string()))
    }

    pub fn try_app_id(&self) -> MultiDeviceResult<AppId> {
        Ok(AppKeyDerivation::app_id(&self.recipient()?))
    }

    pub fn auth_id(&self) -> MultiDeviceResult<AuthKeyId> {
        Ok(AppKeyDerivation::auth_id(&self.recipient()?))
    }

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encrypts serialized age plaintext bytes"
        )
    )]
    pub fn seal_bytes(&self, plaintext: &[u8]) -> MultiDeviceResult<AgeArmoredCiphertext> {
        AppKey::seal_recipient_bytes(plaintext, &self.recipient()?)
    }
}

impl AppKey {
    pub fn auth_record(
        &self,
        secrets_key: &SymmetricKey,
        members_key: &SymmetricKey,
    ) -> MultiDeviceResult<StoredSecretRecord> {
        AuthRecordIssuance::new(
            &self.auth_id(),
            secrets_key,
            members_key,
            &self.public_key(),
        )
        .issue()
    }

    pub(super) fn seal_recipient_bytes(
        plaintext: &[u8],
        recipient: &Recipient,
    ) -> MultiDeviceResult<AgeArmoredCiphertext> {
        AgeCiphertextSeal::new(plaintext, recipient).seal()
    }

    pub(super) fn open_identity_bytes(
        envelope: &AgeArmoredCiphertext,
        identity: &Identity,
    ) -> MultiDeviceResult<crate::DecryptedPlaintext> {
        AgeCiphertextOpen::new(envelope, identity).open()
    }

    pub(super) fn open_identity_raw_bytes(
        envelope: &AgeArmoredCiphertext,
        identity: &Identity,
    ) -> MultiDeviceResult<zeroize::Zeroizing<Vec<u8>>> {
        AgeCiphertextOpen::new(envelope, identity).open_bytes()
    }
}

impl AuthKeyId {
    #[must_use]
    pub fn member_record_key(&self) -> String {
        format!("member:{self}")
    }
}

impl VaultMetaState {
    /// Replace pending joins from a freshly fetched record set.
    pub fn replace_join_records(
        &mut self,
        fresh_records: &[StoredSecretRecord],
    ) -> MultiDeviceResult<()> {
        let mut joins = HashMap::new();
        for record in fresh_records {
            if let VaultMetaRecord::Join(device_id, join) = (record).classify()? {
                joins.insert(device_id, join);
            }
        }
        self.joins = joins;
        Ok(())
    }
}

/// Borrowed record state that keeps classification and key resolution together.
pub struct VaultRecordView<'a> {
    records: &'a [StoredSecretRecord],
}

impl<'a> VaultRecordView<'a> {
    #[must_use]
    pub const fn new(records: &'a [StoredSecretRecord]) -> Self {
        Self { records }
    }

    pub fn list_join_requests(&self) -> MultiDeviceResult<Vec<JoinRequest>> {
        self.records
            .iter()
            .filter_map(|record| match (record).classify() {
                Ok(VaultMetaRecord::Join(_, join)) => Some(Ok(join)),
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            })
            .collect()
    }

    pub fn has_multi_device_records(&self) -> MultiDeviceResult<bool> {
        for record in self.records {
            if !matches!((record).classify()?, VaultMetaRecord::Secret(..)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn user_records(&self) -> MultiDeviceResult<Vec<StoredSecretRecord>> {
        let mut user_records = Vec::new();
        for record in self.records {
            if matches!((record).classify()?, VaultMetaRecord::Secret(..)) {
                user_records.push(record.clone());
            }
        }
        Ok(user_records)
    }

    pub fn auth_envelopes(&self, identity: &AppKey) -> MultiDeviceResult<AuthEnvelopes> {
        let auth_id = identity.auth_id();
        let record = self
            .records
            .iter()
            .find(|entry| entry.key.as_str() == auth_id.as_str())
            .ok_or_else(|| MultiDeviceError::AuthEnvelopeNotFound {
                device_id: identity.app_id().to_string(),
                pk_id: auth_id.to_string(),
            })?;
        AuthEnvelopes::parse(record.value.as_str())
    }

    pub fn secrets_key(&self, identity: &AppKey) -> MultiDeviceResult<SymmetricKey> {
        let envelopes = self.auth_envelopes(identity)?;
        identity.decrypt_envelope(&envelopes.secrets_key)
    }

    pub fn members_key(&self, identity: &AppKey) -> MultiDeviceResult<SymmetricKey> {
        let envelopes = self.auth_envelopes(identity)?;
        identity.decrypt_envelope(&envelopes.members_key)
    }
}

impl VaultRecordView<'_> {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

pub struct AuthRecordIssuance<'a> {
    auth_id: &'a AuthKeyId,
    secrets_key: &'a SymmetricKey,
    members_key: &'a SymmetricKey,
    recipient_public: &'a DevicePublicKey,
}

impl<'a> AuthRecordIssuance<'a> {
    #[must_use]
    pub fn new(
        auth_id: &'a AuthKeyId,
        secrets_key: &'a SymmetricKey,
        members_key: &'a SymmetricKey,
        recipient_public: &'a DevicePublicKey,
    ) -> Self {
        Self {
            auth_id,
            secrets_key,
            members_key,
            recipient_public,
        }
    }

    pub fn issue(self) -> MultiDeviceResult<StoredSecretRecord> {
        let envelopes = AuthEnvelopes {
            secrets_key: self.secrets_key.seal_for(self.recipient_public)?,
            members_key: self.members_key.seal_for(self.recipient_public)?,
        };
        Ok(StoredSecretRecord {
            key: SecretId::from_vault_record(self.auth_id.as_str()),
            secret_type: RecordTypeDeclarationV1::Undeclared,
            value: StoredRecordPayload::from_trusted(
                serde_json::to_string(&envelopes)
                    .map_err(MultiDeviceError::AuthEnvelopesSerialize)?,
            ),
        })
    }
}

pub(super) struct AppKeyDerivation;

impl AppKeyDerivation {
    pub(super) fn app_id(recipient: &Recipient) -> AppId {
        let hash = Sha256::digest(recipient.to_string().as_bytes());
        let mut prefix = [0_u8; 8];
        for (output, input) in prefix.iter_mut().zip(hash) {
            *output = input;
        }
        AppId::from_sha256_prefix(prefix)
    }

    pub(super) fn auth_id(recipient: &Recipient) -> AuthKeyId {
        let hash = Sha256::digest(recipient.to_string().as_bytes());
        let mut digest = [0_u8; 32];
        digest.copy_from_slice(&hash);
        AuthKeyId::from_sha256_digest(&digest)
    }
}

struct AgeCiphertextSeal<'a> {
    plaintext: &'a [u8],
    recipient: &'a Recipient,
}

impl<'a> AgeCiphertextSeal<'a> {
    fn new(plaintext: &'a [u8], recipient: &'a Recipient) -> Self {
        Self {
            plaintext,
            recipient,
        }
    }

    fn seal(self) -> MultiDeviceResult<AgeArmoredCiphertext> {
        use age::armor::{ArmoredWriter, Format};

        let encryptor =
            age::Encryptor::with_recipients(iter::once(self.recipient as &dyn age::Recipient))
                .map_err(|error| {
                    MultiDeviceError::Age(AgeCryptoError::EncryptSetup(error.to_string()))
                })?;
        let mut armored = Vec::new();
        let armor_writer = ArmoredWriter::wrap_output(&mut armored, Format::AsciiArmor)
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::ArmorWrap(error.to_string())))?;
        let mut writer = encryptor
            .wrap_output(armor_writer)
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Encrypt(error.to_string())))?;
        writer
            .write_all(self.plaintext)
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Write(error.to_string())))?;
        writer
            .finish()
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Finish(error.to_string())))?
            .finish()
            .map_err(|error| {
                MultiDeviceError::Age(AgeCryptoError::ArmorFinish(error.to_string()))
            })?;
        let armored = String::from_utf8(armored).map_err(|error| {
            MultiDeviceError::Age(AgeCryptoError::InvalidUtf8Armor(error.to_string()))
        })?;
        Ok(AgeArmoredCiphertext::from_trusted_armored(armored))
    }
}

struct AgeCiphertextOpen<'a> {
    envelope: &'a AgeArmoredCiphertext,
    identity: &'a Identity,
}

impl<'a> AgeCiphertextOpen<'a> {
    fn new(envelope: &'a AgeArmoredCiphertext, identity: &'a Identity) -> Self {
        Self { envelope, identity }
    }

    fn open(self) -> MultiDeviceResult<crate::DecryptedPlaintext> {
        crate::DecryptedPlaintext::from_utf8(self.open_bytes()?)
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Read(error.to_string())))
    }

    fn open_bytes(self) -> MultiDeviceResult<zeroize::Zeroizing<Vec<u8>>> {
        use age::armor::ArmoredReader;

        let decryptor =
            age::Decryptor::new_buffered(ArmoredReader::new(self.envelope.as_str().as_bytes()))
                .map_err(|error| {
                    MultiDeviceError::Age(AgeCryptoError::DecryptSetup(error.to_string()))
                })?;
        let mut reader = decryptor
            .decrypt(iter::once(self.identity as &dyn age::Identity))
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Decrypt(error.to_string())))?;
        let mut decrypted = zeroize::Zeroizing::new(Vec::new());
        reader
            .read_to_end(&mut decrypted)
            .map_err(|error| MultiDeviceError::Age(AgeCryptoError::Read(error.to_string())))?;
        Ok(decrypted)
    }
}
