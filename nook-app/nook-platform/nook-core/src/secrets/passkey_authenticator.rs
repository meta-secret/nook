#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Rust-owned `WebAuthn` software authenticator for Nook website passkeys.

use crate::SecretPayloadError;
use nook_event_log::Base64EncodingError;
use p256::SecretKey;
use p256::pkcs8::{self, der::ErrorKind, spki};
use std::fmt;
use std::io;
use std::num::TryFromIntError;

use crate::{
    PASSKEY_SECRET_VERSION, PasskeyCredentialKey, PasskeyPrivateKeyPkcs8, PasskeyPublicKeyCose,
    PasskeySecret, PasskeySignatureCount,
};
#[cfg(test)]
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ciborium::value::Value;
use ciborium::{de, ser};
use p256::Sec1Point;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::{Generate, sec1::ToSec1Point};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use tsify::Tsify;
use url::Url;
use zeroize::Zeroizing;

const ES256_ALGORITHM: i32 = -7;
const MIN_CHALLENGE_BYTES: usize = 16;
/// `WebAuthn` sets no maximum, and Google's sign-in challenges run past 8 KiB. The
/// browser bridge already caps a whole request at 64 KiB, so this only bounds a
/// challenge that still fits there once base64url-encoded.
const MAX_CHALLENGE_BYTES: usize = 32 * 1024;
const MAX_CREDENTIAL_ID_BYTES: usize = 1024;

/// The request field or origin constraint that failed validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
pub enum PasskeyRequestField {
    #[strum(serialize = "origin")]
    Origin,
    #[strum(serialize = "secure origin")]
    SecureOrigin,
    #[strum(serialize = "relying party public suffix")]
    RelyingPartyPublicSuffix,
    #[strum(serialize = "challenge")]
    Challenge,
    #[strum(serialize = "allowed credential id")]
    AllowedCredentialId,
    #[strum(serialize = "credential id")]
    CredentialId,
    #[strum(serialize = "user handle")]
    UserHandle,
}

