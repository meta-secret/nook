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
use std::{collections::BTreeMap, io::Cursor};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// `SerializedPassKey.v` accepted by upstream `deserialize_passkey`.
const CONTENT_FORMAT_VERSION: u8 = 1;
/// COSE `crv` value for P-256.
const P256: i128 = 1;

/// One encoded `MessagePack` value that must be consumed completely.
struct MessagePack<'a>(&'a [u8]);

impl MessagePack<'_> {
    fn decode<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        let mut decoder = rmp_serde::Deserializer::new(Cursor::new(self.0));
        decoder.set_max_depth(12);
        let value = T::deserialize(&mut decoder).map_err(|error| Failure::from_rmp(&error))?;
        if decoder.position() != self.0.len() as u64 {
            return Err(Failure::TrailingBytes);
        }
        Ok(value)
    }
}

impl Failure {
    /// Keep the decoder's category. Serde messages are classified by their
    /// fixed prefix; only required member names from this format survive.
    fn from_rmp(error: &DecodeError) -> Self {
        match error {
            DecodeError::InvalidMarkerRead(_) | DecodeError::InvalidDataRead(_) => Self::Truncated,
            DecodeError::TypeMismatch(_) => Self::TypeMismatch,
            DecodeError::OutOfRange => Self::OutOfRange,
            DecodeError::LengthMismatch(_) => Self::LengthMismatch,
            DecodeError::Utf8Error(_) => Self::InvalidUtf8,
            DecodeError::DepthLimitExceeded => Self::DepthLimit,
            DecodeError::Uncategorized(message) | DecodeError::Syntax(message) => {
                Self::from_serde_message(message)
            }
        }
    }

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
                .map_or(Err(Self::Malformed), Member::from_wire_name)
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
    ext: Option<Extensions>,
}

/// Upstream `ProtonPassCredentialExtensions` as member name to value.
/// Values are never retained, so a PRF seed is discarded while decoding.
/// Any member other than `hmac_secret` fails closed: a new extension may
/// carry credential state Nook would silently drop.
#[derive(Deserialize)]
#[serde(transparent)]
struct Extensions(BTreeMap<String, Option<IgnoredAny>>);

impl Extensions {
    const HMAC_SECRET: &'static str = "hmac_secret";

    fn check(&self) -> Result<(), Reason> {
        if self.0.keys().any(|name| name != Self::HMAC_SECRET) {
            return Err(Reason::UnsupportedExtension);
        }
        match self.0.get(Self::HMAC_SECRET) {
            Some(Some(_)) => Err(Reason::PrfState),
            Some(None) | None => Ok(()),
        }
    }
}

