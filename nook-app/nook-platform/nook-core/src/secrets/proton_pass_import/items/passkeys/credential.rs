#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! proton-pass-common passkey content, decoded from named `MessagePack`.
//!
//! Upstream (`protonpass/proton-pass-common` at c2227153, `src/passkey/`):
//! `passkey_handling.rs` writes `SerializedPassKey { c, v }` with
//! `rmp_serde::to_vec_named`; `c` holds a named `ProtonPassKey`
//! (`protonpasskey.rs`) converted from the passkey-rs `CoseKey`
//! (`protonpasskeyserializer.rs`). Members Nook does not need are ignored so
//! newer upstream fields do not reject a usable credential.
use super::ProtonPasskeyRejection;
use crate::secrets::passkey_import::ImportedEs256Key;
use crate::{
    ProtonPassMessagePackFailure as Failure, ProtonPassPasskeyAlgorithm as Algorithm,
    ProtonPassPasskeyCurve as Curve, ProtonPassPasskeyKeyParameter as Parameter,
    ProtonPassPasskeyKeyType as KeyType, ProtonPassPasskeyMember as Member,
    ProtonPassPasskeySkipReason as Reason,
};
use rmp_serde::decode::Error as DecodeError;
use serde::{
    Deserialize,
    de::{DeserializeOwned, IgnoredAny},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// `SerializedPassKey.v` accepted by upstream `deserialize_passkey`.
const CONTENT_FORMAT_VERSION: u8 = 1;
/// COSE `crv` value for P-256.
const P256: i128 = 1;

/// One encoded `MessagePack` value that must be consumed completely.
struct MessagePack<'a>(&'a [u8]);

impl MessagePack<'_> {
    fn decode<T: DeserializeOwned>(&self) -> Result<T, MessagePackRejection> {
        let mut decoder = rmp_serde::Deserializer::new(Cursor::new(self.0));
        decoder.set_max_depth(12);
        let value = T::deserialize(&mut decoder)?;
        if decoder.position() != self.0.len() as u64 {
            return Err(Failure::TrailingBytes.into());
        }
        Ok(value)
    }
}

/// Private fields keep input-bearing decoder variants out of the error chain.
#[derive(Debug, thiserror::Error)]
#[error("invalid MessagePack data: {reason:?}")]
pub(in super::super) struct MessagePackRejection {
    reason: Failure,
    #[source]
    source: Option<DecodeError>,
}

impl From<Failure> for MessagePackRejection {
    fn from(reason: Failure) -> Self {
        Self {
            reason,
            source: None,
        }
    }
}

impl From<MessagePackRejection> for Failure {
    fn from(rejection: MessagePackRejection) -> Self {
        rejection.reason
    }
}

impl From<DecodeError> for MessagePackRejection {
    fn from(error: DecodeError) -> Self {
        let reason = match &error {
            DecodeError::OutOfRange => Failure::OutOfRange,
            DecodeError::Utf8Error(_) => Failure::InvalidUtf8,
            DecodeError::DepthLimitExceeded => Failure::DepthLimit,
            DecodeError::InvalidMarkerRead(io) | DecodeError::InvalidDataRead(io)
                if io.get_ref().is_none() =>
            {
                Failure::Truncated
            }
            // A custom I/O cause, marker, declared length or Serde message
            // can contain data supplied by the exported credential.
            DecodeError::InvalidMarkerRead(_) | DecodeError::InvalidDataRead(_) => {
                return Failure::Truncated.into();
            }
            DecodeError::TypeMismatch(_) => return Failure::TypeMismatch.into(),
            DecodeError::LengthMismatch(_) => return Failure::LengthMismatch.into(),
            DecodeError::Uncategorized(message) | DecodeError::Syntax(message) => {
                return Failure::from_serde_message(message).into();
            }
        };
        Self {
            reason,
            source: Some(error),
        }
    }
}

