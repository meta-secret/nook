#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Prefixed vault identifiers (`store_`, `secret_`, `key_`) for typed on-disk ids.

use crate::errors::{MultiDeviceResult, ValidationError, ValidationResult};
use crate::wire::{DecryptedBytes, UnlockedDeviceIdentity};
use crate::{
    AppKey, DeviceIdentitySecret, DeviceKeyDecryptionError, DeviceKeyProtectionError,
    DeviceKeyProtectionResult,
};
use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, AeadInOut, Nonce, Payload},
};
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

pub const STORE_ID_PREFIX: &str = "store_";
pub const SECRET_ID_PREFIX: &str = "secret_";
pub const AUTH_KEY_ID_PREFIX: &str = "key_";

const AUTH_DIGEST_LEN: usize = 64;

/// Compact random token suffix (`generate_id` — 11 chars, base64url).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CompactToken(String);

impl TryFrom<String> for CompactToken {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl CompactToken {
    pub fn parse(token: &str) -> ValidationResult<Self> {
        if !Self::is_valid(token) {
            return Err(ValidationError::StoreIdInvalid);
        }
        Ok(Self(token.to_owned()))
    }

    #[must_use]
    pub fn is_valid(token: &str) -> bool {
        token.len() == 11
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for CompactToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for CompactToken {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Short app-key fingerprint (16 hex chars — first 8 bytes of SHA256).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct AppId(String);

impl TryFrom<String> for AppId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl AppId {
    pub fn parse(id: &str) -> ValidationResult<Self> {
        if !Self::is_valid(id) {
            return Err(ValidationError::DeviceIdInvalid);
        }
        Ok(Self(id.to_owned()))
    }

    #[must_use]
    pub fn is_valid(id: &str) -> bool {
        id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
    }

    #[must_use]
    pub(crate) fn from_sha256_prefix(prefix: [u8; 8]) -> Self {
        Self(hex::encode(prefix))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for AppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for AppId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// The released passphrase format authenticates both the fixed purpose and
/// the app ID. Only these two cipher operations can observe that binding.
pub(crate) struct DevicePassphraseBinding<'a> {
    cipher: &'a Aes256Gcm,
    nonce: &'a Nonce<Aes256Gcm>,
    id: &'a AppId,
    aad: Vec<u8>,
}

pub(crate) struct DevicePassphraseEncryption<'a> {
    pub(crate) cipher: &'a Aes256Gcm,
    pub(crate) nonce: &'a Nonce<Aes256Gcm>,
}

impl AppId {
    pub(crate) fn bind_passphrase<'a>(
        &'a self,
        encryption: DevicePassphraseEncryption<'a>,
    ) -> DevicePassphraseBinding<'a> {
        const PURPOSE: &[u8] = b"nook/device-identity/v3/word-pin/scrypt-18-8-1/aes-256-gcm\0";
        let Self(encoded) = self;
        DevicePassphraseBinding {
            cipher: encryption.cipher,
            nonce: encryption.nonce,
            id: self,
            aad: [PURPOSE, encoded.as_bytes()].concat(),
        }
    }
}

impl DevicePassphraseEncryption<'_> {
    pub(crate) fn seal(self, app: &AppKey) -> DeviceKeyProtectionResult<Zeroizing<Vec<u8>>> {
        app.secret_string()
            .seal_for_device(app.app_id().bind_passphrase(self))
    }
}

impl DevicePassphraseBinding<'_> {
    pub(crate) fn seal_in_place(
        self,
        buffer: &mut Zeroizing<Vec<u8>>,
    ) -> DeviceKeyProtectionResult<()> {
        self.cipher
            .encrypt_in_place(self.nonce, &self.aad, &mut **buffer)
            .map_err(DeviceKeyProtectionError::Encrypt)
    }

    pub(crate) fn open(self, ciphertext: &[u8]) -> DeviceKeyProtectionResult<DeviceIdentitySecret> {
        let plaintext = Zeroizing::new(
            self.cipher
                .decrypt(
                    self.nonce,
                    Payload {
                        msg: ciphertext,
                        aad: &self.aad,
                    },
                )
                .map_err(DeviceKeyDecryptionError::Authentication)?,
        );
        UnlockedDeviceIdentity::try_from(DecryptedBytes(plaintext))?
            .require_device(self.id)
            .map(DeviceIdentitySecret::from)
    }
}

