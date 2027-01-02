//! Typed plaintext secret payloads.
//!
//! `nook-auth2` owns `SecretType` plus the opaque stored row shape because auth
//! metadata shares the same YAML row boundary. `nook-core` owns the plaintext
//! password-manager payloads and session records.

use super::authenticator::CheckedAuthenticator;
use super::passkey_authenticator::encoding::Es256KeyValidation;
use super::passkey_authenticator::{PasskeyAuthenticatorError, PasskeyAuthenticatorResult};
use super::personal_data::{
    AddressSecret, DomesticAccountSecret, IdentityDocumentSecret, InternationalAccountSecret,
    PersonSecret,
};
use super::secret_payload::{PasskeyFieldName, PasskeyPayloadError, SeedPhraseError};
use crate::errors::{SecretPayloadError, SecretPayloadResult};
use crate::vault_wire::SecretPayloadYaml;
use crate::{AuthenticatorSecret, CreditCardSecret, VaultYamlError};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::TryFromIntError;
use zeroize::{Zeroize, Zeroizing};

mod file_attachment;

pub use file_attachment::*;

pub use nook_auth2::{SecretType, StoredRecordPayload, StoredSecretRecord};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct LoginSecret {
    pub website_url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl fmt::Debug for LoginSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LoginSecret([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeySecret {
    pub website_url: String,
    pub key: String,
    pub expires_at: String,
}

impl fmt::Debug for ApiKeySecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ApiKeySecret([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct SeedPhraseSecret {
    pub name: String,
    pub seed: String,
}

impl fmt::Debug for SeedPhraseSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SeedPhraseSecret([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct SecureNoteSecret {
    pub title: String,
    pub note: String,
}

impl fmt::Debug for SecureNoteSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecureNoteSecret([REDACTED])")
    }
}

/// Version of the persisted website-passkey secret payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct PasskeySecretVersion(ObjectVersion);

impl PasskeySecretVersion {
    pub const CURRENT: Self = Self(PasskeySecret::VERSION);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnsupportedPasskeySecretVersion {
    #[error("unsupported passkey payload version")]
    Zero(#[from] TryFromIntError),
    #[error("unsupported passkey payload version")]
    Unsupported,
}

impl TryFrom<u32> for PasskeySecretVersion {
    type Error = UnsupportedPasskeySecretVersion;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match ObjectVersion::try_from(value)? {
            PasskeySecretV1::VERSION => Ok(Self(PasskeySecretV1::VERSION)),
            _ => Err(UnsupportedPasskeySecretVersion::Unsupported),
        }
    }
}

pub const PASSKEY_SECRET_VERSION: PasskeySecretVersion = PasskeySecretVersion::CURRENT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PasskeySignatureCount(u32);

impl PasskeySignatureCount {
    pub const ZERO: Self = Self(0);

    pub(super) fn append_to_authenticator_data(self, data: &mut Vec<u8>) {
        let Self(count) = self;
        data.extend_from_slice(&count.to_be_bytes());
    }

    pub(crate) fn checked_increment(self) -> PasskeyAuthenticatorResult<Self> {
        let Self(count) = self;
        count
            .checked_add(1)
            .map(Self)
            .ok_or(PasskeyAuthenticatorError::SignatureCounterExhausted)
    }
}

impl From<u32> for PasskeySignatureCount {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<PasskeySignatureCount> for u32 {
    fn from(value: PasskeySignatureCount) -> Self {
        value.0
    }
}

impl Zeroize for PasskeySignatureCount {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

const PASSKEY_CREDENTIAL_ID_MAX_LEN: usize = 1023;
const PASSKEY_USER_HANDLE_MAX_LEN: usize = 64;
const PASSKEY_PRIVATE_KEY_MAX_LEN: usize = 4096;
const PASSKEY_PUBLIC_KEY_MAX_LEN: usize = 2048;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct PasskeyPrivateKeyPkcs8(String);

impl fmt::Debug for PasskeyPrivateKeyPkcs8 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyPrivateKeyPkcs8([REDACTED])")
    }
}

impl TryFrom<String> for PasskeyPrivateKeyPkcs8 {
    type Error = SecretPayloadError;

    fn try_from(encoded: String) -> Result<Self, Self::Error> {
        let key = Self(encoded);
        PasskeySecret::validate_base64url_field(PasskeyEncodedField {
            name: PasskeyFieldName::PrivateKey,
            encoded: key.encoded(),
            minimum: 1,
            maximum: PASSKEY_PRIVATE_KEY_MAX_LEN,
        })?;
        Ok(key)
    }
}

impl PasskeyPrivateKeyPkcs8 {
    fn validate(&self) -> SecretPayloadResult<()> {
        PasskeySecret::validate_base64url_field(PasskeyEncodedField {
            name: PasskeyFieldName::PrivateKey,
            encoded: &self.0,
            minimum: 1,
            maximum: PASSKEY_PRIVATE_KEY_MAX_LEN,
        })?;
        self.validate_es256(Es256KeyValidation::PrivateKey)
            .map_err(PasskeyPayloadError::Key)
            .map_err(SecretPayloadError::from)
    }

    pub(crate) fn encoded(&self) -> &str {
        &self.0
    }

    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for PasskeyPrivateKeyPkcs8 {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct PasskeyPublicKeyCose(String);

impl fmt::Debug for PasskeyPublicKeyCose {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyPublicKeyCose([REDACTED])")
    }
}

impl TryFrom<String> for PasskeyPublicKeyCose {
    type Error = SecretPayloadError;

    fn try_from(encoded: String) -> Result<Self, Self::Error> {
        let key = Self(encoded);
        key.validate()?;
        Ok(key)
    }
}

impl PasskeyPublicKeyCose {
    fn validate(&self) -> SecretPayloadResult<()> {
        PasskeySecret::validate_base64url_field(PasskeyEncodedField {
            name: PasskeyFieldName::PublicKey,
            encoded: &self.0,
            minimum: 1,
            maximum: PASSKEY_PUBLIC_KEY_MAX_LEN,
        })
    }

    pub(crate) fn encoded(&self) -> &str {
        &self.0
    }

    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum PasskeyCredentialKey {
    Es256 {
        private_key_pkcs8: PasskeyPrivateKeyPkcs8,
        public_key_cose: PasskeyPublicKeyCose,
    },
}

impl fmt::Debug for PasskeyCredentialKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Es256 { .. } => formatter
                .debug_struct("Es256")
                .field("private_key_pkcs8", &"[REDACTED]")
                .field("public_key_cose", &"[REDACTED]")
                .finish(),
        }
    }
}

impl PasskeyCredentialKey {
    fn validate(&self) -> SecretPayloadResult<()> {
        match self {
            Self::Es256 {
                private_key_pkcs8,
                public_key_cose,
            } => {
                private_key_pkcs8.validate()?;
                public_key_cose.validate()?;
                private_key_pkcs8
                    .validate_es256(Es256KeyValidation::CredentialPair(public_key_cose))
                    .map_err(PasskeyPayloadError::Key)
                    .map_err(SecretPayloadError::from)
            }
        }
    }

    fn zeroize(&mut self) {
        match self {
            Self::Es256 {
                private_key_pkcs8,
                public_key_cose,
            } => {
                private_key_pkcs8.zeroize();
                public_key_cose.zeroize();
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PasskeySecretV1 {
    pub version: PasskeySecretVersion,
    pub rp_id: String,
    pub rp_name: String,
    pub credential_id: String,
    pub user_handle: String,
    pub user_name: String,
    pub user_display_name: String,
    pub key: PasskeyCredentialKey,
    pub signature_count: PasskeySignatureCount,
    pub discoverable: bool,
    pub backup_eligible: bool,
    pub backup_state: bool,
}

impl Versioned for PasskeySecretV1 {
    type Family = PasskeySecretVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type PasskeySecret = Current<PasskeySecretVersions>;

pub enum PasskeySecretVersions {
    V1(PasskeySecretV1),
}

impl VersionFamily for PasskeySecretVersions {
    type Current = PasskeySecretV1;
    const ID: ObjectId = ObjectId::PasskeySecret;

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

impl fmt::Debug for PasskeySecretV1 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PasskeySecret")
            .field("version", &self.version)
            .field("rp_id", &"[REDACTED]")
            .field("rp_name", &"[REDACTED]")
            .field("credential_id", &"[REDACTED]")
            .field("user_handle", &"[REDACTED]")
            .field("user_name", &"[REDACTED]")
            .field("user_display_name", &"[REDACTED]")
            .field("key", &self.key)
            .field("signature_count", &self.signature_count)
            .field("discoverable", &self.discoverable)
            .field("backup_eligible", &self.backup_eligible)
            .field("backup_state", &self.backup_state)
            .finish()
    }
}

/// Named values required by `PasskeySecret::validate_text_field`.
#[derive(Clone, Copy)]
struct PasskeyTextField<'a> {
    name: PasskeyFieldName,
    value: &'a str,
    minimum: usize,
    maximum: usize,
}

/// Named values required by `PasskeySecret::validate_base64url_field`.
#[derive(Clone, Copy)]
struct PasskeyEncodedField<'a> {
    name: PasskeyFieldName,
    encoded: &'a str,
    minimum: usize,
    maximum: usize,
}

/// Stored passkey member that failed vault validation. Carries no member value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PasskeyRecordField {
    RpId,
    RpName,
    CredentialId,
    UserHandle,
    UserName,
    UserDisplayName,
    Key,
    Discoverability,
    BackupState,
}

impl PasskeyRecordField {
    fn rejects(self) -> impl FnOnce(SecretPayloadError) -> PasskeyRecordRejection {
        move |error| PasskeyRecordRejection { field: self, error }
    }
}

/// A vault validation failure attributed to the passkey member that caused it.
#[derive(Debug)]
pub(crate) struct PasskeyRecordRejection {
    pub(crate) field: PasskeyRecordField,
    pub(crate) error: SecretPayloadError,
}

/// A resident credential with coherent backup flags and a validated key pair.
#[derive(Serialize)]
#[serde(transparent)]
pub(crate) struct CheckedPasskey<'a>(&'a PasskeySecretV1);

impl CheckedPasskey<'_> {
    pub(super) fn next_count(&self) -> PasskeyAuthenticatorResult<PasskeySignatureCount> {
        let Self(record) = self;
        record.signature_count.checked_increment()
    }
}

impl PasskeySecretV1 {
    pub fn validate(&self) -> SecretPayloadResult<()> {
        self.check()
            .map(|_| ())
            .map_err(|rejection| rejection.error)
    }

    /// Validate the record and name the first member the vault rejects.
    pub(crate) fn check(&self) -> Result<CheckedPasskey<'_>, PasskeyRecordRejection> {
        PasskeySecret::validate_rp_id(&self.rp_id).map_err(PasskeyRecordField::RpId.rejects())?;
        PasskeySecret::validate_text_field(PasskeyTextField {
            name: PasskeyFieldName::RpName,
            value: &self.rp_name,
            minimum: 1,
            maximum: 256,
        })
        .map_err(PasskeyRecordField::RpName.rejects())?;
        PasskeySecret::validate_base64url_field(PasskeyEncodedField {
            name: PasskeyFieldName::CredentialId,
            encoded: &self.credential_id,
            minimum: 16,
            maximum: PASSKEY_CREDENTIAL_ID_MAX_LEN,
        })
        .map_err(PasskeyRecordField::CredentialId.rejects())?;
        PasskeySecret::validate_base64url_field(PasskeyEncodedField {
            name: PasskeyFieldName::UserHandle,
            encoded: &self.user_handle,
            minimum: 1,
            maximum: PASSKEY_USER_HANDLE_MAX_LEN,
        })
        .map_err(PasskeyRecordField::UserHandle.rejects())?;
        PasskeySecret::validate_text_field(PasskeyTextField {
            name: PasskeyFieldName::UserName,
            value: &self.user_name,
            minimum: 1,
            maximum: 256,
        })
        .map_err(PasskeyRecordField::UserName.rejects())?;
        PasskeySecret::validate_text_field(PasskeyTextField {
            name: PasskeyFieldName::UserDisplayName,
            value: &self.user_display_name,
            minimum: 1,
            maximum: 256,
        })
        .map_err(PasskeyRecordField::UserDisplayName.rejects())?;
        self.key
            .validate()
            .map_err(PasskeyRecordField::Key.rejects())?;
        if let crate::PasskeyDiscoverability::NonDiscoverable =
            crate::PasskeyDiscoverability::from(self)
        {
            return Err(SecretPayloadError::from(
                PasskeyPayloadError::Discoverability,
            ))
            .map_err(PasskeyRecordField::Discoverability.rejects());
        }
        crate::PasskeyBackupStatus::try_from(self)
            .map_err(PasskeyRecordField::BackupState.rejects())?;
        Ok(CheckedPasskey(self))
    }

    pub fn zeroize_plaintext(&mut self) {
        self.rp_id.zeroize();
        self.rp_name.zeroize();
        self.credential_id.zeroize();
        self.user_handle.zeroize();
        self.user_name.zeroize();
        self.user_display_name.zeroize();
        self.key.zeroize();
        self.signature_count.zeroize();
        self.discoverable.zeroize();
        self.backup_eligible.zeroize();
        self.backup_state.zeroize();
    }
}

impl Drop for PasskeySecretV1 {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for PasskeySecretV1 {
    fn zeroize(&mut self) {
        self.zeroize_plaintext();
    }
}

impl PasskeySecretV1 {
    fn validate_text_field(request: PasskeyTextField<'_>) -> SecretPayloadResult<()> {
        let PasskeyTextField {
            name,
            value,
            minimum,
            maximum,
        } = request;
        let length = value.chars().count();
        if value.trim() != value || length < minimum || length > maximum {
            return Err(PasskeyPayloadError::TextLength(name).into());
        }
        if value.chars().any(char::is_control) {
            return Err(PasskeyPayloadError::Control(name).into());
        }
        Ok(())
    }
}

impl PasskeySecretV1 {
    fn validate_base64url_field(request: PasskeyEncodedField<'_>) -> SecretPayloadResult<()> {
        let PasskeyEncodedField {
            name,
            encoded,
            minimum,
            maximum,
        } = request;
        let mut decoded = Zeroizing::new(Vec::new());
        URL_SAFE_NO_PAD
            .decode_vec(encoded, &mut decoded)
            .map_err(|source| PasskeyPayloadError::Encoding(name, source.into()))?;
        if decoded.len() < minimum || decoded.len() > maximum {
            return Err(PasskeyPayloadError::ByteLength(name).into());
        }
        if Zeroizing::new(URL_SAFE_NO_PAD.encode(&decoded)).as_str() != encoded {
            return Err(PasskeyPayloadError::Noncanonical(name).into());
        }
        Ok(())
    }
}

impl PasskeySecretV1 {
    fn validate_rp_id(rp_id: &str) -> SecretPayloadResult<()> {
        PasskeySecret::validate_text_field(PasskeyTextField {
            name: PasskeyFieldName::RpId,
            value: rp_id,
            minimum: 1,
            maximum: 253,
        })?;
        if rp_id == "localhost" {
            return Ok(());
        }
        if !rp_id.is_ascii()
            || rp_id.starts_with('.')
            || rp_id.ends_with('.')
            || !rp_id.contains('.')
            || rp_id.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
        {
            return Err(PasskeyPayloadError::Domain.into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize)]
#[serde(rename_all = "kebab-case")]
pub enum SecretValue {
    Login(LoginSecret),
    ApiKey(ApiKeySecret),
    SeedPhrase(SeedPhraseSecret),
    SecureNote(SecureNoteSecret),
    Passkey(PasskeySecret),
    Authenticator(AuthenticatorSecret),
    CreditCard(CreditCardSecret),
    FileAttachment(FileAttachmentSecret),
    Person(PersonSecret),
    Address(AddressSecret),
    IdentityDocument(IdentityDocumentSecret),
    InternationalAccount(InternationalAccountSecret),
    DomesticAccount(DomesticAccountSecret),
}

impl From<&SecretValue> for nook_auth2::SecretTypeV1 {
    fn from(value: &SecretValue) -> Self {
        match value {
            SecretValue::Login(_) => Self::Login,
            SecretValue::ApiKey(_) => Self::ApiKey,
            SecretValue::SeedPhrase(_) => Self::SeedPhrase,
            SecretValue::SecureNote(_) => Self::SecureNote,
            SecretValue::Passkey(_) => Self::Passkey,
            SecretValue::Authenticator(_) => Self::Authenticator,
            SecretValue::CreditCard(_) => Self::CreditCard,
            SecretValue::FileAttachment(_) => Self::FileAttachment,
            SecretValue::Person(_) => Self::Person,
            SecretValue::Address(_) => Self::Address,
            SecretValue::IdentityDocument(_) => Self::IdentityDocument,
            SecretValue::InternationalAccount(_) => Self::InternationalAccount,
            SecretValue::DomesticAccount(_) => Self::DomesticAccount,
        }
    }
}

impl TryFrom<&SecretValue> for SecretPayloadYaml {
    type Error = SecretPayloadError;

    fn try_from(secret: &SecretValue) -> Result<Self, Self::Error> {
        let yaml = match secret {
            SecretValue::Login(value) => serde_yaml::to_string(value),
            SecretValue::ApiKey(value) => serde_yaml::to_string(value),
            SecretValue::SeedPhrase(value) => serde_yaml::to_string(value),
            SecretValue::SecureNote(value) => serde_yaml::to_string(value),
            SecretValue::Passkey(value) => {
                let checked = value.check().map_err(|rejection| rejection.error)?;
                serde_yaml::to_string(&checked)
            }
            SecretValue::Authenticator(value) => {
                serde_yaml::to_string(&CheckedAuthenticator::try_from(value)?)
            }
            SecretValue::CreditCard(value) => serde_yaml::to_string(value),
            SecretValue::FileAttachment(value) => {
                serde_yaml::to_string(&file_attachment::CheckedAttachment::try_from(value)?)
            }
            SecretValue::Person(value) => serde_yaml::to_string(value),
            SecretValue::Address(value) => serde_yaml::to_string(value),
            SecretValue::IdentityDocument(value) => serde_yaml::to_string(value),
            SecretValue::InternationalAccount(value) => serde_yaml::to_string(value),
            SecretValue::DomesticAccount(value) => serde_yaml::to_string(value),
        }
        // The YAML writer's error can retain the entire rejected UTF-8 buffer.
        .map_err(VaultYamlError::from)
        .map_err(SecretPayloadError::Serialize)?;
        Ok(Self::from(yaml))
    }
}

struct SecretDocument<'a> {
    secret_type: SecretType,
    yaml: serde_yaml::Deserializer<'a>,
}

// serde_yaml diagnostics can contain the rejected scalar and its path. Keep
// the precise payload kind and location at this plaintext decoding boundary.
impl TryFrom<SecretDocument<'_>> for SecretValue {
    type Error = SecretPayloadError;

    fn try_from(document: SecretDocument<'_>) -> Result<Self, Self::Error> {
        let SecretDocument { secret_type, yaml } = document;
        match secret_type {
            SecretType::Login => Deserialize::deserialize(yaml)
                .map(Self::Login)
                .map_err(VaultYamlError::from)
                .map_err(SecretPayloadError::InvalidLogin),
            SecretType::ApiKey => Deserialize::deserialize(yaml)
                .map(Self::ApiKey)
                .map_err(VaultYamlError::from)
                .map_err(SecretPayloadError::InvalidApiKey),
            SecretType::SeedPhrase => {
                let secret: SeedPhraseSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SeedPhraseError::Yaml)?;
                Ok(Self::try_from(secret)?)
            }
            SecretType::SecureNote => Deserialize::deserialize(yaml)
                .map(Self::SecureNote)
                .map_err(VaultYamlError::from)
                .map_err(SecretPayloadError::InvalidSecureNote),
            SecretType::Passkey => {
                let stored = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidPasskeyYaml)?;
                let passkey = PasskeySecretVersions::V1(stored).curr();
                passkey.validate()?;
                Ok(Self::Passkey(passkey))
            }
            SecretType::Authenticator => {
                let secret: AuthenticatorSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidAuthenticator)?;
                Ok(Self::Authenticator(secret.normalize()?))
            }
            SecretType::CreditCard => {
                let secret: CreditCardSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidCreditCard)?;
                Ok(Self::CreditCard(secret.normalize()?))
            }
            SecretType::FileAttachment => {
                let secret: FileAttachmentSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidFileAttachmentYaml)?;
                secret.validate()?;
                Ok(Self::FileAttachment(secret))
            }
            SecretType::Person => {
                let secret: PersonSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidPerson)?;
                Ok(Self::Person(secret.normalize()?))
            }
            SecretType::Address => {
                let secret: AddressSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidAddress)?;
                Ok(Self::Address(secret.normalize()?))
            }
            SecretType::IdentityDocument => {
                let secret: IdentityDocumentSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidIdentityDocument)?;
                Ok(Self::IdentityDocument(secret.normalize()?))
            }
            SecretType::InternationalAccount => {
                let secret: InternationalAccountSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidInternationalAccount)?;
                Ok(Self::InternationalAccount(secret.normalize()?))
            }
            SecretType::DomesticAccount => {
                let secret: DomesticAccountSecret = Deserialize::deserialize(yaml)
                    .map_err(VaultYamlError::from)
                    .map_err(SecretPayloadError::InvalidDomesticAccount)?;
                Ok(Self::DomesticAccount(secret.normalize()?))
            }
        }
    }
}