/// The plaintext credential never leaves the decoder in a diagnostic.
#[derive(Debug, thiserror::Error)]
pub enum PasskeyKeyError {
    #[error("invalid base64url private key")]
    PrivateEncoding(#[source] Base64EncodingError),
    #[error("invalid base64url public key")]
    PublicEncoding(#[source] Base64EncodingError),
    #[error("invalid private key structure")]
    PrivateStructure(#[source] pkcs8::Error),
    #[error("invalid private key DER")]
    PrivateDer,
    #[error("invalid private key algorithm")]
    PrivateAlgorithm,
    #[error("invalid public key CBOR")]
    PublicCbor(#[source] de::Error<io::Error>),
    #[error("invalid public key CBOR value")]
    PublicValue,
    #[error("invalid COSE public key")]
    PublicStructure,
    #[error("passkey public and private keys differ")]
    Mismatch,
}

impl From<pkcs8::Error> for PasskeyKeyError {
    fn from(error: pkcs8::Error) -> Self {
        // DER tags and unknown algorithm identifiers can contain key bytes.
        // Retain only structural failures that cannot include either.
        match error {
            pkcs8::Error::Asn1(der) | pkcs8::Error::PublicKey(spki::Error::Asn1(der)) => {
                match der.kind() {
                    ErrorKind::DateTime
                    | ErrorKind::EncodingRules
                    | ErrorKind::Failed
                    | ErrorKind::Incomplete { .. }
                    | ErrorKind::IndefiniteLength
                    | ErrorKind::NestingDepth
                    | ErrorKind::OidMalformed
                    | ErrorKind::SetOrdering
                    | ErrorKind::Overflow
                    | ErrorKind::Overlength
                    | ErrorKind::Reader
                    | ErrorKind::TagModeUnknown
                    | ErrorKind::TagNumberInvalid
                    | ErrorKind::TrailingData { .. }
                    | ErrorKind::Utf8(_) => Self::PrivateStructure(error),
                    _ => Self::PrivateDer,
                }
            }
            pkcs8::Error::KeyMalformed(_)
            | pkcs8::Error::ParametersMalformed
            | pkcs8::Error::PublicKey(
                spki::Error::AlgorithmParametersMissing | spki::Error::KeyMalformed,
            ) => Self::PrivateStructure(error),
            _ => Self::PrivateAlgorithm,
        }
    }
}

impl From<de::Error<io::Error>> for PasskeyKeyError {
    fn from(error: de::Error<io::Error>) -> Self {
        // Only a byte slice is read. Its I/O error is end-of-input, while a
        // semantic error can quote an attacker-controlled value.
        match error {
            de::Error::Semantic(..) => Self::PublicValue,
            de::Error::Io(_) | de::Error::Syntax(_) | de::Error::RecursionLimitExceeded => {
                Self::PublicCbor(error)
            }
        }
    }
}

/// Writers operate on admitted fields and in-memory buffers only.
#[derive(Debug, thiserror::Error)]
pub enum PasskeySerializationError {
    #[error("could not encode the client data")]
    ClientData(#[from] serde_json::Error),
    #[error("could not encode the private key")]
    PrivateKey(#[from] pkcs8::Error),
    #[error("could not encode the public key")]
    PublicKey(#[from] coset::CoseError),
    #[error("could not encode the attestation")]
    Attestation(#[from] ser::Error<io::Error>),
}

#[derive(Debug, thiserror::Error)]
pub enum PasskeyAuthenticatorError {
    #[error("invalid WebAuthn request: {0}")]
    InvalidRequest(PasskeyRequestField),
    #[error("invalid WebAuthn request: {field}")]
    RequestEncoding {
        field: PasskeyRequestField,
        #[source]
        source: Base64EncodingError,
    },
    #[error("invalid WebAuthn request: origin")]
    Origin(#[from] url::ParseError),
    #[error("invalid WebAuthn request: credential id")]
    CredentialLength(#[from] TryFromIntError),
    #[error("the relying party does not match the request origin")]
    RpOriginMismatch,
    #[error("ES256 is not offered by the relying party")]
    UnsupportedAlgorithm,
    #[error("no matching passkey is available")]
    CredentialNotFound,
    #[error("more than one discoverable passkey matches this request")]
    AmbiguousCredential,
    #[error("passkey key material is invalid")]
    InvalidKeyMaterial(#[from] PasskeyKeyError),
    #[error("passkey key material is invalid")]
    Credential(#[from] SecretPayloadError),
    #[error("passkey signature counter is exhausted")]
    SignatureCounterExhausted,
    #[error("passkey randomness is unavailable")]
    RandomnessUnavailable(#[from] getrandom::Error),
    #[error("passkey serialization failed")]
    Serialization(#[from] PasskeySerializationError),
}

pub type PasskeyAuthenticatorResult<T> = Result<T, PasskeyAuthenticatorError>;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRelyingParty {
    pub id: String,
    pub name: String,
}

impl fmt::Debug for PasskeyRelyingParty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyRelyingParty([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyUser {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

impl fmt::Debug for PasskeyUser {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyUser([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyCredentialDescriptor {
    pub id: String,
}

impl fmt::Debug for PasskeyCredentialDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyCredentialDescriptor([REDACTED])")
    }
}

/// A website's `userVerification` request, in `WebAuthn` terms. An absent value
/// means `preferred`, the `WebAuthn` default.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "lowercase")]
pub enum PasskeyUserVerification {
    Required,
    #[default]
    Preferred,
    Discouraged,
}

impl PasskeyUserVerification {
    /// A local device passphrase unlocks the vault without verifying the website ceremony.
    ///
    /// # Errors
    /// Refuses ceremonies that cannot proceed without user verification.
    pub const fn for_device_passphrase(self) -> Result<Self, crate::PasskeyRefusal> {
        match self {
            Self::Required => Err(crate::PasskeyRefusal::CeremonyNotAllowed),
            Self::Preferred | Self::Discouraged => Ok(Self::Discouraged),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRegistrationRequest {
    pub origin: String,
    pub challenge: String,
    pub relying_party: PasskeyRelyingParty,
    pub user: PasskeyUser,
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: preserves WebAuthn COSE algorithm identifiers required by the browser credential API"
        )
    )]
    pub algorithms: Vec<i32>,
    /// Accepted for the `WebAuthn` wire shape; Nook still registers another
    /// passkey for an account whose existing passkeys the site lists here.
    #[serde(default)]
    pub exclude_credentials: Vec<PasskeyCredentialDescriptor>,
    pub resident_key_required: bool,
    #[serde(default)]
    pub user_verification: PasskeyUserVerification,
}

impl fmt::Debug for PasskeyRegistrationRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyRegistrationRequest([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyAssertionRequest {
    pub origin: String,
    pub challenge: String,
    pub rp_id: String,
    #[serde(default)]
    pub allow_credentials: Vec<PasskeyCredentialDescriptor>,
    #[serde(default)]
    pub user_verification: PasskeyUserVerification,
}

impl fmt::Debug for PasskeyAssertionRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyAssertionRequest([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRegistrationResult {
    pub credential: PasskeySecret,
    pub client_data_json: String,
    pub attestation_object: String,
    pub transports: Vec<crate::PasskeyTransport>,
}

impl fmt::Debug for PasskeyRegistrationResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyRegistrationResult([REDACTED])")
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyAssertionResult {
    pub credential_id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    pub user_handle: String,
    pub updated_credential: PasskeySecret,
}

impl fmt::Debug for PasskeyAssertionResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasskeyAssertionResult([REDACTED])")
    }
}

mod assertion;
pub(crate) mod encoding;
mod registration;
pub use assertion::CheckedPasskeyAssertion;
use encoding::{
    AssertionAuthenticatorData, AttestationObject, CoseEncodedPoint, PasskeyInput,
    RegistrationAuthenticatorData,
};
pub use registration::CheckedPasskeyRegistration;

/// The relying party and the exact origin reported for one ceremony.
pub struct PasskeyOrigin<'a> {
    pub rp_id: &'a str,
    pub origin: &'a str,
}
impl PasskeyOrigin<'_> {
    pub fn validate(&self) -> PasskeyAuthenticatorResult<()> {
        let Self { rp_id, origin } = *self;
        let parsed = Url::parse(origin)?;
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || !matches!(parsed.path(), "" | "/")
        {
            return Err(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::Origin,
            ));
        }
        let host = parsed
            .host_str()
            .ok_or(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::Origin,
            ))?
            .to_ascii_lowercase();
        if parsed.scheme() != "https" && !(parsed.scheme() == "http" && host == "localhost") {
            return Err(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::SecureOrigin,
            ));
        }
        let rp_id = rp_id.to_ascii_lowercase();
        if rp_id != "localhost"
            && psl::suffix(rp_id.as_bytes())
                .is_some_and(|suffix| suffix.as_bytes() == rp_id.as_bytes())
        {
            return Err(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::RelyingPartyPublicSuffix,
            ));
        }
        if host != rp_id && !host.ends_with(&format!(".{rp_id}")) {
            return Err(PasskeyAuthenticatorError::RpOriginMismatch);
        }
        Ok(())
    }
}

impl PasskeyAssertionRequest {
    /// Whether the site's allow list admits this credential. A site that lists
    /// credentials accepts only those; an empty list admits any discoverable
    /// passkey for the relying party.
    #[must_use]
    pub fn allows_credential(&self, credential_id: &str) -> bool {
        self.allow_credentials.is_empty()
            || self
                .allow_credentials
                .iter()
                .any(|descriptor| descriptor.id == credential_id)
    }
}

#[cfg(test)]
impl PasskeyRegistrationRequest {
    fn fixture() -> Self {
        PasskeyRegistrationRequest {
            origin: "https://login.example.com".to_owned(),
            challenge: URL_SAFE_NO_PAD.encode([7_u8; 32]),
            relying_party: PasskeyRelyingParty {
                id: "example.com".to_owned(),
                name: "Example".to_owned(),
            },
            user: PasskeyUser {
                id: URL_SAFE_NO_PAD.encode(b"user-123"),
                name: "alice@example.com".to_owned(),
                display_name: "Alice".to_owned(),
            },
            algorithms: vec![-257, ES256_ALGORITHM],
            exclude_credentials: Vec::new(),
            resident_key_required: true,
            user_verification: PasskeyUserVerification::Required,
        }
    }
}

#[cfg(test)]
impl PasskeyAuthenticatorError {
    fn assert_admission_error(&self, expected: &Self) {
        match (self, expected) {
            (
                Self::InvalidRequest(field) | Self::RequestEncoding { field, .. },
                Self::InvalidRequest(expected),
            ) => {
                assert_eq!(field, expected);
            }
            (Self::RpOriginMismatch, Self::RpOriginMismatch)
            | (Self::UnsupportedAlgorithm, Self::UnsupportedAlgorithm)
            | (Self::CredentialNotFound, Self::CredentialNotFound) => {}
            _ => panic!("expected {expected:?}, got {self:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OriginCase<'a> {
        origin: &'a str,
        rp_id: &'a str,
        expected: PasskeyAuthenticatorResult<()>,
    }

    impl OriginCase<'_> {
        fn check(self) {
            let origin = PasskeyOrigin {
                rp_id: self.rp_id,
                origin: self.origin,
            };
            match (origin.validate(), self.expected) {
                (Ok(()), Ok(())) => {}
                (Err(error), Err(expected)) => error.assert_admission_error(&expected),
                (actual, expected) => panic!("expected {expected:?}, got {actual:?}"),
            }
        }
    }

    #[test]
    fn origin_scope_keeps_localhost_subdomain_and_public_suffix_boundaries() {
        for case in [
            OriginCase {
                origin: "https://LOGIN.example.com/",
                rp_id: "EXAMPLE.com",
                expected: Ok(()),
            },
            OriginCase {
                origin: "https://example.com:8443",
                rp_id: "example.com",
                expected: Ok(()),
            },
            OriginCase {
                origin: "http://localhost:8080",
                rp_id: "localhost",
                expected: Ok(()),
            },
            OriginCase {
                origin: "http://example.com",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::SecureOrigin,
                )),
            },
            OriginCase {
                origin: "https://example.com.attacker.net",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::RpOriginMismatch),
            },
            OriginCase {
                origin: "https://login.co.uk",
                rp_id: "co.uk",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::RelyingPartyPublicSuffix,
                )),
            },
            OriginCase {
                origin: "https://alice@example.com",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Origin,
                )),
            },
            OriginCase {
                origin: "https://example.com/path",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Origin,
                )),
            },
            OriginCase {
                origin: "https://example.com/?query",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Origin,
                )),
            },
            OriginCase {
                origin: "https://example.com/#fragment",
                rp_id: "example.com",
                expected: Err(PasskeyAuthenticatorError::InvalidRequest(
                    PasskeyRequestField::Origin,
                )),
            },
        ] {
            case.check();
        }
    }

    #[test]
    fn origin_algorithm_lookup_and_ambiguity_fail_closed() -> anyhow::Result<()> {
        let first = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        let second = PasskeyRegistrationRequest::fixture()
            .prepare(&[])
            .and_then(CheckedPasskeyRegistration::generate)?
            .credential;
        let assertion = PasskeyAssertionRequest {
            origin: "https://example.com".to_owned(),
            challenge: URL_SAFE_NO_PAD.encode([3_u8; 32]),
            rp_id: "example.com".to_owned(),
            allow_credentials: Vec::new(),
            user_verification: PasskeyUserVerification::Required,
        };
        assert!(matches!(
            assertion
                .prepare(&[first, second])
                .and_then(CheckedPasskeyAssertion::sign),
            Err(PasskeyAuthenticatorError::AmbiguousCredential)
        ));

        assert!(matches!(
            (PasskeyOrigin {
                rp_id: "co.uk",
                origin: "https://co.uk"
            })
            .validate(),
            Err(PasskeyAuthenticatorError::InvalidRequest(
                PasskeyRequestField::RelyingPartyPublicSuffix
            ))
        ));
        Ok(())
    }
}
