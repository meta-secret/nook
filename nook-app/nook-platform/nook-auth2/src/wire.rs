//! Typed key-access and crypto strings.

use crate::errors::{
    MultiDeviceError, MultiDeviceResult, SigningSeedError, SymmetricKeyError, ValidationError,
    ValidationResult,
};
use age::pq::{Identity, Recipient};
use age::scrypt;
use age::secrecy::{ExposeSecret, SecretString};
use ed25519_dalek::{SigningKey, VerifyingKey};
use hmac::{Hmac, KeyInit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::str::Utf8Error;
use std::{fmt, mem};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

mod device_identity;
mod keyring;
mod metadata;
mod provider_credentials;
mod provider_names;
mod sealed_payload;
pub(crate) use device_identity::UnlockedDeviceIdentity;
pub use keyring::{
    BlankKeyringName, PasskeyObservedPlatform, SealableKeyringName, UnreadableCreatorPlatform,
};
pub use metadata::{
    DeviceSigningPublicKey, DeviceSigningPublicKeyV1, DeviceSigningPublicKeyVersions,
    DriveEnrollmentHint, IsoTimestamp, KeyringVaultEventId, Sha256Hex,
};
pub use provider_credentials::{GithubPat, GithubPatMask, ProviderPrincipal, ProviderTargetKey};
pub use provider_names::{MemberSealedName, ProjectedVaultName};
pub(crate) use sealed_payload::EnrollmentEncryption;
pub use sealed_payload::EpochRecoverySeal;

const AGE_ARMOR_MARKER: &str = "BEGIN AGE ENCRYPTED FILE";
const HEX_32_BYTE_LEN: usize = 64;

/// Only dropping the owner wipes the key. A live key must remain valid for cryptography.
/// Plaintext serialization belongs exclusively to the encrypted payload encoders.
///
/// ```compile_fail,E0277
/// use nook_auth2::SymmetricKey;
/// let expose = |key: &SymmetricKey| serde_json::to_string(key);
/// ```
#[derive(Clone, PartialEq, Eq, Deserialize, ZeroizeOnDrop)]
#[serde(try_from = "String")]
pub struct SymmetricKey(String);

impl SymmetricKey {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let key = raw.trim();
        Self::validate(key)?;
        Ok(Self(key.to_owned()))
    }

    fn validate(key: &str) -> ValidationResult<()> {
        match key.len() {
            HEX_32_BYTE_LEN if key.bytes().all(|byte| byte.is_ascii_hexdigit()) => Ok(()),
            _ => Err(SymmetricKeyError::Encoding.into()),
        }
    }

    pub fn generate() -> ValidationResult<Self> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut_slice()).map_err(SymmetricKeyError::Random)?;
        Ok(Self(hex::encode(bytes.as_slice())))
    }

    /// Seal the original hex text, including case, as required by existing envelopes.
    pub fn seal_for(&self, recipient: &DevicePublicKey) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let Self(material) = self;
        recipient.seal_bytes(material.as_bytes())
    }

    /// Callers supply their own domain separation and canonical message framing.
    pub fn hmac_sha256(&self) -> Result<Hmac<Sha256>, SymmetricKeyError> {
        let Self(material) = self;
        Hmac::<Sha256>::new_from_slice(material.as_bytes()).map_err(SymmetricKeyError::Hmac)
    }

    /// Independent roles must not reuse the same bytes under different hex casing.
    #[expect(
        clippy::match_bool,
        reason = "case-insensitive equality maps directly to a key validation result"
    )]
    pub fn require_distinct(&self, other: &Self) -> ValidationResult<()> {
        let Self(left) = self;
        let Self(right) = other;
        match left.eq_ignore_ascii_case(right) {
            true => Err(SymmetricKeyError::Reused.into()),
            false => Ok(()),
        }
    }

    pub(crate) fn scrypt_identity(&self) -> scrypt::Identity {
        let Self(material) = self;
        scrypt::Identity::new(SecretString::from(material.clone()))
    }

    pub(crate) fn scrypt_recipient(&self) -> scrypt::Recipient {
        let Self(material) = self;
        scrypt::Recipient::new(SecretString::from(material.clone()))
    }
}