/// Vault store identifier (`store_{compact_token}`).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct StoreId(String);

/// Borrow the validated store identifier at the `IndexedDB` event row boundary.
impl<'a> From<&'a StoreId> for &'a str {
    fn from(StoreId(value): &'a StoreId) -> Self {
        value
    }
}

impl TryFrom<String> for StoreId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<CompactToken> for StoreId {
    fn from(CompactToken(token): CompactToken) -> Self {
        Self(format!("{STORE_ID_PREFIX}{token}"))
    }
}

impl StoreId {
    #[must_use]
    pub fn before_genesis_placeholder() -> Self {
        Self("store_abcdefghijk".to_owned())
    }

    pub fn from_raw_token(raw: &str) -> ValidationResult<Self> {
        let token = CompactToken::parse(raw)?;
        if AppId::parse(token.as_str()).is_ok() {
            return Err(ValidationError::StoreIdReserved);
        }
        Ok(token.into())
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let token = raw
            .strip_prefix(STORE_ID_PREFIX)
            .ok_or(ValidationError::StoreIdInvalid)?;
        Self::from_raw_token(token)
    }

    pub fn generate() -> MultiDeviceResult<Self> {
        Ok(Self::from_raw_token(CompactToken::generate()?.as_str())?)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for StoreId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for StoreId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// On-disk secret ID or one of the metadata keys sharing the signed row format.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct SecretId(String);

/// Pending join rows occupy the app-id namespace in vault storage.
impl From<&AppId> for SecretId {
    fn from(AppId(id): &AppId) -> Self {
        Self(id.clone())
    }
}

/// An authentication row uses the owning device's auth key as its exact storage key.
impl From<AuthKeyId> for SecretId {
    fn from(AuthKeyId(id): AuthKeyId) -> Self {
        Self(id)
    }
}

/// Only rows without a declared secret type enter metadata classification.
pub(crate) enum VaultMetadataKey {
    SentinelShare(AppId),
    Member(AuthKeyId),
    Auth(AuthKeyId),
    Join(AppId),
}

impl TryFrom<&SecretId> for VaultMetadataKey {
    type Error = crate::MultiDeviceError;

    fn try_from(SecretId(key): &SecretId) -> MultiDeviceResult<Self> {
        if let Some(id) = key.strip_prefix(crate::SENTINEL_SHARE_RECORD_PREFIX) {
            return Ok(Self::SentinelShare(AppId::parse(id)?));
        }
        if let Some(id) = key.strip_prefix(crate::MEMBER_RECORD_PREFIX) {
            return Ok(Self::Member(AuthKeyId::parse(id)?));
        }
        if let Ok(id) = AuthKeyId::parse(key) {
            return Ok(Self::Auth(id));
        }
        if let Ok(id) = AppId::parse(key) {
            return Ok(Self::Join(id));
        }
        Err(crate::MultiDeviceError::MissingSecretType)
    }
}

impl TryFrom<String> for SecretId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if AuthKeyId::is_valid(&value)
            || AppId::is_valid(&value)
            || value
                .strip_prefix(crate::MEMBER_RECORD_PREFIX)
                .is_some_and(AuthKeyId::is_valid)
            || value
                .strip_prefix(crate::SENTINEL_SHARE_RECORD_PREFIX)
                .is_some_and(AppId::is_valid)
        {
            return Ok(Self(value));
        }
        Self::parse(&value)
    }
}

impl From<CompactToken> for SecretId {
    fn from(CompactToken(token): CompactToken) -> Self {
        Self(format!("{SECRET_ID_PREFIX}{token}"))
    }
}

/// Strict user-secret identity for a displayed replacement decision.
/// Metadata rows share the on-disk SecretId type but cannot be selected.
#[derive(Debug, PartialEq, Eq)]
pub struct UserSecretId(SecretId);

impl TryFrom<SecretId> for UserSecretId {
    type Error = ValidationError;