impl SecretValue {
    pub fn from_yaml(
        secret_type: SecretType,
        yaml: &SecretPayloadYaml,
    ) -> SecretPayloadResult<Self> {
        Ok(yaml.decode_as(secret_type)?.value)
    }

    pub fn from_yaml_str(secret_type: SecretType, yaml: &str) -> SecretPayloadResult<Self> {
        Self::try_from(SecretDocument {
            secret_type,
            yaml: serde_yaml::Deserializer::from_str(yaml),
        })
    }

    pub fn zeroize_plaintext(&mut self) {
        self.zeroize();
    }
}

mod record;
pub use record::SecretRecord;

#[cfg(test)]
mod tests {
    use super::*;
    use nook_event_log::Base64EncodingError;
    use std::error::Error;

    #[test]
    fn credential_debug_is_redacted_and_explicit_cleanup_clears_the_payload() {
        let mut credentials = [
            SecretValue::Login(LoginSecret {
                website_url: "sensitive-site".into(),
                username: "sensitive-user".into(),
                password: "sensitive-password".into(),
                notes: "sensitive-notes".into(),
            }),
            SecretValue::ApiKey(ApiKeySecret {
                website_url: "sensitive-site".into(),
                key: "sensitive-token".into(),
                expires_at: "sensitive-date".into(),
            }),
            SecretValue::SeedPhrase(SeedPhraseSecret {
                name: "sensitive-name".into(),
                seed: "sensitive-seed".into(),
            }),
            SecretValue::SecureNote(SecureNoteSecret {
                title: "sensitive-title".into(),
                note: "sensitive-note".into(),
            }),
        ];
        for value in &mut credentials {
            let diagnostic = format!("{value:#?}");
            assert!(diagnostic.contains("[REDACTED]"));
            assert!(!diagnostic.contains("sensitive"));
            value.zeroize();
        }
        let [
            SecretValue::Login(login),
            SecretValue::ApiKey(api),
            SecretValue::SeedPhrase(seed),
            SecretValue::SecureNote(note),
        ] = &credentials
        else {
            panic!("cleanup must preserve the payload kinds");
        };
        assert!(login.username.is_empty() && login.password.is_empty() && login.notes.is_empty());
        assert!(api.key.is_empty() && seed.seed.is_empty() && note.note.is_empty());
    }