impl TryFrom<String> for SymmetricKey {
    type Error = ValidationError;

    fn try_from(value: String) -> ValidationResult<Self> {
        let mut guarded = Zeroizing::new(value);
        let trimmed = guarded.trim();
        Self::validate(trimmed)?;
        match guarded.len() {
            HEX_32_BYTE_LEN => Ok(Self(mem::take(&mut *guarded))),
            _ => Ok(Self(trimmed.to_owned())),
        }
    }
}

impl TryFrom<DecryptedPlaintext> for SymmetricKey {
    type Error = ValidationError;

    fn try_from(mut plaintext: DecryptedPlaintext) -> ValidationResult<Self> {
        let DecryptedPlaintext(material) = &mut plaintext;
        Self::try_from(mem::take(material))
    }
}

impl fmt::Debug for SymmetricKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SymmetricKey([REDACTED])")
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct AgeArmoredCiphertext(String);

/// UTF-8 bytes occupied by one armored record, including its framing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ArmoredRecordSize(usize);

impl From<&AgeArmoredCiphertext> for ArmoredRecordSize {
    fn from(AgeArmoredCiphertext(armor): &AgeArmoredCiphertext) -> Self {
        Self(armor.len())
    }
}

impl From<usize> for ArmoredRecordSize {
    fn from(bytes: usize) -> Self {
        Self(bytes)
    }
}

impl ArmoredRecordSize {
    #[must_use]
    pub fn saturating_add(self, other: Self) -> Self {
        let Self(bytes) = self;
        let Self(extra) = other;
        Self(bytes.saturating_add(extra))
    }

    #[must_use]
    pub fn saturating_sub(self, other: Self) -> Self {
        let Self(bytes) = self;
        let Self(cost) = other;
        Self(bytes.saturating_sub(cost))
    }
}

impl AgeArmoredCiphertext {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Display for AgeArmoredCiphertext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for AgeArmoredCiphertext {
    fn as_ref(&self) -> &str {
        &self.0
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
            .map_err(|_static_label| ValidationError::DevicePublicKeyInvalid)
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

    /// Sentinel fingerprints bind the exact recipient spelling in the signed record.
    pub(crate) fn contribute_to_sentinel_fingerprint(&self, digest: &mut Sha256) {
        let Self(encoded) = self;
        digest.update(encoded.as_bytes());
    }

    pub(crate) fn recipient(&self) -> MultiDeviceResult<Recipient> {
        let Self(encoded) = self;
        encoded
            .parse::<Recipient>()
            .map_err(|_static_label| MultiDeviceError::InvalidRecipientPublicKey)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(from = "String")]
pub struct MemberLabel(String);

/// A visible keyring or vault name. Decrypted source material is wiped
/// before the display value crosses the provider boundary.
#[derive(
    Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, tsify::Tsify, ZeroizeOnDrop,
)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct ProviderDisplayName(String);

impl From<&str> for ProviderDisplayName {
    fn from(name: &str) -> Self {
        Self(name.trim().to_owned())
    }
}

impl ProviderDisplayName {
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }

    pub(crate) fn replicated_keyring(
        &self,
        app_key: &crate::AppKey,
    ) -> MultiDeviceResult<crate::Keyring> {
        match self.0.trim() {
            "" => Err(MultiDeviceError::KeyringLabelEmpty),
            label => crate::Keyring::create_with_app_key(
                label,
                app_key,
                crate::MemberLabelState::Unnamed,
            ),
        }
    }
}

impl MemberLabel {
    /// The provider's device list omits surrounding whitespace without
    /// changing the signed member label.
    #[must_use]
    pub fn trimmed(&self) -> Self {
        let Self(label) = self;
        Self(label.trim().to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }
}

impl From<&MemberLabel> for crate::MemberLabelState {
    fn from(MemberLabel(label): &MemberLabel) -> Self {
        match label.trim() {
            "" => Self::Unnamed,
            _ => Self::Named(label.clone()),
        }
    }
}

impl fmt::Display for MemberLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for MemberLabel {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(from = "String")]
pub struct OpaqueCiphertext(String);

impl OpaqueCiphertext {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }
}

impl From<AgeArmoredCiphertext> for OpaqueCiphertext {
    fn from(AgeArmoredCiphertext(armor): AgeArmoredCiphertext) -> Self {
        Self(armor)
    }
}

impl TryFrom<&OpaqueCiphertext> for AgeArmoredCiphertext {
    type Error = ValidationError;

