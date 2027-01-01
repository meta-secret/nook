use super::{
    CREDENTIAL_ID_MAX_LEN, DeviceKeyProtectionError, DeviceKeyProtectionResult, PRF_INPUT_LEN,
    PRF_OUTPUT_LEN, USER_HANDLE_MAX_LEN,
};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::{ZeroizeOnDrop, Zeroizing};

/// The first eight digest bytes, in the stable order used by stored profiles.
#[derive(Clone, PartialEq, Eq)]
struct ProfileDigest {
    bytes: [u8; 8],
}

impl From<&[u8]> for ProfileDigest {
    fn from(value: &[u8]) -> Self {
        let mut bytes = [0; 8];
        for (slot, byte) in bytes.iter_mut().zip(Sha256::digest(value)) {
            *slot = byte;
        }
        Self { bytes }
    }
}

/// Non-authoritative correlation evidence for a passkey credential.
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialFingerprint(ProfileDigest);

impl From<&WebAuthnCredentialId> for CredentialFingerprint {
    fn from(WebAuthnCredentialId(bytes): &WebAuthnCredentialId) -> Self {
        Self(bytes.as_slice().into())
    }
}

impl From<&[u8]> for CredentialFingerprint {
    /// The unlock browser report only supplies display metadata. It does not
    /// admit a credential ID for use by a registration or recovery ceremony.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: hashes the browser WebAuthn rawId ArrayBuffer"
        )
    )]
    fn from(raw_id: &[u8]) -> Self {
        Self(raw_id.into())
    }
}

/// Opaque display and storage label. Legacy labels stay byte-for-byte intact.
/// A submitted label only acquires meaning when matched against a live credential.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, tsify::Tsify,
)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct CredentialLabel(String);

impl From<&str> for CredentialLabel {
    fn from(submitted: &str) -> Self {
        Self(submitted.to_owned())
    }
}

impl From<CredentialFingerprint> for CredentialLabel {
    fn from(CredentialFingerprint(digest): CredentialFingerprint) -> Self {
        Self(format!("passkey_{}", hex::encode(digest.bytes)))
    }
}

/// Only a stored profile requires a nonblank credential label. A stale or
/// empty browser submission must still go through the live transaction guard.
#[derive(PartialEq, Eq)]
pub enum CredentialLabelPresence {
    Blank,
    Supplied,
}

impl From<&CredentialLabel> for CredentialLabelPresence {
    fn from(CredentialLabel(label): &CredentialLabel) -> Self {
        match label.trim() {
            "" => Self::Blank,
            _ => Self::Supplied,
        }
    }
}

/// The eight characters people compare by eye in a keyring choice.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct CredentialHint(String);

impl From<&CredentialLabel> for CredentialHint {
    fn from(CredentialLabel(label): &CredentialLabel) -> Self {
        let body = label.strip_prefix("passkey_").unwrap_or(label);
        Self(body.chars().take(8).collect())
    }
}

/// Non-authoritative correlation evidence for an RP-scoped user handle.
#[derive(Clone, PartialEq, Eq, serde::Serialize, tsify::Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct UserHandleFingerprint(String);

impl From<&WebAuthnUserHandle> for UserHandleFingerprint {
    fn from(WebAuthnUserHandle(bytes): &WebAuthnUserHandle) -> Self {
        let digest = ProfileDigest::from(bytes.as_slice());
        Self(format!("user_{}", hex::encode(digest.bytes)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAuthnCredentialId(Vec<u8>);

impl TryFrom<Vec<u8>> for WebAuthnCredentialId {
    type Error = DeviceKeyProtectionError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: validates a WebAuthn credential-id ArrayBuffer"
        )
    )]
    fn try_from(value: Vec<u8>) -> DeviceKeyProtectionResult<Self> {
        if value.is_empty() {
            Err(DeviceKeyProtectionError::CredentialIdEmpty)
        } else if value.len() > CREDENTIAL_ID_MAX_LEN {
            Err(DeviceKeyProtectionError::CredentialIdTooLarge)
        } else {
            Ok(Self(value))
        }
    }
}

impl AsRef<[u8]> for WebAuthnCredentialId {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects a WebAuthn credential id to ArrayBuffer bytes"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAuthnUserHandle(Vec<u8>);

impl TryFrom<Vec<u8>> for WebAuthnUserHandle {
    type Error = DeviceKeyProtectionError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: validates a WebAuthn user-handle ArrayBuffer"
        )
    )]
    fn try_from(value: Vec<u8>) -> DeviceKeyProtectionResult<Self> {
        if value.is_empty() || value.len() > USER_HANDLE_MAX_LEN {
            Err(DeviceKeyProtectionError::UserHandleInvalid)
        } else {
            Ok(Self(value))
        }
    }
}

