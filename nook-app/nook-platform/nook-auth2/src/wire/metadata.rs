//! Validated public digests, signing keys, and timestamps.

use super::HEX_32_BYTE_LEN;
use crate::errors::{ValidationError, ValidationResult};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionFamily, Versioned, VersionedObject,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

/// Bare SHA-256 hex digest (64 chars).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct Sha256Hex(String);

/// Compare the exact encoded digest without normalizing the supplied text.
impl PartialEq<str> for Sha256Hex {
    fn eq(&self, encoded: &str) -> bool {
        let Self(value) = self;
        value == encoded
    }
}

impl Sha256Hex {
    /// Protocols that bind a canonical digest reject alternate hex spellings.
    pub fn require_lowercase(&self) -> ValidationResult<()> {
        let Self(text) = self;
        match text.len() {
            HEX_32_BYTE_LEN
                if text
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) =>
            {
                Ok(())
            }
            _ => Err(ValidationError::Sha256HexInvalid),
        }
    }

    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let hex = raw.trim();
        if hex.len() != HEX_32_BYTE_LEN || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ValidationError::Sha256HexInvalid);
        }
        Ok(Self(hex.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        Self(value)
    }

    #[must_use]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: hashes arbitrary payload bytes into a validated digest"
        )
    )]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self(hex::encode(Sha256::digest(bytes)))
    }
}

/// The complete unencrypted discovery header. Only serialization lowers
/// the digest and timestamp to the existing JSON scalar fields.
#[derive(Serialize)]
pub struct DriveEnrollmentHint {
    entry_id: Sha256Hex,
    entry_label: crate::EnrollmentEntryLabel,
    issued_at: IsoTimestamp,
}

impl crate::EnrollmentEmail<'_> {
    fn discovery_id(self, issued_at: &str) -> Sha256Hex {
        let email = self.value.trim().to_ascii_lowercase();
        Sha256Hex::from_bytes(format!("{issued_at}\n{email}").as_bytes())
    }
}

impl IsoTimestamp {
    #[must_use]
    pub fn drive_hint(&self, account: crate::EnrollmentEmail<'_>) -> DriveEnrollmentHint {
        let Self(issued_at) = self;
        DriveEnrollmentHint {
            entry_id: account.discovery_id(issued_at),
            entry_label: crate::EnrollmentEntryLabel::Unlabeled,
            issued_at: self.clone(),
        }
    }
}

impl Sha256Hex {
    /// Compare the exact wire spelling. Trimming or case folding would let a
    /// different entry identifier select this invitation.
    fn check_entry(&self, envelope: &crate::EnrollmentCodeEnvelope) -> crate::EnrollmentResult<()> {
        if self.0 != envelope.entry_id {
            return Err(crate::EnrollmentCodeError::Invalid.into());
        }
        Ok(())
    }
}

impl crate::EnrollmentCodeEnvelope {
    /// A discovery hint selects a candidate. Only a decrypted grant authorizes it.
    pub fn check_drive_hint(
        &self,
        account: crate::EnrollmentEmail<'_>,
    ) -> crate::EnrollmentResult<()> {
        account.discovery_id(&self.issued_at).check_entry(self)
    }
}