    #[test]
    fn passkey_version_preserves_scalars_and_rejects_unsupported_values() -> anyhow::Result<()> {
        assert_eq!(
            PasskeySecretVersion::try_from(u32::MAX),
            Err(UnsupportedPasskeySecretVersion::Unsupported)
        );
        let version = PasskeySecretVersion::CURRENT;
        assert_eq!(serde_json::to_string(&version)?, "1");
        assert_eq!(serde_yaml::to_string(&version)?.trim(), "1");
        assert_eq!(serde_json::from_str::<PasskeySecretVersion>("1")?, version);
        assert_eq!(serde_yaml::from_str::<PasskeySecretVersion>("1")?, version);
        for invalid in ["0", "2", "4294967296"] {
            assert!(serde_json::from_str::<PasskeySecretVersion>(invalid).is_err());
        }
        Ok(())
    }

    fn encoded(byte: u8, length: usize) -> String {
        URL_SAFE_NO_PAD.encode(vec![byte; length])
    }

    fn passkey() -> anyhow::Result<PasskeySecret> {
        let request = crate::PasskeyRegistrationRequest {
            origin: "https://accounts.example.com".to_owned(),
            challenge: encoded(1, 32),
            relying_party: crate::PasskeyRelyingParty {
                id: "accounts.example.com".to_owned(),
                name: "Example".to_owned(),
            },
            user: crate::PasskeyUser {
                id: encoded(2, 32),
                name: "alice@example.com".to_owned(),
                display_name: "Alice".to_owned(),
            },
            algorithms: vec![-7],
            exclude_credentials: Vec::new(),
            resident_key_required: true,
            user_verification: crate::PasskeyUserVerification::Required,
        };
        let mut passkey = request
            .prepare(&[])
            .and_then(crate::CheckedPasskeyRegistration::generate)?
            .credential;
        passkey.signature_count = 4.into();
        Ok(passkey)
    }