    fn try_from(OpaqueCiphertext(ciphertext): &OpaqueCiphertext) -> ValidationResult<Self> {
        Self::parse(ciphertext)
    }
}

impl fmt::Display for OpaqueCiphertext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for OpaqueCiphertext {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Only a decryptor may turn bytes into decrypted plaintext.
///
/// ```compile_fail,E0277
/// use nook_auth2::DecryptedPlaintext;
/// use zeroize::Zeroizing;
/// let _ = DecryptedPlaintext::try_from(Zeroizing::new(Vec::<u8>::new()));
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Zeroize, ZeroizeOnDrop)]
pub struct DecryptedPlaintext(String);

impl DecryptedPlaintext {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }
}

/// Only the crate's decryptors can hand off plaintext for UTF-8 validation.
pub(crate) struct DecryptedBytes(pub(crate) Zeroizing<Vec<u8>>);

/// Move valid plaintext without copying it. Wipe malformed bytes before returning the error.
impl TryFrom<DecryptedBytes> for DecryptedPlaintext {
    type Error = Utf8Error;

    fn try_from(DecryptedBytes(mut bytes): DecryptedBytes) -> Result<Self, Self::Error> {
        String::from_utf8(mem::take(&mut *bytes))
            .map(Self)
            .map_err(|error| {
                let reason = error.utf8_error();
                error.into_bytes().zeroize();
                reason
            })
    }
}

impl fmt::Debug for DecryptedPlaintext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DecryptedPlaintext([REDACTED])")
    }
}

impl AsRef<str> for DecryptedPlaintext {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(
    Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, Zeroize, ZeroizeOnDrop,
)]
#[serde(try_from = "String")]
pub struct SigningSeedHex(String);

impl SigningSeedHex {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }
}

impl fmt::Debug for SigningSeedHex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SigningSeedHex([REDACTED])")
    }
}

impl AsRef<str> for SigningSeedHex {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl DecryptedPlaintext {
    pub fn zeroize_plaintext(&mut self) {
        self.0.zeroize();
    }
}

#[derive(
    Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, Zeroize, ZeroizeOnDrop,
)]
#[serde(try_from = "String")]
pub struct DeviceIdentitySecret(String);

impl DeviceIdentitySecret {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }

    #[must_use]
    pub(crate) fn from_identity(identity: &Identity) -> Self {
        Self(identity.to_string().expose_secret().to_owned())
    }
}

impl fmt::Debug for DeviceIdentitySecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceIdentitySecret([REDACTED])")
    }
}

impl AsRef<str> for DeviceIdentitySecret {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl AgeArmoredCiphertext {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        if !raw.contains(AGE_ARMOR_MARKER) {
            return Err(ValidationError::AgeArmoredInvalid);
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn from_trusted_armored(value: String) -> Self {
        Self(value)
    }
}

impl TryFrom<String> for AgeArmoredCiphertext {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl TryFrom<&DeviceIdentitySecret> for crate::AppKey {
    type Error = MultiDeviceError;

    fn try_from(DeviceIdentitySecret(encoded): &DeviceIdentitySecret) -> MultiDeviceResult<Self> {
        encoded
            .parse::<Identity>()
            .map(Self::derive_app_id)
            .map_err(|_static_label| {
                MultiDeviceError::InvalidDeviceIdentity(crate::DeviceIdentityFailure::Age)
            })
    }
}

impl DeviceIdentitySecret {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        Self::validate(raw.trim()).map(|secret| Self(secret.to_owned()))
    }