/// Upstream `ProtonKey`. `kid`, `kops` and `biv` do not affect signing.
#[derive(Deserialize)]
struct Key {
    kty: KeyTypeLabel,
    #[serde(default)]
    alg: Option<AlgorithmLabel>,
    par: Vec<(ParameterLabel, ParameterValue)>,
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum KeyTypeLabel {
    #[serde(rename = "assign")]
    Assigned(String),
    #[serde(rename = "txt")]
    Text(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum AlgorithmLabel {
    #[serde(rename = "assign")]
    Assigned(String),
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
    fn value(&self) -> Result<i128, Reason> {
        let mut bytes = [0_u8; 16];
        bytes
            .get_mut(..self.inner.len())
            .ok_or(Reason::InvalidKeyParameter(Parameter::Crv))?
            .copy_from_slice(&self.inner);
        Ok(i128::from_le_bytes(bytes))
    }
}

impl Credential {
    /// Decode `content` bytes: the version envelope, then the credential.
    pub(super) fn open(bytes: &[u8]) -> Result<Self, Reason> {
        let envelope: Envelope = MessagePack(bytes)
            .decode()
            .map_err(Reason::EnvelopeDecode)?;
        if envelope.v != CONTENT_FORMAT_VERSION {
            return Err(Reason::EnvelopeVersion(envelope.v.into()));
        }
        MessagePack(&envelope.c)
            .decode()
            .map_err(Reason::CredentialDecode)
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
        match &self.ext {
            Some(extensions) => extensions.check(),
            None => Ok(()),
        }
    }

    pub(super) fn key(&self) -> Result<ImportedEs256Key<'_>, Reason> {
        self.key.es256()
    }
}

impl Key {
    /// Admit only a P-256 key. `ESP256` signs exactly like `ES256`, and an
    /// EC2 `Reserved` algorithm is the label upstream `repair_key` restores
    /// to `ES256` for keys saved by older clients.
    fn es256(&self) -> Result<ImportedEs256Key<'_>, Reason> {
        match &self.kty {
            KeyTypeLabel::Assigned(name) if name == "EC2" => {}
            KeyTypeLabel::Assigned(name) => {
                return Err(Reason::KeyType(KeyType::from_assigned(name)));
            }
            KeyTypeLabel::Text(_) => return Err(Reason::KeyType(KeyType::Text)),
        }
        match &self.alg {
            Some(AlgorithmLabel::Assigned(name))
                if matches!(name.as_str(), "ES256" | "ESP256" | "Reserved") => {}
            Some(AlgorithmLabel::Assigned(name)) => {
                return Err(Reason::Algorithm(Algorithm::from_assigned(name)));
            }
            Some(AlgorithmLabel::PrivateUse(_)) => {
                return Err(Reason::Algorithm(Algorithm::PrivateUse));
            }
            Some(AlgorithmLabel::Text(_)) => return Err(Reason::Algorithm(Algorithm::Text)),
            None => return Err(Reason::Algorithm(Algorithm::Absent)),
        }
        let [crv, x, y, d] = self.parameters()?;
        let curve = crv.integer(Parameter::Crv)?.value()?;
        if curve != P256 {
            return Err(Reason::Curve(Curve::from_cose(curve)));
        }
        Ok(ImportedEs256Key::Coordinates {
            scalar: d.bytes(Parameter::D)?,
            x: x.bytes(Parameter::X)?,
            y: y.bytes(Parameter::Y)?,
        })
    }

    /// The EC2 parameters `crv`, `x`, `y`, `d` (COSE labels -1..-4), each
    /// exactly once. Other labels are ignored.
    fn parameters(&self) -> Result<[&ParameterValue; 4], Reason> {
        const LABELS: [(i64, Parameter); 4] = [
            (-1, Parameter::Crv),
            (-2, Parameter::X),
            (-3, Parameter::Y),
            (-4, Parameter::D),
        ];
        let mut found = [None; 4];
        for (label, value) in &self.par {
            let ParameterLabel::Integer(label) = label else {
                continue;
            };
            let Some((slot, (_, parameter))) = found
                .iter_mut()
                .zip(LABELS)
                .find(|(_, (known, _))| known == label)
            else {
                continue;
            };
            if slot.replace(value).is_some() {
                return Err(Reason::InvalidKeyParameter(parameter));
            }
        }
        let mut values = found.into_iter().zip(LABELS);
        let mut next = || match values.next() {
            Some((Some(value), _)) => Ok(value),
            Some((None, (_, parameter))) => Err(Reason::MissingKeyParameter(parameter)),
            None => Err(Reason::InvalidKey),
        };
        Ok([next()?, next()?, next()?, next()?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        }
    }

    #[test]
    fn truncated_and_trailing_messagepack_are_distinguished() -> anyhow::Result<()> {
        let bytes = rmp_serde::to_vec_named(&json!({"v": 1, "c": [1, 2]}))?;
        let (_, truncated) = bytes.split_last().ok_or(anyhow::anyhow!("empty"))?;
        assert_eq!(
            Credential::open(truncated).err(),
            Some(Reason::EnvelopeDecode(Failure::Truncated))
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            Credential::open(&trailing).err(),
            Some(Reason::EnvelopeDecode(Failure::TrailingBytes))
        );
        Ok(())
    }

    #[test]
    fn integer_parameters_longer_than_i128_are_rejected() {
        let integer = IntegerBytes { inner: vec![1; 17] };
        assert_eq!(
            integer.value(),
            Err(Reason::InvalidKeyParameter(Parameter::Crv))
        );
        assert_eq!(IntegerBytes { inner: vec![1] }.value(), Ok(1));
    }
}