    #[test]
    fn passkey_payload_round_trips_as_versioned_yaml() -> anyhow::Result<()> {
        let value = SecretValue::Passkey(passkey()?);
        let yaml = SecretPayloadYaml::try_from(&value)?;
        let decoded = SecretValue::from_yaml(SecretType::Passkey, &yaml)?;

        assert!(
            decoded.eq(&value),
            "passkey round trip changed the credential"
        );
        assert_eq!(SecretPayloadYaml::try_from(&decoded)?, yaml);
        assert!(yaml.as_str().contains("version: 1"));
        assert!(yaml.as_str().contains("signatureCount: 4"));
        assert!(yaml.as_str().contains("rpId: accounts.example.com"));
        Ok(())
    }

    #[test]
    fn passkey_yaml_rejects_unknown_versions_before_use() -> anyhow::Result<()> {
        let mut credential = passkey()?;
        credential.version = PasskeySecretVersion(ObjectVersion::new(2));
        let yaml = Zeroizing::new(serde_yaml::to_string(&credential)?);
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Passkey, &yaml),
            Err(SecretPayloadError::InvalidPasskeyYaml(_))
        ));
        Ok(())
    }

    #[test]
    fn passkey_validation_rejects_invalid_domains_and_backup_state() -> anyhow::Result<()> {
        let mut invalid_domain = passkey()?;
        invalid_domain.rp_id = "https://example.com".to_owned();
        assert!(invalid_domain.validate().is_err());

        let mut invalid_backup = passkey()?;
        invalid_backup.backup_eligible = false;
        assert!(invalid_backup.validate().is_err());

        let mut non_discoverable = passkey()?;
        non_discoverable.discoverable = false;
        assert!(non_discoverable.validate().is_err());
        Ok(())
    }

    #[test]
    fn passkey_key_conversions_reject_malformed_text_without_echoing_it() {
        let invalid = "invalid+key-material";
        let Err(SecretPayloadError::InvalidPasskey { reason }) =
            PasskeyPrivateKeyPkcs8::try_from(invalid.to_owned())
        else {
            panic!("expected a private key rejection");
        };
        assert_eq!(
            reason.to_string(),
            "ES256 private key is not canonical base64url"
        );
        assert!(matches!(
            reason
                .source()
                .and_then(|cause| cause.downcast_ref::<Base64EncodingError>()),
            Some(Base64EncodingError::InvalidCharacter)
        ));
        assert!(reason.source().and_then(Error::source).is_none());
        let Err(SecretPayloadError::InvalidPasskey { reason }) =
            PasskeyPublicKeyCose::try_from(invalid.to_owned())
        else {
            panic!("expected a public key rejection");
        };
        assert_eq!(
            reason.to_string(),
            "ES256 public key is not canonical base64url"
        );
        assert!(matches!(
            reason
                .source()
                .and_then(|cause| cause.downcast_ref::<Base64EncodingError>()),
            Some(Base64EncodingError::InvalidCharacter)
        ));
        assert!(reason.source().and_then(Error::source).is_none());
    }

    #[test]
    fn passkey_validation_rejects_noncanonical_or_wrong_length_binary_fields() -> anyhow::Result<()>
    {
        let mut padded = passkey()?;
        padded.credential_id.push('=');
        assert!(padded.validate().is_err());

        let mut short_user_handle = passkey()?;
        short_user_handle.user_handle = encoded(7, 0);
        assert!(short_user_handle.validate().is_err());
        Ok(())
    }

    #[test]
    fn passkey_debug_and_zeroize_do_not_retain_private_material() -> anyhow::Result<()> {
        let mut value = SecretValue::Passkey(passkey()?);
        let debug = format!("{value:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains(&encoded(3, 96)));
        assert!(!debug.contains(&encoded(1, 32)));

        value.zeroize_plaintext();
        let SecretValue::Passkey(value) = value else {
            panic!("expected passkey");
        };
        assert!(value.credential_id.is_empty());
        assert!(value.user_handle.is_empty());
        match &value.key {
            PasskeyCredentialKey::Es256 {
                private_key_pkcs8,
                public_key_cose,
            } => {
                assert!(private_key_pkcs8.0.is_empty());
                assert!(public_key_cose.0.is_empty());
            }
        }
        Ok(())
    }
}