impl AsRef<[u8]> for WebAuthnUserHandle {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects a WebAuthn user handle to ArrayBuffer bytes"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAuthnPrfInput([u8; PRF_INPUT_LEN]);

impl WebAuthnPrfInput {
    pub(super) const fn from_validated(value: [u8; PRF_INPUT_LEN]) -> Self {
        Self(value)
    }
}

impl TryFrom<Vec<u8>> for WebAuthnPrfInput {
    type Error = DeviceKeyProtectionError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: validates a WebAuthn PRF-input ArrayBuffer"
        )
    )]
    fn try_from(value: Vec<u8>) -> DeviceKeyProtectionResult<Self> {
        value
            .try_into()
            .map(Self)
            .map_err(|_| DeviceKeyProtectionError::PrfInputInvalid)
    }
}

impl AsRef<[u8]> for WebAuthnPrfInput {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects a WebAuthn PRF input to ArrayBuffer bytes"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// The credential ID sent to the browser for a passkey assertion.
#[derive(derive_more::From, tsify::Tsify)]
#[tsify(type = "Uint8Array")]
pub struct BrowserCredentialId<'a> {
    credential_id: &'a WebAuthnCredentialId,
}

impl serde::Serialize for BrowserCredentialId<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let WebAuthnCredentialId(bytes) = self.credential_id;
        serializer.serialize_bytes(bytes)
    }
}

/// The user handle sent to the browser for passkey registration.
#[derive(derive_more::From, tsify::Tsify)]
#[tsify(type = "Uint8Array")]
pub struct BrowserUserHandle<'a> {
    user_handle: &'a WebAuthnUserHandle,
}

impl serde::Serialize for BrowserUserHandle<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let WebAuthnUserHandle(bytes) = self.user_handle;
        serializer.serialize_bytes(bytes)
    }
}

/// The PRF input sent to WebAuthn. The secret PRF result has no such projection.
#[derive(derive_more::From, tsify::Tsify)]
#[tsify(type = "Uint8Array")]
pub struct BrowserPrfInput<'a> {
    prf_input: &'a WebAuthnPrfInput,
}

impl serde::Serialize for BrowserPrfInput<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let WebAuthnPrfInput(bytes) = self.prf_input;
        serializer.serialize_bytes(bytes)
    }
}

#[derive(Clone, PartialEq, Eq, ZeroizeOnDrop)]
pub struct WebAuthnPrfOutput([u8; PRF_OUTPUT_LEN]);

impl fmt::Debug for WebAuthnPrfOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WebAuthnPrfOutput(<redacted>)")
    }
}

impl TryFrom<Vec<u8>> for WebAuthnPrfOutput {
    type Error = DeviceKeyProtectionError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: validates a WebAuthn PRF-output ArrayBuffer"
        )
    )]
    fn try_from(value: Vec<u8>) -> DeviceKeyProtectionResult<Self> {
        let bytes = Zeroizing::new(value);
        bytes
            .as_slice()
            .try_into()
            .map(Self)
            .map_err(|_| DeviceKeyProtectionError::PrfOutputInvalid)
    }
}

impl AsRef<[u8]> for WebAuthnPrfOutput {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects a WebAuthn PRF output to ArrayBuffer bytes"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prf_material_stays_redacted_at_the_length_boundary() -> anyhow::Result<()> {
        let output = WebAuthnPrfOutput::try_from(vec![42; PRF_OUTPUT_LEN])?;
        assert_eq!(format!("{output:?}"), "WebAuthnPrfOutput(<redacted>)");
        for length in [0, PRF_OUTPUT_LEN - 1, PRF_OUTPUT_LEN + 1] {
            assert!(matches!(
                WebAuthnPrfOutput::try_from(vec![42; length]),
                Err(DeviceKeyProtectionError::PrfOutputInvalid)
            ));
        }
        Ok(())
    }
}