impl fmt::Display for Sha256Hex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for Sha256Hex {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Sha256Hex {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

/// Content-addressed event reference used to version a keyring-owned vault DEK.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct KeyringVaultEventId(String);

impl KeyringVaultEventId {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let value = raw.trim();
        let Some(digest) = value.strip_prefix("sha256u:") else {
            return Err(ValidationError::KeyringVaultEventIdInvalid);
        };
        if digest.len() != 43
            || !digest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(ValidationError::KeyringVaultEventIdInvalid);
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for KeyringVaultEventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for KeyringVaultEventId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for KeyringVaultEventId {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

/// Ed25519 verifying-key state used by persisted membership and event records.
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Deserialize,
    Serialize,
    tsify::Tsify,
)]
#[tsify(type = "string", rename = "DeviceSigningPublicKey")]
#[serde(try_from = "String", into = "String")]
pub enum DeviceSigningPublicKeyV1 {
    #[default]
    Unavailable,
    Ed25519Hex(String),
}

pub type DeviceSigningPublicKey = Current<DeviceSigningPublicKeyVersions>;

impl Versioned for DeviceSigningPublicKeyV1 {
    type Family = DeviceSigningPublicKeyVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub enum DeviceSigningPublicKeyVersions {
    V1(DeviceSigningPublicKeyV1),
}

impl VersionFamily for DeviceSigningPublicKeyVersions {
    type Current = DeviceSigningPublicKeyV1;
    const ID: ObjectId = ObjectId::DeviceSigningPublicKey;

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

impl DeviceSigningPublicKeyV1 {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let hex = raw.trim();
        if hex.is_empty() {
            return Ok(Self::Unavailable);
        }
        if hex.len() != HEX_32_BYTE_LEN || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ValidationError::DeviceSigningPublicKeyInvalid);
        }
        Ok(Self::Ed25519Hex(hex.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unavailable => "",
            Self::Ed25519Hex(value) => value,
        }
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        match self {
            Self::Unavailable => String::new(),
            Self::Ed25519Hex(value) => value,
        }
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        if value.is_empty() {
            Self::Unavailable
        } else {
            Self::Ed25519Hex(value)
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Unavailable)
    }
}

impl fmt::Display for DeviceSigningPublicKeyV1 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl AsRef<str> for DeviceSigningPublicKeyV1 {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<DeviceSigningPublicKeyV1> for String {
    fn from(value: DeviceSigningPublicKeyV1) -> Self {
        value.into_inner()
    }
}

impl TryFrom<String> for DeviceSigningPublicKeyV1 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

/// RFC 3339 timestamp string (`created_at`, `enrolled_at`, `requested_at`, ...).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, tsify::Tsify, Serialize,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct IsoTimestamp(String);

impl IsoTimestamp {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let timestamp = raw.trim();
        if timestamp.is_empty() {
            return Err(ValidationError::IsoTimestampInvalid);
        }
        if !timestamp.contains('T') && !timestamp.chars().any(|ch| ch.is_ascii_digit()) {
            return Err(ValidationError::IsoTimestampInvalid);
        }
        Ok(Self(timestamp.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Display for IsoTimestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for IsoTimestamp {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for IsoTimestamp {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_parse_and_serde() -> anyhow::Result<()> {
        let hex = Sha256Hex::from_trusted("deadbeef".repeat(8));
        assert_eq!(Sha256Hex::parse(hex.as_str())?, hex);
        assert!(Sha256Hex::parse("short").is_err());
        let roundtripped: Sha256Hex = serde_json::from_str(&serde_json::to_string(&hex)?)?;
        assert_eq!(roundtripped, hex);
        Ok(())
    }

    #[test]
    fn keyring_vault_event_id_parse_and_serde() -> anyhow::Result<()> {
        let event_id = KeyringVaultEventId::parse(&format!("sha256u:{}", "a".repeat(43)))?;
        assert!(
            KeyringVaultEventId::parse(event_id.as_str().trim_start_matches("sha256u:")).is_err()
        );
        assert!(KeyringVaultEventId::parse("sha256u:short").is_err());
        let roundtripped: KeyringVaultEventId =
            serde_json::from_str(&serde_json::to_string(&event_id)?)?;
        assert_eq!(roundtripped, event_id);
        Ok(())
    }

    #[test]
    fn device_signing_public_key_names_unavailable_and_ed25519_states() -> anyhow::Result<()> {
        assert_eq!(
            DeviceSigningPublicKey::parse("")?,
            DeviceSigningPublicKey::Unavailable
        );
        let key = DeviceSigningPublicKey::from_trusted("ab".repeat(32));
        assert!(matches!(&key, DeviceSigningPublicKey::Ed25519Hex(_)));
        assert_eq!(DeviceSigningPublicKey::parse(key.as_str())?, key);
        assert!(DeviceSigningPublicKey::parse("not-hex").is_err());
        Ok(())
    }

    #[test]
    fn timestamp_and_signing_key_roundtrip_through_serde() -> anyhow::Result<()> {
        let timestamp = IsoTimestamp::parse("2026-07-07T03:00:00Z")?;
        assert_eq!(timestamp.as_str(), "2026-07-07T03:00:00Z");
        assert_eq!(timestamp.as_ref(), timestamp.as_str());
        assert_eq!(timestamp.to_string(), timestamp.as_str());
        assert_eq!(timestamp.clone().into_inner(), timestamp.as_str());
        assert_eq!(
            IsoTimestamp::from_trusted(timestamp.as_str().to_owned()),
            timestamp
        );
        let decoded: IsoTimestamp = serde_json::from_str(&serde_json::to_string(&timestamp)?)?;
        assert_eq!(decoded, timestamp);

        let signing = DeviceSigningPublicKey::parse(&"cd".repeat(32))?;
        assert!(!signing.is_empty());
        assert_eq!(signing.as_ref(), signing.as_str());
        assert_eq!(signing.to_string(), signing.as_str());
        assert_eq!(signing.clone().into_inner(), signing.as_str());
        let decoded: DeviceSigningPublicKey =
            serde_json::from_str(&serde_json::to_string(&signing)?)?;
        assert_eq!(decoded, signing);
        Ok(())
    }
}
