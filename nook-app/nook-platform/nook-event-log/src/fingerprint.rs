use serde::{Deserialize, Serialize};

const SECRET_VERSION_FINGERPRINT_SCHEME: &str = "hmac-sha256:v2:";

/// Opaque vault-keyed tag carried by event operations and projections.
///
/// The HMAC computation remains in `nook-core`, where plaintext secret domain
/// values live. The event log owns the serialized opaque value because it is
/// part of the immutable event schema.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, tsify::Tsify,
)]
#[tsify(type = "string")]
#[serde(try_from = "String")]
pub struct SecretFingerprint(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SecretFingerprintError {
    #[error("secret fingerprint must not be empty")]
    Empty,
}

impl SecretFingerprint {
    pub fn parse(value: &str) -> Result<Self, SecretFingerprintError> {
        if value.trim().is_empty() {
            return Err(SecretFingerprintError::Empty);
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn from_trusted(value: String) -> Self {
        assert!(
            !value.trim().is_empty(),
            "trusted secret fingerprint must not be empty"
        );
        Self(value)
    }

    /// Whether this fingerprint uses the current secret-version semantics.
    #[must_use]
    pub fn is_current_secret_version(&self) -> bool {
        self.0.starts_with(SECRET_VERSION_FINGERPRINT_SCHEME)
    }
}

impl TryFrom<String> for SecretFingerprint {
    type Error = SecretFingerprintError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

#[cfg(test)]
mod tests {
    use super::{SecretFingerprint, SecretFingerprintError};

    #[test]
    fn empty_fingerprints_are_rejected_at_the_wire_boundary() {
        assert_eq!(
            SecretFingerprint::parse(""),
            Err(SecretFingerprintError::Empty)
        );
        assert_eq!(
            SecretFingerprint::try_from("  ".to_owned()),
            Err(SecretFingerprintError::Empty)
        );
        assert!(serde_json::from_str::<SecretFingerprint>("\"\"").is_err());
    }
}