    fn validate(secret: &str) -> ValidationResult<&str> {
        secret
            .parse::<Identity>()
            .map(|_| secret)
            .map_err(|_static_label| ValidationError::DeviceIdentitySecretInvalid)
    }
}

impl TryFrom<String> for DeviceIdentitySecret {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = Self(value);
        let trimmed = Self::validate(value.as_str().trim())?;
        if trimmed.len() == value.as_str().len() {
            return Ok(value);
        }
        Ok(Self(trimmed.to_owned()))
    }
}

/// One sync-provider credential's text: a GitHub token, a Google Drive access
/// token, an iCloud web-auth token, or an S3 secret access key. It is the
/// plaintext while its provider is open and the age armor sealed to an app key
/// at rest. It is never blank and is kept exactly as written, because armor
/// line breaks matter. `Debug` is redacted, there is no `Display`, and the
/// text is wiped when the value is dropped or replaced.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, tsify::Tsify, Zeroize, ZeroizeOnDrop)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct ProviderSecretText(String);

impl TryFrom<&ProviderSecretText> for AgeArmoredCiphertext {
    type Error = ValidationError;

    /// Validate the complete recipient framing before copying any text into
    /// a ciphertext buffer. This does not authenticate the recipient.
    fn try_from(secret: &ProviderSecretText) -> ValidationResult<Self> {
        match secret {
            ProviderSecretText(text) if Self::is_recipient_envelope(text) => Ok(Self(text.clone())),
            ProviderSecretText(_) => Err(ValidationError::AgeArmoredInvalid),
        }
    }
}

/// Identifies the credential behind a provider cursor without retaining its plaintext.
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialGeneration(Sha256Hex);

impl From<&ProviderSecretText> for CredentialGeneration {
    fn from(ProviderSecretText(secret): &ProviderSecretText) -> Self {
        Self(Sha256Hex::from_bytes(secret.as_bytes()))
    }
}

/// `CloudKit` sends the current web credential trimmed as a query field.
/// The stored provider credential retains its original spelling.
pub struct CloudKitWebAuthToken<'a>(&'a ProviderSecretText);

impl<'a> From<&'a ProviderSecretText> for CloudKitWebAuthToken<'a> {
    fn from(secret: &'a ProviderSecretText) -> Self {
        Self(secret)
    }
}

impl Serialize for CloudKitWebAuthToken<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(ProviderSecretText(secret)) = self;
        serializer.serialize_str(secret.trim())
    }
}

impl ProviderSecretText {
    /// Seal the exact credential bytes without copying the plaintext.
    pub fn seal_for(&self, recipient: &DevicePublicKey) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let Self(text) = self;
        recipient.seal_bytes(text.as_bytes())
    }

    /// The text, for sealing, request signing, and the provider adapters.
    #[must_use]
    pub fn expose(&self) -> &str {
        let Self(text) = self;
        text
    }
}

impl TryFrom<AgeArmoredCiphertext> for ProviderSecretText {
    type Error = ValidationError;

    fn try_from(armored: AgeArmoredCiphertext) -> ValidationResult<Self> {
        let AgeArmoredCiphertext(text) = armored;
        Self::try_from(text)
    }
}

impl TryFrom<DecryptedPlaintext> for ProviderSecretText {
    type Error = ValidationError;

    fn try_from(mut plaintext: DecryptedPlaintext) -> ValidationResult<Self> {
        let DecryptedPlaintext(text) = &mut plaintext;
        Self::try_from(mem::take(text))
    }
}

/// A blank text, empty or whitespace only, names no credential.
impl TryFrom<String> for ProviderSecretText {
    type Error = ValidationError;
    fn try_from(text: String) -> ValidationResult<Self> {
        let secret = Self(text);
        match secret.expose().trim() {
            "" => Err(ValidationError::ProviderSecretRequired),
            _ => Ok(secret),
        }
    }
}

impl fmt::Debug for ProviderSecretText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ProviderSecretText([REDACTED])")
    }
}

impl SigningSeedHex {
    pub(crate) fn generate() -> Result<Self, getrandom::Error> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut_slice())?;
        Ok(Self(hex::encode(bytes.as_slice())))
    }

    /// Seal directly to the app, without exposing the seed text to storage.
    pub fn seal_for(&self, app_key: &crate::AppKey) -> MultiDeviceResult<AgeArmoredCiphertext> {
        let Self(seed) = self;
        app_key.seal_utf8(seed)
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let seed = raw.trim();
        Self::validate(seed)?;
        Ok(Self(seed.to_owned()))
    }

    fn validate(seed: &str) -> Result<(), SigningSeedError> {
        match seed.len() {
            HEX_32_BYTE_LEN if seed.bytes().all(|byte| byte.is_ascii_hexdigit()) => Ok(()),
            HEX_32_BYTE_LEN => Err(SigningSeedError::InvalidEncoding),
            _ => Err(SigningSeedError::InvalidLength),
        }
    }
}

