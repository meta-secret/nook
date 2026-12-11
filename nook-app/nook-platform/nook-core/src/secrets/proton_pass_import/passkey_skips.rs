#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Typed reasons for Proton Pass passkeys that the import skips.
//!
//! Every reason carries enumerated data only: protocol identifiers, member
//! names and categories. None of them holds key material, identifiers or
//! user labels, so the counts may be shown and logged.
use crate::{PasskeyRecordField, SecretImportUnsupportedRecordCount};
use nook_i18n::keys::ImportFeedbackKey;
use std::{collections::BTreeMap, fmt};

/// Why one exported Proton Pass passkey was not imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeySkipReason {
    /// The JSON entry is not a passkey object with string `content`.
    MalformedEntry,
    ContentTooLarge,
    Base64(ProtonPassPasskeyField),
    EnvelopeDecode(ProtonPassMessagePackFailure),
    EnvelopeVersion(ProtonPassPasskeyFormatVersion),
    CredentialDecode(ProtonPassMessagePackFailure),
    RpIdMismatch,
    CredentialIdMismatch,
    UserHandleMismatch,
    UserIdMismatch,
    MissingUserHandle,
    KeyType(ProtonPassPasskeyKeyType),
    Algorithm(ProtonPassPasskeyAlgorithm),
    Curve(ProtonPassPasskeyCurve),
    MissingKeyParameter(ProtonPassPasskeyKeyParameter),
    /// The parameter is repeated or has the wrong value type.
    InvalidKeyParameter(ProtonPassPasskeyKeyParameter),
    CounterExhausted,
    InvalidKey,
    /// The credential holds an `hmac_secret` (PRF) seed Nook cannot preserve.
    PrfState,
    InvalidRecord(PasskeyRecordField),
}

/// Base64 member of one exported passkey entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyField {
    Content,
    CredentialId,
    UserHandle,
    UserId,
}

/// `SerializedPassKey.v` from proton-pass-common `passkey_handling.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProtonPassPasskeyFormatVersion(u8);

impl From<u8> for ProtonPassPasskeyFormatVersion {
    fn from(value: u8) -> Self {
        Self(value)
    }
}

impl From<ProtonPassPasskeyFormatVersion> for u8 {
    fn from(value: ProtonPassPasskeyFormatVersion) -> Self {
        value.0
    }
}

/// Category of a `MessagePack` decoding failure. No decoded value is retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassMessagePackFailure {
    Truncated,
    TypeMismatch,
    OutOfRange,
    LengthMismatch,
    InvalidUtf8,
    DepthLimit,
    TrailingBytes,
    MissingMember(ProtonPassPasskeyMember),
    DuplicateMember(ProtonPassPasskeyMember),
    UnknownVariant,
    InvalidValue,
    Malformed,
}

/// Required `MessagePack` member names of the Proton Pass passkey format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyMember {
    V,
    C,
    Key,
    Cid,
    Rid,
    Kty,
    Par,
    Inner,
    T,
}

/// COSE key type other than EC2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyKeyType {
    Okp,
    Rsa,
    Symmetric,
    Akp,
    HssLms,
    WalnutDsa,
    Reserved,
    /// A text label instead of an assigned COSE key type.
    Text,
    Unrecognized,
}

/// COSE algorithm Nook cannot use for a P-256 key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyAlgorithm {
    /// The key names no algorithm.
    Absent,
    EdDsa,
    Ed25519,
    Es384,
    Es512,
    Es256K,
    Rsa,
    MlDsa,
    PrivateUse,
    Text,
    Unrecognized,
}

/// COSE elliptic curve other than P-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyCurve {
    P384,
    P521,
    X25519,
    X448,
    Ed25519,
    Ed448,
    Secp256k1,
    Unrecognized,
}

/// COSE EC2 key parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtonPassPasskeyKeyParameter {
    Crv,
    X,
    Y,
    D,
}