impl Failure {
    /// The one named string classification in this decoder, kept because no
    /// typed alternative exists: `rmp_serde::decode::Error` does not override
    /// serde's `de::Error::{missing_field, duplicate_field, invalid_type,
    /// invalid_length, invalid_value, unknown_variant}`, so each reaches it
    /// only through `de::Error::custom` as `Error::Syntax(String)` with
    /// serde's fixed default wording. Typing these would need a second
    /// `Deserializer` with its own error type. Only those fixed prefixes and
    /// this format's own member names are read; nothing else from the message
    /// is kept. Any other message, including `custom` errors from derived
    /// enums, is `Malformed`.
    fn from_serde_message(message: &str) -> Self {
        let member = |rest: &str| {
            rest.split('`')
                .nth(1)
                .map_or(Err(Self::Malformed), Member::try_from)
        };
        if let Some(rest) = message.strip_prefix("missing field ") {
            return member(rest).map_or_else(|failure| failure, Self::MissingMember);
        }
        if let Some(rest) = message.strip_prefix("duplicate field ") {
            return member(rest).map_or_else(|failure| failure, Self::DuplicateMember);
        }
        [
            ("invalid type", Self::TypeMismatch),
            ("invalid length", Self::LengthMismatch),
            ("invalid value", Self::InvalidValue),
            ("unknown variant", Self::UnknownVariant),
        ]
        .into_iter()
        .find_map(|(prefix, failure)| message.starts_with(prefix).then_some(failure))
        .unwrap_or(Self::Malformed)
    }
}

#[derive(Deserialize, ZeroizeOnDrop)]
struct Envelope {
    v: u8,
    c: Vec<u8>,
}

/// Upstream `ProtonPassKey`. `un`/`udn` duplicate the export labels.
#[derive(Deserialize)]
pub(super) struct Credential {
    key: Key,
    cid: Vec<u8>,
    rid: String,
    #[serde(default)]
    uhd: Option<Vec<u8>>,
    #[serde(default)]
    cnt: Option<u32>,
    #[serde(default)]
    ext: Extensions,
}

/// A named field makes Serde reject duplicates before a later nil can
/// overwrite a stored PRF seed. Never retain the extension's secret data.
#[derive(Default, Deserialize)]
struct Extensions {
    #[serde(default)]
    hmac_secret: ExtensionState,
    #[serde(flatten)]
    unsupported: BTreeMap<String, ExtensionState>,
}

/// The external `hmac_secret` is nil for a credential without PRF state.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum ExtensionState {
    #[default]
    Absent,
    Stored(IgnoredAny),
}

impl Extensions {
    fn check(&self) -> Result<(), Reason> {
        match (self.unsupported.len(), &self.hmac_secret) {
            (1.., _) => Err(Reason::UnsupportedExtension),
            (0, ExtensionState::Stored(_)) => Err(Reason::PrfState),
            (0, ExtensionState::Absent) => Ok(()),
        }
    }
}

/// Upstream `ProtonKey`. The allowed key operations constrain signing.
#[derive(Deserialize)]
struct Key {
    kty: KeyTypeLabel,
    #[serde(default)]
    alg: Option<AlgorithmLabel>,
    #[serde(default)]
    kops: KeyOperations,
    par: Vec<(ParameterLabel, ParameterValue)>,
}

/// An omitted or empty COSE operation list places no restriction on
/// use. A declared list must explicitly permit signing.
#[derive(Deserialize)]
#[serde(untagged)]
enum KeyOperations {
    Declared(Vec<KeyOperation>),
    Malformed(IgnoredAny),
}

impl Default for KeyOperations {
    fn default() -> Self {
        Self::Declared(Vec::new())
    }
}

#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "t", content = "c", deny_unknown_fields)]
enum KeyOperation {
    #[serde(rename = "assign")]
    Assigned(AssignedOperation),
    #[serde(rename = "txt")]
    Text(String),
}

/// Proton serializes assigned operations as strings. A map such as
/// `{"Sign": null}` must not deserialize as a label authorizing signing.
#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord, strum::EnumString)]
#[serde(try_from = "String")]
enum AssignedOperation {
    Sign,
    Verify,
    Encrypt,
    Decrypt,
    WrapKey,
    UnwrapKey,
    DeriveKey,
    DeriveBits,
    MacCreate,
    MacVerify,
}