impl TryFrom<DecryptedPlaintext> for SigningSeedHex {
    type Error = ValidationError;

    fn try_from(mut plaintext: DecryptedPlaintext) -> ValidationResult<Self> {
        let DecryptedPlaintext(text) = &mut plaintext;
        Self::try_from(mem::take(text))
    }
}

impl TryFrom<&SigningSeedHex> for SigningKey {
    type Error = ValidationError;

    fn try_from(SigningSeedHex(encoded): &SigningSeedHex) -> ValidationResult<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        hex::decode_to_slice(encoded, seed.as_mut_slice()).map_err(SigningSeedError::from)?;
        Ok(Self::from_bytes(&seed))
    }
}

impl From<&VerifyingKey> for DeviceSigningPublicKeyV1 {
    fn from(key: &VerifyingKey) -> Self {
        Self::Ed25519Hex(hex::encode(key.as_bytes()))
    }
}

impl TryFrom<&SigningSeedHex> for DeviceSigningPublicKeyV1 {
    type Error = ValidationError;

    fn try_from(seed: &SigningSeedHex) -> ValidationResult<Self> {
        let signer = SigningKey::try_from(seed)?;
        Ok(Self::from(&signer.verifying_key()))
    }
}

impl TryFrom<String> for SigningSeedHex {
    type Error = ValidationError;

    fn try_from(value: String) -> ValidationResult<Self> {
        let mut guarded = Zeroizing::new(value);
        let trimmed = guarded.trim();
        Self::validate(trimmed)?;
        match guarded.len() {
            HEX_32_BYTE_LEN => Ok(Self(mem::take(&mut *guarded))),
            _ => Ok(Self(trimmed.to_owned())),
        }
    }
}

impl From<MemberLabel> for crate::MemberLabelState {
    fn from(MemberLabel(label): MemberLabel) -> Self {
        match label.as_str() {
            "" => Self::Unnamed,
            _ => Self::Named(label),
        }
    }
}

impl From<String> for MemberLabel {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<AgeArmoredCiphertext> for crate::StoredRecordPayload {
    fn from(AgeArmoredCiphertext(ciphertext): AgeArmoredCiphertext) -> Self {
        Self::from(ciphertext)
    }
}

impl From<OpaqueCiphertext> for crate::StoredRecordPayload {
    fn from(OpaqueCiphertext(ciphertext): OpaqueCiphertext) -> Self {
        Self::from(ciphertext)
    }
}

impl From<String> for OpaqueCiphertext {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {
    use super::*;
    use crate::{AppKey, InviteSigningSeed};
    use age::pq::Identity;
    use age::secrecy::ExposeSecret;
    use std::cmp::Ordering;
    use tsify::Tsify;

    struct WipedOnDrop;
    impl WipedOnDrop {
        /// Compiles only for a type that wipes itself when dropped.
        const fn check<T: ZeroizeOnDrop>() {}
    }

    #[test]
    fn a_provider_secret_is_never_blank_and_keeps_its_text_exactly() -> anyhow::Result<()> {
        for blank in ["", " ", "\t\n"] {
            assert_eq!(
                ProviderSecretText::try_from(blank.to_owned()),
                Err(ValidationError::ProviderSecretRequired)
            );
        }
        let armor = "-----BEGIN AGE ENCRYPTED FILE-----\nYWdl\n-----END AGE ENCRYPTED FILE-----\n";
        assert_eq!(
            ProviderSecretText::try_from(armor.to_owned())?.expose(),
            armor
        );
        assert_eq!(
            ProviderSecretText::try_from(" kept exactly\n".to_owned())?.expose(),
            " kept exactly\n"
        );
        Ok(())
    }