/// Translation for one skip reason. `Detailed` adds a protocol identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtonPassPasskeySkipLabel {
    Plain(ImportFeedbackKey),
    Detailed {
        key: ImportFeedbackKey,
        detail: String,
    },
}

impl ProtonPassPasskeySkipReason {
    #[must_use]
    pub fn label(self) -> ProtonPassPasskeySkipLabel {
        use ImportFeedbackKey as Key;
        use ProtonPassPasskeySkipLabel::{Detailed, Plain};
        let detailed = |key: Key, detail: &dyn fmt::Display| Detailed {
            key,
            detail: detail.to_string(),
        };
        match self {
            Self::MalformedEntry => Plain(Key::PasskeyMalformedEntry),
            Self::ContentTooLarge => Plain(Key::PasskeyContentTooLarge),
            Self::Base64(field) => detailed(Key::PasskeyBase64, &field),
            Self::EnvelopeDecode(failure) => detailed(Key::PasskeyEnvelopeDecode, &failure),
            Self::EnvelopeVersion(version) => detailed(Key::PasskeyEnvelopeVersion, &version.0),
            Self::CredentialDecode(failure) => detailed(Key::PasskeyCredentialDecode, &failure),
            Self::RpIdMismatch => Plain(Key::PasskeyRpIdMismatch),
            Self::CredentialIdMismatch => Plain(Key::PasskeyCredentialIdMismatch),
            Self::UserHandleMismatch => Plain(Key::PasskeyUserHandleMismatch),
            Self::UserIdMismatch => Plain(Key::PasskeyUserIdMismatch),
            Self::MissingUserHandle => Plain(Key::PasskeyMissingUserHandle),
            Self::KeyType(kind) => detailed(Key::PasskeyKeyType, &kind),
            Self::Algorithm(algorithm) => detailed(Key::PasskeyAlgorithm, &algorithm),
            Self::Curve(curve) => detailed(Key::PasskeyCurve, &curve),
            Self::MissingKeyParameter(parameter) => {
                detailed(Key::PasskeyMissingKeyParameter, &parameter)
            }
            Self::InvalidKeyParameter(parameter) => {
                detailed(Key::PasskeyInvalidKeyParameter, &parameter)
            }
            Self::CounterExhausted => Plain(Key::PasskeyCounterExhausted),
            Self::InvalidKey | Self::InvalidRecord(PasskeyRecordField::Key) => {
                Plain(Key::PasskeyInvalidKey)
            }
            Self::PrfState => Plain(Key::PasskeyPrfState),
            Self::InvalidRecord(PasskeyRecordField::RpId) => Plain(Key::PasskeyInvalidRpId),
            Self::InvalidRecord(PasskeyRecordField::RpName) => Plain(Key::PasskeyInvalidRpName),
            Self::InvalidRecord(PasskeyRecordField::CredentialId) => {
                Plain(Key::PasskeyInvalidCredentialId)
            }
            Self::InvalidRecord(PasskeyRecordField::UserHandle) => {
                Plain(Key::PasskeyInvalidUserHandle)
            }
            Self::InvalidRecord(PasskeyRecordField::UserName) => {
                Plain(Key::PasskeyInvalidUserName)
            }
            Self::InvalidRecord(PasskeyRecordField::UserDisplayName) => {
                Plain(Key::PasskeyInvalidUserDisplayName)
            }
            Self::InvalidRecord(
                PasskeyRecordField::Discoverability | PasskeyRecordField::BackupState,
            ) => Plain(Key::PasskeyInvalidFlags),
        }
    }
}

impl fmt::Display for ProtonPassPasskeyField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Content => "content",
            Self::CredentialId => "credentialId",
            Self::UserHandle => "userHandle",
            Self::UserId => "userId",
        })
    }
}