    fn try_from(stored: SecretId) -> ValidationResult<Self> {
        stored.require_user_row()?;
        Ok(Self(stored))
    }
}

impl TryFrom<&str> for UserSecretId {
    type Error = ValidationError;

    fn try_from(raw: &str) -> ValidationResult<Self> {
        SecretId::parse(raw).map(Self)
    }
}

impl PartialEq<SecretId> for UserSecretId {
    fn eq(&self, stored: &SecretId) -> bool {
        self.0 == *stored
    }
}

impl From<UserSecretId> for SecretId {
    fn from(user: UserSecretId) -> Self {
        user.0
    }
}

/// An event may originate at a text boundary or from an existing typed record.
/// A stored identifier can name a metadata row. Both variants therefore require admission.
pub enum SecretMutationId {
    Submitted(String),
    Selected(SecretId),
}

impl From<String> for SecretMutationId {
    fn from(value: String) -> Self {
        Self::Submitted(value)
    }
}

impl From<SecretId> for SecretMutationId {
    fn from(id: SecretId) -> Self {
        Self::Selected(id)
    }
}

impl TryFrom<SecretMutationId> for SecretId {
    type Error = ValidationError;

    fn try_from(input: SecretMutationId) -> ValidationResult<Self> {
        match input {
            SecretMutationId::Submitted(raw) => Self::parse(&raw),
            SecretMutationId::Selected(id) => {
                id.require_user_row()?;
                Ok(id)
            }
        }
    }
}

pub enum SecretLabelMatch {
    Included,
    Excluded,
}

impl SecretId {
    /// Only a well-formed key for this device identifies a local envelope.
    #[must_use]
    pub fn classify_auth_record(&self, local_id: &AuthKeyId) -> AuthRecordKey {
        let Self(key) = self;
        let Some(digest) = key.strip_prefix(AUTH_KEY_ID_PREFIX) else {
            return AuthRecordKey::OtherRecord;
        };
        match AuthKeyId::from_digest_hex(digest) {
            Err(error) => AuthRecordKey::MalformedAuth(error),
            Ok(id) if &id == local_id => AuthRecordKey::Local(id),
            Ok(id) => AuthRecordKey::Foreign(id),
        }
    }

    /// Search only the label. Legacy app and auth-key rows are never searchable.
    pub fn match_visible_label(&self, folded_query: &str) -> SecretLabelMatch {
        let Self(label) = self;
        match label {
            value if AppId::is_valid(value) || AuthKeyId::is_valid(value) => {
                SecretLabelMatch::Excluded
            }
            value if folded_query.is_empty() || value.to_lowercase().contains(folded_query) => {
                SecretLabelMatch::Included
            }
            _ => SecretLabelMatch::Excluded,
        }
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let stored = Self(raw.to_owned());
        stored.require_user_row()?;
        Ok(stored)
    }

    fn require_user_row(&self) -> ValidationResult<()> {
        let Self(raw) = self;
        if raw.trim().is_empty() {
            return Err(ValidationError::SecretIdRequired);
        }
        let token = raw
            .strip_prefix(SECRET_ID_PREFIX)
            .ok_or(ValidationError::SecretIdInvalid)?;
        if !CompactToken::is_valid(token) {
            return Err(ValidationError::SecretIdInvalid);
        }
        if AppId::parse(token).is_ok() || AuthKeyId::is_valid(raw) {
            return Err(ValidationError::SecretIdReserved);
        }
        Ok(())
    }

    pub fn from_raw_token(raw: &str) -> ValidationResult<Self> {
        CompactToken::parse(raw).map(Self::from)
    }

    pub fn generate() -> MultiDeviceResult<Self> {
        Ok(Self::from_raw_token(CompactToken::generate()?.as_str())?)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }

    /// On-disk vault row label (user secret, auth, join, or member key).
    #[must_use]
    pub fn from_vault_record(raw: &str) -> Self {
        Self(raw.to_owned())
    }
}

impl fmt::Display for SecretId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SecretId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Device auth key identifier (`key_{sha256_hex}`).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct AuthKeyId(String);