    #[test]
    fn a_provider_secret_is_a_plain_string_on_the_wire_and_redacted_in_debug() -> anyhow::Result<()>
    {
        let secret = ProviderSecretText::try_from("TEST-ONLY-secret-not-real".to_owned())?;
        let wire = serde_json::to_value(&secret)?;
        assert_eq!(wire, serde_json::json!("TEST-ONLY-secret-not-real"));
        assert_eq!(serde_json::from_value::<ProviderSecretText>(wire)?, secret);
        assert!(serde_json::from_value::<ProviderSecretText>(serde_json::json!("  ")).is_err());
        assert_eq!(format!("{secret:?}"), "ProviderSecretText([REDACTED])");
        assert!(ProviderSecretText::DECL.ends_with("export type ProviderSecretText = string;"));
        Ok(())
    }

    #[test]
    fn a_provider_secret_wipes_its_text() -> anyhow::Result<()> {
        WipedOnDrop::check::<ProviderSecretText>();
        let mut secret = ProviderSecretText::try_from("TEST-ONLY-secret-not-real".to_owned())?;
        secret.zeroize();
        assert_eq!(secret.expose(), "");
        Ok(())
    }

    #[test]
    fn secret_owners_wipe_on_drop_and_plaintext_errors_omit_input() -> anyhow::Result<()> {
        WipedOnDrop::check::<SymmetricKey>();
        WipedOnDrop::check::<SigningSeedHex>();
        WipedOnDrop::check::<DeviceIdentitySecret>();
        WipedOnDrop::check::<DecryptedPlaintext>();
        let valid = Zeroizing::new(b"private-test-marker".to_vec());
        let allocation = valid.as_ptr();
        let DecryptedPlaintext(text) = &DecryptedPlaintext::try_from(DecryptedBytes(valid))?;
        assert_eq!(text.as_ptr(), allocation);
        let invalid = Zeroizing::new(b"private-test-marker\xff".to_vec());
        let Err(error) = DecryptedPlaintext::try_from(DecryptedBytes(invalid)) else {
            anyhow::bail!("invalid UTF-8 was admitted");
        };
        assert!(!format!("{error:?} {error}").contains("private-test-marker"));
        Ok(())
    }

    #[test]
    fn sealing_preserves_key_text_but_role_separation_compares_material() -> anyhow::Result<()> {
        let device = AppKey::generate();
        let mixed = SymmetricKey::try_from(format!(" {} ", "aB".repeat(32)))?;
        let lower = SymmetricKey::parse(&"ab".repeat(32))?;
        assert_ne!(mixed, lower);
        assert_eq!(
            mixed.require_distinct(&lower),
            Err(ValidationError::SymmetricKeyInvalid(
                SymmetricKeyError::Reused
            ))
        );
        mixed.require_distinct(&SymmetricKey::parse(&"cd".repeat(32))?)?;
        for key in [mixed, SymmetricKey::generate()?] {
            let envelope = key.seal_for(&device.public_key())?;
            assert_eq!(device.decrypt_envelope(&envelope)?, key);
            assert_eq!(format!("{key:?}"), "SymmetricKey([REDACTED])");
        }
        Ok(())
    }

    #[test]
    fn device_keys_parse_from_generated_identity() -> anyhow::Result<()> {
        let identity = Identity::generate();
        let public = identity.to_public().to_string();
        let encoded = identity.to_string();
        let secret = encoded.expose_secret();
        let pk = DevicePublicKey::parse(&public)?;
        assert!(public.starts_with("age1pq1"));
        assert_eq!(pk, DevicePublicKey::from(identity.to_public()));
        pk.require_matching_wire_key(&public)?;
        assert!(pk.require_matching_wire_key(&format!(" {public}")).is_err());
        assert_eq!(String::from(pk), public);
        let sk = DeviceIdentitySecret::parse(secret)?;
        assert_eq!(sk.as_str().cmp(secret), Ordering::Equal);
        assert_eq!(format!("{sk:?}"), "DeviceIdentitySecret([REDACTED])");
        Ok(())
    }