impl fmt::Display for ProtonPassMessagePackFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated"),
            Self::TypeMismatch => f.write_str("type_mismatch"),
            Self::OutOfRange => f.write_str("out_of_range"),
            Self::LengthMismatch => f.write_str("length_mismatch"),
            Self::InvalidUtf8 => f.write_str("invalid_utf8"),
            Self::DepthLimit => f.write_str("depth_limit"),
            Self::TrailingBytes => f.write_str("trailing_bytes"),
            Self::MissingMember(member) => write!(f, "missing_field:{member}"),
            Self::DuplicateMember(member) => write!(f, "duplicate_field:{member}"),
            Self::UnknownVariant => f.write_str("unknown_variant"),
            Self::InvalidValue => f.write_str("invalid_value"),
            Self::Malformed => f.write_str("malformed"),
        }
    }
}

impl ProtonPassPasskeyMember {
    const ALL: [Self; 9] = [
        Self::V,
        Self::C,
        Self::Key,
        Self::Cid,
        Self::Rid,
        Self::Kty,
        Self::Par,
        Self::Inner,
        Self::T,
    ];

    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::V => "v",
            Self::C => "c",
            Self::Key => "key",
            Self::Cid => "cid",
            Self::Rid => "rid",
            Self::Kty => "kty",
            Self::Par => "par",
            Self::Inner => "inner",
            Self::T => "t",
        }
    }

    pub(super) fn from_wire_name(name: &str) -> Result<Self, ProtonPassMessagePackFailure> {
        Self::ALL
            .into_iter()
            .find(|member| member.wire_name() == name)
            .ok_or(ProtonPassMessagePackFailure::Malformed)
    }
}

impl fmt::Display for ProtonPassPasskeyMember {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire_name())
    }
}

impl ProtonPassPasskeyKeyType {
    /// Map a proton-pass-common `ProtonKeyType` variant name other than `EC2`.
    pub(super) fn from_assigned(name: &str) -> Self {
        match name {
            "OKP" => Self::Okp,
            "RSA" => Self::Rsa,
            "Symmetric" => Self::Symmetric,
            "AKP" => Self::Akp,
            "HSS_LMS" => Self::HssLms,
            "WalnutDSA" => Self::WalnutDsa,
            "Reserved" => Self::Reserved,
            _ => Self::Unrecognized,
        }
    }
}

impl fmt::Display for ProtonPassPasskeyKeyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Okp => "OKP",
            Self::Rsa => "RSA",
            Self::Symmetric => "Symmetric",
            Self::Akp => "AKP",
            Self::HssLms => "HSS-LMS",
            Self::WalnutDsa => "WalnutDSA",
            Self::Reserved => "Reserved",
            Self::Text => "text",
            Self::Unrecognized => "unrecognized",
        })
    }
}

impl ProtonPassPasskeyAlgorithm {
    /// Map a proton-pass-common `ProtonAlgorithm` variant name Nook rejects.
    pub(super) fn from_assigned(name: &str) -> Self {
        match name {
            "EdDSA" => Self::EdDsa,
            "Ed25519" => Self::Ed25519,
            "ES384" => Self::Es384,
            "ES512" => Self::Es512,
            "ES256K" => Self::Es256K,
            "RS1" | "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => Self::Rsa,
            "ML_DSA_44" | "ML_DSA_65" | "ML_DSA_87" => Self::MlDsa,
            _ => Self::Unrecognized,
        }
    }
}

impl fmt::Display for ProtonPassPasskeyAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Absent => "none",
            Self::EdDsa => "EdDSA",
            Self::Ed25519 => "Ed25519",
            Self::Es384 => "ES384",
            Self::Es512 => "ES512",
            Self::Es256K => "ES256K",
            Self::Rsa => "RSA",
            Self::MlDsa => "ML-DSA",
            Self::PrivateUse => "private-use",
            Self::Text => "text",
            Self::Unrecognized => "unrecognized",
        })
    }
}

impl ProtonPassPasskeyCurve {
    /// Map a COSE curve identifier other than P-256 (1).
    pub(super) fn from_cose(identifier: i128) -> Self {
        match identifier {
            2 => Self::P384,
            3 => Self::P521,
            4 => Self::X25519,
            5 => Self::X448,
            6 => Self::Ed25519,
            7 => Self::Ed448,
            8 => Self::Secp256k1,
            _ => Self::Unrecognized,
        }
    }
}