/// An auth key identifies a candidate row. Envelope admission is a separate step.
pub enum AuthRecordKey {
    OtherRecord,
    MalformedAuth(ValidationError),
    Local(AuthKeyId),
    Foreign(AuthKeyId),
}

impl TryFrom<String> for AuthKeyId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl AuthKeyId {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let digest = Self::digest_from(raw)?;
        Self::from_digest_hex(digest)
    }

    pub fn from_digest_hex(digest_hex: &str) -> ValidationResult<Self> {
        if !Self::is_digest(digest_hex) {
            return Err(ValidationError::AuthKeyIdInvalid);
        }
        Ok(Self(format!("{AUTH_KEY_ID_PREFIX}{digest_hex}")))
    }

    #[must_use]
    pub(crate) fn from_sha256_digest(digest: &[u8; 32]) -> Self {
        Self(format!("{AUTH_KEY_ID_PREFIX}{}", hex::encode(digest)))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn digest(&self) -> ValidationResult<&str> {
        Self::digest_from(self.as_str())
    }

    #[must_use]
    pub fn is_valid(id: &str) -> bool {
        Self::digest_from(id).is_ok()
    }

    pub fn digest_from(id: &str) -> ValidationResult<&str> {
        let digest = id
            .strip_prefix(AUTH_KEY_ID_PREFIX)
            .ok_or(ValidationError::AuthKeyIdInvalid)?;
        if !Self::is_digest(digest) {
            return Err(ValidationError::AuthKeyIdInvalid);
        }
        Ok(digest)
    }

    fn is_digest(digest: &str) -> bool {
        digest.len() == AUTH_DIGEST_LEN && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for AuthKeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for AuthKeyId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "Abcdef_1234";
    const DEVICE_ID: &str = "0123456789abcdef";
    const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn auth_record_keys_distinguish_other_namespaces_from_invalid_digests() -> ValidationResult<()>
    {
        let auth_id = AuthKeyId::from_digest_hex(DIGEST)?;
        for other in [
            SecretId::from(&AppId::parse(DEVICE_ID)?),
            SecretId::from_raw_token(TOKEN)?,
            SecretId::from_vault_record(&auth_id.member_record_key()),
        ] {
            assert!(matches!(
                other.classify_auth_record(&auth_id),
                AuthRecordKey::OtherRecord
            ));
        }
        for invalid in [
            "key_",
            "key_not-a-digest",
            &format!("key_{}", "g".repeat(64)),
        ] {
            assert!(matches!(
                SecretId::from_vault_record(invalid).classify_auth_record(&auth_id),
                AuthRecordKey::MalformedAuth(ValidationError::AuthKeyIdInvalid)
            ));
        }
        let key = SecretId::from(auth_id.clone());
        assert!(matches!(
            key.classify_auth_record(&auth_id),
            AuthRecordKey::Local(id) if id == auth_id
        ));
        let other = AuthKeyId::from_digest_hex(&"b".repeat(64))?;
        assert!(matches!(
            key.classify_auth_record(&other),
            AuthRecordKey::Foreign(id) if id == auth_id
        ));
        Ok(())
    }

    #[test]
    fn compact_token_and_device_id_validate_expected_shapes() -> anyhow::Result<()> {
        let token = CompactToken::parse(TOKEN)?;
        assert_eq!(token.as_str(), TOKEN);
        assert_eq!(token.as_ref(), TOKEN);
        assert_eq!(token.to_string(), TOKEN);
        assert_eq!(token.clone().into_inner(), TOKEN);
        assert!(CompactToken::parse("too-short").is_err());
        assert!(CompactToken::parse("has/slash11").is_err());

        let device_id = AppId::parse(DEVICE_ID)?;
        assert_eq!(device_id.as_str(), DEVICE_ID);
        assert_eq!(device_id.as_ref(), DEVICE_ID);
        assert_eq!(device_id.to_string(), DEVICE_ID);
        assert_eq!(device_id.clone().into_inner(), DEVICE_ID);
        assert!(AppId::is_valid(DEVICE_ID));
        assert!(!AppId::is_valid("not-a-device"));
        Ok(())
    }

    #[test]
    fn store_ids_require_prefixed_input_and_reject_reserved_app_ids() -> anyhow::Result<()> {
        let token = CompactToken::parse(TOKEN)?;
        let store = StoreId::from(token);
        assert_eq!(store.as_str(), "store_Abcdef_1234");
        assert_eq!(store.as_ref(), store.as_str());
        assert_eq!(store.to_string(), store.as_str());
        assert_eq!(store.clone().into_inner(), store.as_str());

        assert_eq!(StoreId::from_raw_token(TOKEN)?, store);
        assert!(StoreId::parse(TOKEN).is_err());
        assert!(StoreId::parse(" store_Abcdef_1234 ").is_err());
        assert_eq!(StoreId::parse(store.as_str())?, store);
        assert!(StoreId::from_raw_token(DEVICE_ID).is_err());
        assert!(StoreId::parse("store_not-valid!").is_err());
        assert!(StoreId::generate()?.as_str().starts_with(STORE_ID_PREFIX));
        Ok(())
    }

    #[test]
    fn auth_key_ids_require_the_current_prefixed_format() -> anyhow::Result<()> {
        let auth = AuthKeyId::from_digest_hex(DIGEST)?;
        assert_eq!(auth.as_str(), format!("key_{DIGEST}"));
        assert_eq!(auth.digest()?, DIGEST);
        assert_eq!(auth.as_ref(), auth.as_str());
        assert_eq!(auth.to_string(), auth.as_str());
        assert_eq!(auth.clone().into_inner(), auth.as_str());

        assert_eq!(AuthKeyId::from_digest_hex(DIGEST)?, auth);
        assert!(AuthKeyId::parse(DIGEST).is_err());
        assert_eq!(AuthKeyId::parse(auth.as_str())?, auth);
        assert!(AuthKeyId::parse(&format!(" key_{DIGEST} ")).is_err());
        assert!(AuthKeyId::digest_from(DIGEST).is_err());
        assert!(AuthKeyId::is_valid(auth.as_str()));
        assert!(AuthKeyId::from_digest_hex("not-hex").is_err());
        Ok(())
    }

    #[test]
    fn secret_ids_require_the_current_prefixed_format() -> anyhow::Result<()> {
        let token = CompactToken::parse(TOKEN)?;
        let secret = SecretId::from(token);
        assert_eq!(secret.as_str(), "secret_Abcdef_1234");
        assert_eq!(secret.as_ref(), secret.as_str());
        assert_eq!(secret.to_string(), secret.as_str());
        assert_eq!(secret.clone().into_inner(), secret.as_str());

        assert_eq!(SecretId::from_raw_token(TOKEN)?, secret);
        assert_eq!(SecretId::parse(secret.as_str())?, secret);
        assert!(SecretId::parse("pass_Abcdef_1234").is_err());
        assert!(SecretId::parse(TOKEN).is_err());
        assert!(SecretId::parse("github.com").is_err());
        for invalid in [
            "github.com",
            "auth:key",
            "secret_wrong",
            "member:abcd",
            "sentinel_share:bad",
            " secret_Abcdef_1234 ",
        ] {
            assert!(SecretId::try_from(invalid.to_owned()).is_err());
        }
        let auth = AuthKeyId::from_digest_hex(DIGEST)?;
        let app = AppId::parse(DEVICE_ID)?;
        for current in [
            secret.to_string(),
            auth.to_string(),
            app.to_string(),
            auth.member_record_key(),
            AppId::sentinel_share_record_key(&app),
        ] {
            let wire = serde_json::Value::String(current);
            let stored: SecretId = serde_json::from_value(wire.clone())?;
            assert_eq!(serde_json::to_value(&stored)?, wire);
            let is_user = stored == secret;
            let user = UserSecretId::try_from(stored);
            if is_user {
                assert_eq!(SecretId::from(user?), secret);
            } else {
                assert!(user.is_err());
            }
        }
        assert!(SecretId::parse("").is_err());
        assert!(SecretId::parse(DEVICE_ID).is_err());
        assert!(SecretId::parse(DIGEST).is_err());
        assert!(SecretId::parse("store_Abcdef_1234").is_err());
        assert!(SecretId::generate()?.as_str().starts_with(SECRET_ID_PREFIX));
        Ok(())
    }
}