    #[test]
    fn invalid_key_and_ciphertext_strings_fail_validation() -> anyhow::Result<()> {
        assert!(SymmetricKey::parse("short").is_err());
        assert!(SymmetricKey::parse(&"zz".repeat(32)).is_err());
        assert!(matches!(
            InviteSigningSeed::try_from("short".to_owned()),
            Err(ValidationError::SymmetricKeyInvalid(
                SymmetricKeyError::InviteSeed(SigningSeedError::InvalidLength)
            ))
        ));
        assert!(AgeArmoredCiphertext::parse("plain text").is_err());
        assert!(DevicePublicKey::parse("not-an-age-recipient").is_err());
        assert!(DeviceIdentitySecret::parse("not-an-age-secret").is_err());
        assert!(SigningSeedHex::parse("short").is_err());
        assert!(SigningSeedHex::parse(&"zz".repeat(32)).is_err());
        assert!(IsoTimestamp::parse("").is_err());
        assert!(IsoTimestamp::parse("not-a-date").is_err());
        Ok(())
    }

    #[test]
    fn string_newtypes_expose_display_as_ref_and_inner_values() -> anyhow::Result<()> {
        let seed_hex = "ab".repeat(32);
        let seed = SigningSeedHex::parse(&seed_hex)?;
        assert_eq!(seed.as_str(), seed_hex);
        assert_eq!(seed.as_ref(), seed_hex);
        assert_eq!(format!("{seed:?}"), "SigningSeedHex([REDACTED])");
        assert_eq!(serde_json::to_string(&seed)?, format!("\"{seed_hex}\""));
        assert_eq!(seed.clone().into_inner(), seed_hex);

        let signer = SigningKey::from_bytes(&[0xab; 32]);
        let typed_seed = SigningSeedHex::try_from("aB".repeat(32))?;
        assert_eq!(
            DeviceSigningPublicKey::try_from(&typed_seed)?,
            DeviceSigningPublicKey::from(&signer)
        );
        let trusted_seed = SigningSeedHex::try_from(seed_hex.clone())?;
        assert_eq!(trusted_seed, seed);

        let label = MemberLabel::from("Laptop".to_owned());
        assert_eq!(label.as_str(), "Laptop");
        assert_eq!(label.as_ref(), "Laptop");
        assert_eq!(label.to_string(), "Laptop");
        assert_eq!(label.clone().into_inner(), "Laptop");
        let decoded_label: MemberLabel = serde_json::from_str("\"Laptop\"")?;
        assert_eq!(decoded_label, label);

        let opaque = OpaqueCiphertext::from("sealed".to_owned());
        assert_eq!(opaque.as_str(), "sealed");
        assert_eq!(opaque.as_ref(), "sealed");
        assert_eq!(opaque.to_string(), "sealed");
        assert_eq!(opaque.clone().into_inner(), "sealed");
        let decoded_opaque: OpaqueCiphertext = serde_json::from_str("\"sealed\"")?;
        assert_eq!(decoded_opaque, opaque);

        let plaintext =
            DecryptedPlaintext::try_from(DecryptedBytes(Zeroizing::new(b"secret".to_vec())))?;
        assert_eq!(plaintext.as_str(), "secret");
        assert_eq!(plaintext.as_ref(), "secret");
        assert_eq!(format!("{plaintext:?}"), "DecryptedPlaintext([REDACTED])");
        assert_eq!(plaintext.into_inner(), "secret");
        Ok(())
    }

    #[test]
    fn device_identity_secret_can_be_unwrapped_without_debug_leak() -> anyhow::Result<()> {
        let identity = Identity::generate();
        let encoded = identity.to_string();
        let secret = encoded.expose_secret();
        let wrapped = DeviceIdentitySecret::parse(secret)?;
        assert_eq!(wrapped.as_ref().cmp(secret), Ordering::Equal);
        assert_eq!(format!("{wrapped:?}"), "DeviceIdentitySecret([REDACTED])");
        let json = Zeroizing::new(serde_json::to_string(&wrapped)?);
        assert_eq!(
            serde_json::from_str::<DeviceIdentitySecret>(&json)?,
            wrapped
        );
        assert_eq!(
            Zeroizing::new(wrapped.into_inner()).as_str().cmp(secret),
            Ordering::Equal
        );
        Ok(())
    }
}