impl fmt::Display for ProtonPassPasskeyCurve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::P384 => "P-384",
            Self::P521 => "P-521",
            Self::X25519 => "X25519",
            Self::X448 => "X448",
            Self::Ed25519 => "Ed25519",
            Self::Ed448 => "Ed448",
            Self::Secp256k1 => "secp256k1",
            Self::Unrecognized => "unrecognized",
        })
    }
}

impl fmt::Display for ProtonPassPasskeyKeyParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Crv => "crv",
            Self::X => "x",
            Self::Y => "y",
            Self::D => "d",
        })
    }
}

/// Skipped passkeys counted per reason, in stable reason order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtonPassPasskeySkips(BTreeMap<ProtonPassPasskeySkipReason, usize>);

impl ProtonPassPasskeySkips {
    pub(super) fn record(&mut self, reason: ProtonPassPasskeySkipReason) {
        *self.0.entry(reason).or_default() += 1;
    }

    pub(super) fn absorb(&mut self, other: Self) {
        for (reason, count) in other.0 {
            *self.0.entry(reason).or_default() += count;
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// All skipped passkeys; a subset of the plan's unsupported count.
    #[must_use]
    pub fn total(&self) -> SecretImportUnsupportedRecordCount {
        self.0.values().sum::<usize>().into()
    }

    pub fn counts(
        &self,
    ) -> impl Iterator<Item = (ProtonPassPasskeySkipReason, SecretImportUnsupportedRecordCount)> + '_
    {
        self.0
            .iter()
            .map(|(reason, count)| (*reason, (*count).into()))
    }

    /// Record each reason and its count. Reasons carry enumerated data only.
    pub(super) fn log(&self) {
        for (reason, count) in &self.0 {
            tracing::info!(
                scope = "import",
                provider = "proton_pass",
                ?reason,
                count,
                "skipped passkeys"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_expose_only_protocol_identifiers() {
        assert_eq!(
            ProtonPassPasskeySkipReason::KeyType(ProtonPassPasskeyKeyType::Okp).label(),
            ProtonPassPasskeySkipLabel::Detailed {
                key: ImportFeedbackKey::PasskeyKeyType,
                detail: "OKP".to_owned(),
            }
        );
        assert_eq!(
            ProtonPassPasskeySkipReason::CredentialDecode(
                ProtonPassMessagePackFailure::MissingMember(ProtonPassPasskeyMember::Cid)
            )
            .label(),
            ProtonPassPasskeySkipLabel::Detailed {
                key: ImportFeedbackKey::PasskeyCredentialDecode,
                detail: "missing_field:cid".to_owned(),
            }
        );
        assert_eq!(
            ProtonPassPasskeySkipReason::EnvelopeVersion(2.into()).label(),
            ProtonPassPasskeySkipLabel::Detailed {
                key: ImportFeedbackKey::PasskeyEnvelopeVersion,
                detail: "2".to_owned(),
            }
        );
        assert_eq!(
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::UserDisplayName)
                .label(),
            ProtonPassPasskeySkipLabel::Plain(ImportFeedbackKey::PasskeyInvalidUserDisplayName)
        );
    }

    #[test]
    fn counts_accumulate_per_reason_and_total() {
        let mut first = ProtonPassPasskeySkips::default();
        first.record(ProtonPassPasskeySkipReason::PrfState);
        first.record(ProtonPassPasskeySkipReason::RpIdMismatch);
        let mut second = ProtonPassPasskeySkips::default();
        second.record(ProtonPassPasskeySkipReason::PrfState);
        first.absorb(second);
        assert_eq!(usize::from(first.total()), 3);
        let counts: Vec<_> = first
            .counts()
            .map(|(reason, count)| (reason, usize::from(count)))
            .collect();
        assert_eq!(
            counts,
            [
                (ProtonPassPasskeySkipReason::RpIdMismatch, 1),
                (ProtonPassPasskeySkipReason::PrfState, 2),
            ]
        );
    }
}