impl TryFrom<String> for AssignedOperation {
    type Error = strum::ParseError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl KeyOperations {
    fn require_signing(&self) -> Result<(), Reason> {
        let Self::Declared(operations) = self else {
            return Err(Reason::InvalidKeyOperations);
        };
        let unique = operations.iter().collect::<BTreeSet<_>>();
        match unique.len() {
            0 => Ok(()),
            count if count != operations.len() => Err(Reason::InvalidKeyOperations),
            _ if unique.contains(&KeyOperation::Assigned(AssignedOperation::Sign)) => Ok(()),
            _ => Err(Reason::SigningNotPermitted),
        }
    }
}

#[derive(Deserialize)]
#[serde(from = "String")]
enum AssignedKeyType {
    Ec2,
    Unsupported(KeyType),
}

impl From<String> for AssignedKeyType {
    fn from(label: String) -> Self {
        match label.as_str() {
            "EC2" => Self::Ec2,
            "OKP" => Self::Unsupported(KeyType::Okp),
            "RSA" => Self::Unsupported(KeyType::Rsa),
            "Symmetric" => Self::Unsupported(KeyType::Symmetric),
            "AKP" => Self::Unsupported(KeyType::Akp),
            "HSS_LMS" => Self::Unsupported(KeyType::HssLms),
            "WalnutDSA" => Self::Unsupported(KeyType::WalnutDsa),
            "Reserved" => Self::Unsupported(KeyType::Reserved),
            _ => Self::Unsupported(KeyType::Unrecognized),
        }
    }
}

#[derive(Deserialize)]
#[serde(from = "String")]
enum AssignedAlgorithm {
    Es256,
    Esp256,
    LegacyReserved,
    Unsupported(Algorithm),
}

impl From<String> for AssignedAlgorithm {
    fn from(label: String) -> Self {
        match label.as_str() {
            "ES256" => Self::Es256,
            "ESP256" => Self::Esp256,
            "Reserved" => Self::LegacyReserved,
            "EdDSA" => Self::Unsupported(Algorithm::EdDsa),
            "Ed25519" => Self::Unsupported(Algorithm::Ed25519),
            "ES384" => Self::Unsupported(Algorithm::Es384),
            "ES512" => Self::Unsupported(Algorithm::Es512),
            "ES256K" => Self::Unsupported(Algorithm::Es256K),
            "RS1" | "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => {
                Self::Unsupported(Algorithm::Rsa)
            }
            "ML_DSA_44" | "ML_DSA_65" | "ML_DSA_87" => Self::Unsupported(Algorithm::MlDsa),
            _ => Self::Unsupported(Algorithm::Unrecognized),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum KeyTypeLabel {
    #[serde(rename = "assign")]
    Assigned(AssignedKeyType),
    #[serde(rename = "txt")]
    Text(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum AlgorithmLabel {
    #[serde(rename = "assign")]
    Assigned(AssignedAlgorithm),
    #[serde(rename = "priv")]
    PrivateUse(IgnoredAny),
    #[serde(rename = "txt")]
    Text(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum ParameterLabel {
    #[serde(rename = "int")]
    Integer(i64),
    #[serde(rename = "txt")]
    Text(IgnoredAny),
}

/// Upstream `ProtonValue`. Only integers and byte strings carry key data.
#[derive(Deserialize, ZeroizeOnDrop)]
#[serde(tag = "t", content = "c")]
enum ParameterValue {
    #[serde(rename = "int")]
    Integer(IntegerBytes),
    #[serde(rename = "bytes")]
    Bytes(Vec<u8>),
    #[serde(rename = "float")]
    Float(#[zeroize(skip)] IgnoredAny),
    #[serde(rename = "txt")]
    Text(#[zeroize(skip)] IgnoredAny),
    #[serde(rename = "bool")]
    Bool(#[zeroize(skip)] IgnoredAny),
    #[serde(rename = "null")]
    Null,
    #[serde(rename = "tag")]
    Tag(#[zeroize(skip)] IgnoredAny),
    #[serde(rename = "array")]
    Array(#[zeroize(skip)] IgnoredAny),
    #[serde(rename = "map")]
    Map(#[zeroize(skip)] IgnoredAny),
}

/// Upstream `ProtonInteger`: little-endian `i128` bytes, zero-extended.
#[derive(Deserialize, Zeroize)]
struct IntegerBytes {
    inner: Vec<u8>,
}

impl ParameterValue {
    fn bytes(&self, parameter: Parameter) -> Result<&[u8], Reason> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Integer(_)
            | Self::Float(_)
            | Self::Text(_)
            | Self::Bool(_)
            | Self::Null
            | Self::Tag(_)
            | Self::Array(_)
            | Self::Map(_) => Err(Reason::InvalidKeyParameter(parameter)),
        }
    }

    fn integer(&self, parameter: Parameter) -> Result<&IntegerBytes, Reason> {
        match self {
            Self::Integer(integer) => Ok(integer),
            Self::Bytes(_)
            | Self::Float(_)
            | Self::Text(_)
            | Self::Bool(_)
            | Self::Null
            | Self::Tag(_)
            | Self::Array(_)
            | Self::Map(_) => Err(Reason::InvalidKeyParameter(parameter)),
        }
    }
}

impl IntegerBytes {
    fn require_p256(&self) -> Result<(), Reason> {
        let mut bytes = [0_u8; 16];
        bytes
            .get_mut(..self.inner.len())
            .ok_or(Reason::InvalidKeyParameter(Parameter::Crv))?
            .copy_from_slice(&self.inner);
        let unsupported = match i128::from_le_bytes(bytes) {
            P256 => return Ok(()),
            2 => Curve::P384,
            3 => Curve::P521,
            4 => Curve::X25519,
            5 => Curve::X448,
            6 => Curve::Ed25519,
            7 => Curve::Ed448,
            8 => Curve::Secp256k1,
            _ => Curve::Unrecognized,
        };
        Err(Reason::Curve(unsupported))
    }
}

impl<'a> TryFrom<&'a Credential> for ImportedEs256Key<'a> {
    type Error = Reason;

    fn try_from(credential: &'a Credential) -> Result<Self, Self::Error> {
        Self::try_from(&credential.key)
    }
}

impl Credential {
    /// Decode `content` bytes: the version envelope, then the credential.
    pub(super) fn open(bytes: &[u8]) -> Result<Self, ProtonPasskeyRejection> {
        let envelope: Envelope = MessagePack(bytes)
            .decode()
            .map_err(ProtonPasskeyRejection::EnvelopeDecode)?;
        if envelope.v != CONTENT_FORMAT_VERSION {
            return Err(Reason::EnvelopeVersion(envelope.v.into()).into());
        }
        MessagePack(&envelope.c)
            .decode()
            .map_err(ProtonPasskeyRejection::CredentialDecode)
    }

    pub(super) fn rp_id(&self) -> &str {
        &self.rid
    }

    pub(super) fn credential_id(&self) -> &[u8] {
        &self.cid
    }

    /// Discoverable upstream credentials always store the `WebAuthn` user id.
    pub(super) fn user_handle(&self) -> Result<&[u8], Reason> {
        self.uhd.as_deref().ok_or(Reason::MissingUserHandle)
    }

    /// passkey-rs stores no counter unless configured to; `WebAuthn` reports 0.
    pub(super) fn signature_count(&self) -> u32 {
        self.cnt.unwrap_or(0)
    }

    /// Reject unknown extension members and stored PRF state.
    pub(super) fn check_extensions(&self) -> Result<(), Reason> {
        self.ext.check()
    }
}

struct Ec2Parameters<'a> {
    crv: &'a ParameterValue,
    x: &'a ParameterValue,
    y: &'a ParameterValue,
    d: &'a ParameterValue,
}

impl<'a> TryFrom<&'a Key> for ImportedEs256Key<'a> {
    type Error = Reason;

    /// Admit only a P-256 key. `ESP256` signs exactly like `ES256`, and an
    /// EC2 `Reserved` algorithm is the label upstream `repair_key` restores
    /// to `ES256` for keys saved by older clients.
    fn try_from(key: &'a Key) -> Result<Self, Self::Error> {
        key.kops.require_signing()?;
        match &key.kty {
            KeyTypeLabel::Assigned(AssignedKeyType::Ec2) => {}
            KeyTypeLabel::Assigned(AssignedKeyType::Unsupported(kind)) => {
                return Err(Reason::KeyType(*kind));
            }
            KeyTypeLabel::Text(_) => return Err(Reason::KeyType(KeyType::Text)),
        }
        match &key.alg {
            Some(AlgorithmLabel::Assigned(
                AssignedAlgorithm::Es256
                | AssignedAlgorithm::Esp256
                | AssignedAlgorithm::LegacyReserved,
            )) => {}
            Some(AlgorithmLabel::Assigned(AssignedAlgorithm::Unsupported(algorithm))) => {
                return Err(Reason::Algorithm(*algorithm));
            }
            Some(AlgorithmLabel::PrivateUse(_)) => {
                return Err(Reason::Algorithm(Algorithm::PrivateUse));
            }
            Some(AlgorithmLabel::Text(_)) => return Err(Reason::Algorithm(Algorithm::Text)),
            None => return Err(Reason::Algorithm(Algorithm::Absent)),
        }
        let Ec2Parameters { crv, x, y, d } = Ec2Parameters::try_from(key)?;
        crv.integer(Parameter::Crv)?.require_p256()?;
        Ok(Self::Coordinates {
            scalar: d.bytes(Parameter::D)?,
            x: x.bytes(Parameter::X)?,
            y: y.bytes(Parameter::Y)?,
        })
    }
}

impl<'a> TryFrom<&'a Key> for Ec2Parameters<'a> {
    type Error = Reason;

    /// The EC2 parameters `crv`, `x`, `y`, `d` (COSE labels -1..-4), each
    /// exactly once. Other labels are ignored.
    fn try_from(key: &'a Key) -> Result<Self, Self::Error> {
        Ok(Self {
            crv: key.parameter(Parameter::Crv)?,
            x: key.parameter(Parameter::X)?,
            y: key.parameter(Parameter::Y)?,
            d: key.parameter(Parameter::D)?,
        })
    }
}

impl Key {
    fn parameter(&self, parameter: Parameter) -> Result<&ParameterValue, Reason> {
        let label = match parameter {
            Parameter::Crv => -1,
            Parameter::X => -2,
            Parameter::Y => -3,
            Parameter::D => -4,
        };
        let mut values = self.par.iter().filter_map(|(key, value)| {
            matches!(key, ParameterLabel::Integer(id) if *id == label).then_some(value)
        });
        let value = values
            .next()
            .ok_or(Reason::MissingKeyParameter(parameter))?;
        if values.next().is_some() {
            return Err(Reason::InvalidKeyParameter(parameter));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{error::Error, str::Utf8Error};

    #[test]
    fn invalid_credential_text_retains_utf8_without_the_rejected_input() -> anyhow::Result<()> {
        let credential = b"\x81\xa3rid\xa1\xff";
        let bytes = rmp_serde::to_vec_named(&json!({"v": 1, "c": credential}))?;
        let Err(rejection) = Credential::open(&bytes) else {
            anyhow::bail!("invalid credential text was accepted");
        };
        let decoder = rejection
            .source()
            .and_then(Error::source)
            .and_then(<dyn Error>::downcast_ref::<DecodeError>)
            .ok_or_else(|| anyhow::anyhow!("missing MessagePack decoder cause"))?;
        assert!(decoder.source().is_some_and(<dyn Error>::is::<Utf8Error>));
        assert_eq!(
            Reason::from(rejection),
            Reason::CredentialDecode(Failure::InvalidUtf8)
        );
        Ok(())
    }

    #[test]
    fn duplicate_hmac_member_cannot_hide_prf_state_behind_null() {
        // A MessagePack map with the same extension twice. A generic map
        // would keep only the final nil and discard the stored secret.
        let bytes = b"\x82\xabhmac_secret\x80\xabhmac_secret\xc0";
        assert!(matches!(
            MessagePack(bytes).decode::<Extensions>(),
            Err(MessagePackRejection {
                reason: Failure::DuplicateMember(Member::HmacSecret),
                ..
            })
        ));
    }

    #[test]
    fn serde_messages_keep_category_and_required_member_only() {
        for (message, expected) in [
            ("missing field `cid`", Failure::MissingMember(Member::Cid)),
            (
                "duplicate field `rid`",
                Failure::DuplicateMember(Member::Rid),
            ),
            ("missing field `secret-looking`", Failure::Malformed),
            (
                "invalid type: string \"x\", expected u8",
                Failure::TypeMismatch,
            ),
            ("invalid length 3, expected 4", Failure::LengthMismatch),
            ("invalid value: integer `9`", Failure::InvalidValue),
            (
                "unknown variant `zzz`, expected one of",
                Failure::UnknownVariant,
            ),
            ("anything else", Failure::Malformed),
        ] {
            assert_eq!(Failure::from_serde_message(message), expected, "{message}");
            let rejection = MessagePackRejection::from(DecodeError::Syntax(message.to_owned()));
            assert!(rejection.source().is_none());
            assert!(!format!("{rejection:?} {rejection}").contains(message));
            assert_eq!(Failure::from(rejection), expected);
        }
    }

    #[test]
    fn truncated_and_trailing_messagepack_are_distinguished() -> anyhow::Result<()> {
        let bytes = rmp_serde::to_vec_named(&json!({"v": 1, "c": [1, 2]}))?;
        let (_, truncated) = bytes.split_last().ok_or(anyhow::anyhow!("empty"))?;
        assert_eq!(
            Credential::open(truncated).err().map(Reason::from),
            Some(Reason::EnvelopeDecode(Failure::Truncated))
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            Credential::open(&trailing).err().map(Reason::from),
            Some(Reason::EnvelopeDecode(Failure::TrailingBytes))
        );
        Ok(())
    }

    #[test]
    fn integer_parameters_longer_than_i128_are_rejected() {
        let integer = IntegerBytes { inner: vec![1; 17] };
        assert_eq!(
            integer.require_p256(),
            Err(Reason::InvalidKeyParameter(Parameter::Crv))
        );
        assert_eq!(IntegerBytes { inner: vec![1] }.require_p256(), Ok(()));
    }
}
