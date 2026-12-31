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
mod report;
use crate::{PasskeyRecordField, SecretImportUnsupportedRecordCount};
use nook_i18n::keys::ImportFeedbackKey;
pub use report::ProtonPassPasskeySkip;
use std::collections::BTreeMap;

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
    InvalidKeyOperations,
    SigningNotPermitted,
    Algorithm(ProtonPassPasskeyAlgorithm),
    Curve(ProtonPassPasskeyCurve),
    MissingKeyParameter(ProtonPassPasskeyKeyParameter),
    /// The parameter is repeated or has the wrong value type.
    InvalidKeyParameter(ProtonPassPasskeyKeyParameter),
    CounterExhausted,
    InvalidKey,
    /// The credential carries a `WebAuthn` extension Nook does not know.
    UnsupportedExtension,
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

/// Known `MessagePack` member names in Proton Pass decoding failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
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
    HmacSecret,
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

/// Translation for one skip reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtonPassPasskeySkipLabel {
    /// The catalog entry has no `{detail}` placeholder.
    Plain(ImportFeedbackKey),
    /// The catalog entry fills `{detail}` from `detail`.
    Detailed {
        key: ImportFeedbackKey,
        detail: ProtonPassPasskeySkipDetail,
    },
}

/// The value for a `{detail}` placeholder. Words are catalog entries, so no
/// English reaches another locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtonPassPasskeySkipDetail {
    /// A language-neutral protocol name from a fixed set: a COSE name such
    /// as `OKP` or `P-384`, or a Proton Pass wire member such as `cid`.
    Identifier(ProtonPassProtocolIdentifier),
    /// A word or phrase, itself translated from this catalog entry.
    Phrase(ImportFeedbackKey),
    /// The unsupported `SerializedPassKey.v`, shown as a number.
    Version(ProtonPassPasskeyFormatVersion),
}

/// A protocol name drawn only from the fixed tables in this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtonPassProtocolIdentifier(&'static str);

impl ProtonPassProtocolIdentifier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl From<ProtonPassPasskeySkipReason> for ProtonPassPasskeySkipLabel {
    fn from(reason: ProtonPassPasskeySkipReason) -> Self {
        use ImportFeedbackKey as Key;
        use ProtonPassMessagePackFailure as Failure;
        use ProtonPassPasskeySkipLabel::Plain;
        let detailed = |key, detail| Self::Detailed { key, detail };
        match reason {
            ProtonPassPasskeySkipReason::MalformedEntry => Plain(Key::PasskeyMalformedEntry),
            ProtonPassPasskeySkipReason::ContentTooLarge => Plain(Key::PasskeyContentTooLarge),
            ProtonPassPasskeySkipReason::Base64(field) => {
                detailed(Key::PasskeyBase64, ProtonPassPasskeySkipDetail::from(field))
            }
            ProtonPassPasskeySkipReason::EnvelopeDecode(Failure::MissingMember(member)) => {
                detailed(
                    Key::PasskeyEnvelopeMissingMember,
                    ProtonPassPasskeySkipDetail::from(member),
                )
            }
            ProtonPassPasskeySkipReason::EnvelopeDecode(Failure::DuplicateMember(member)) => {
                detailed(
                    Key::PasskeyEnvelopeDuplicateMember,
                    ProtonPassPasskeySkipDetail::from(member),
                )
            }
            ProtonPassPasskeySkipReason::EnvelopeDecode(failure) => detailed(
                Key::PasskeyEnvelopeDecode,
                ProtonPassPasskeySkipDetail::from(failure),
            ),
            ProtonPassPasskeySkipReason::EnvelopeVersion(version) => detailed(
                Key::PasskeyEnvelopeVersion,
                ProtonPassPasskeySkipDetail::Version(version),
            ),
            ProtonPassPasskeySkipReason::CredentialDecode(Failure::MissingMember(member)) => {
                detailed(
                    Key::PasskeyCredentialMissingMember,
                    ProtonPassPasskeySkipDetail::from(member),
                )
            }
            ProtonPassPasskeySkipReason::CredentialDecode(Failure::DuplicateMember(member)) => {
                detailed(
                    Key::PasskeyCredentialDuplicateMember,
                    ProtonPassPasskeySkipDetail::from(member),
                )
            }
            ProtonPassPasskeySkipReason::CredentialDecode(failure) => detailed(
                Key::PasskeyCredentialDecode,
                ProtonPassPasskeySkipDetail::from(failure),
            ),
            ProtonPassPasskeySkipReason::RpIdMismatch => Plain(Key::PasskeyRpIdMismatch),
            ProtonPassPasskeySkipReason::CredentialIdMismatch => {
                Plain(Key::PasskeyCredentialIdMismatch)
            }
            ProtonPassPasskeySkipReason::UserHandleMismatch => {
                Plain(Key::PasskeyUserHandleMismatch)
            }
            ProtonPassPasskeySkipReason::UserIdMismatch => Plain(Key::PasskeyUserIdMismatch),
            ProtonPassPasskeySkipReason::MissingUserHandle => Plain(Key::PasskeyMissingUserHandle),
            ProtonPassPasskeySkipReason::KeyType(kind) => {
                detailed(Key::PasskeyKeyType, ProtonPassPasskeySkipDetail::from(kind))
            }
            ProtonPassPasskeySkipReason::InvalidKeyOperations => {
                Plain(Key::PasskeyInvalidKeyOperations)
            }
            ProtonPassPasskeySkipReason::SigningNotPermitted => {
                Plain(Key::PasskeySigningNotPermitted)
            }
            ProtonPassPasskeySkipReason::Algorithm(algorithm) => detailed(
                Key::PasskeyAlgorithm,
                ProtonPassPasskeySkipDetail::from(algorithm),
            ),
            ProtonPassPasskeySkipReason::Curve(curve) => {
                detailed(Key::PasskeyCurve, ProtonPassPasskeySkipDetail::from(curve))
            }
            ProtonPassPasskeySkipReason::MissingKeyParameter(parameter) => detailed(
                Key::PasskeyMissingKeyParameter,
                ProtonPassPasskeySkipDetail::from(parameter),
            ),
            ProtonPassPasskeySkipReason::InvalidKeyParameter(parameter) => detailed(
                Key::PasskeyInvalidKeyParameter,
                ProtonPassPasskeySkipDetail::from(parameter),
            ),
            ProtonPassPasskeySkipReason::CounterExhausted => Plain(Key::PasskeyCounterExhausted),
            ProtonPassPasskeySkipReason::InvalidKey
            | ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::Key) => {
                Plain(Key::PasskeyInvalidKey)
            }
            ProtonPassPasskeySkipReason::UnsupportedExtension => {
                Plain(Key::PasskeyUnsupportedExtension)
            }
            ProtonPassPasskeySkipReason::PrfState => Plain(Key::PasskeyPrfState),
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::RpId) => {
                Plain(Key::PasskeyInvalidRpId)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::RpName) => {
                Plain(Key::PasskeyInvalidRpName)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::CredentialId) => {
                Plain(Key::PasskeyInvalidCredentialId)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::UserHandle) => {
                Plain(Key::PasskeyInvalidUserHandle)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::UserName) => {
                Plain(Key::PasskeyInvalidUserName)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(PasskeyRecordField::UserDisplayName) => {
                Plain(Key::PasskeyInvalidUserDisplayName)
            }
            ProtonPassPasskeySkipReason::InvalidRecord(
                PasskeyRecordField::Discoverability | PasskeyRecordField::BackupState,
            ) => Plain(Key::PasskeyInvalidFlags),
        }
    }
}

impl ProtonPassPasskeySkipDetail {
    const fn identifier(name: &'static str) -> Self {
        Self::Identifier(ProtonPassProtocolIdentifier(name))
    }
}

impl From<ProtonPassPasskeyField> for ProtonPassPasskeySkipDetail {
    /// The export member name written by `WebClients` `sanitizePasskey`.
    fn from(value: ProtonPassPasskeyField) -> Self {
        Self::identifier(match value {
            ProtonPassPasskeyField::Content => "content",
            ProtonPassPasskeyField::CredentialId => "credentialId",
            ProtonPassPasskeyField::UserHandle => "userHandle",
            ProtonPassPasskeyField::UserId => "userId",
        })
    }
}

impl From<ProtonPassMessagePackFailure> for ProtonPassPasskeySkipDetail {
    fn from(value: ProtonPassMessagePackFailure) -> Self {
        use ImportFeedbackKey as Key;
        match value {
            ProtonPassMessagePackFailure::Truncated => Self::Phrase(Key::PasskeyDetailTruncated),
            ProtonPassMessagePackFailure::TypeMismatch => {
                Self::Phrase(Key::PasskeyDetailTypeMismatch)
            }
            ProtonPassMessagePackFailure::OutOfRange => Self::Phrase(Key::PasskeyDetailOutOfRange),
            ProtonPassMessagePackFailure::LengthMismatch => {
                Self::Phrase(Key::PasskeyDetailLengthMismatch)
            }
            ProtonPassMessagePackFailure::InvalidUtf8 => {
                Self::Phrase(Key::PasskeyDetailInvalidUtf8)
            }
            ProtonPassMessagePackFailure::DepthLimit => Self::Phrase(Key::PasskeyDetailDepthLimit),
            ProtonPassMessagePackFailure::TrailingBytes => {
                Self::Phrase(Key::PasskeyDetailTrailingBytes)
            }
            ProtonPassMessagePackFailure::MissingMember(member)
            | ProtonPassMessagePackFailure::DuplicateMember(member) => {
                ProtonPassPasskeySkipDetail::from(member)
            }
            ProtonPassMessagePackFailure::UnknownVariant => {
                Self::Phrase(Key::PasskeyDetailUnknownVariant)
            }
            ProtonPassMessagePackFailure::InvalidValue => {
                Self::Phrase(Key::PasskeyDetailInvalidValue)
            }
            ProtonPassMessagePackFailure::Malformed => Self::Phrase(Key::PasskeyDetailMalformed),
        }
    }
}

impl From<ProtonPassPasskeyMember> for ProtonPassPasskeySkipDetail {
    fn from(value: ProtonPassPasskeyMember) -> Self {
        Self::identifier(value.into())
    }
}

impl ProtonPassPasskeyMember {
    const ALL: [Self; 10] = [
        Self::V,
        Self::C,
        Self::Key,
        Self::Cid,
        Self::Rid,
        Self::Kty,
        Self::Par,
        Self::Inner,
        Self::T,
        Self::HmacSecret,
    ];
}

impl TryFrom<&str> for ProtonPassPasskeyMember {
    type Error = ProtonPassMessagePackFailure;

    fn try_from(name: &str) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|member| <&str>::from(*member) == name)
            .ok_or(ProtonPassMessagePackFailure::Malformed)
    }
}

impl From<ProtonPassPasskeyKeyType> for ProtonPassPasskeySkipDetail {
    /// IANA COSE key type names; non-names are catalog phrases.
    fn from(value: ProtonPassPasskeyKeyType) -> Self {
        use ImportFeedbackKey as Key;
        match value {
            ProtonPassPasskeyKeyType::Okp => Self::identifier("OKP"),
            ProtonPassPasskeyKeyType::Rsa => Self::identifier("RSA"),
            ProtonPassPasskeyKeyType::Symmetric => Self::identifier("Symmetric"),
            ProtonPassPasskeyKeyType::Akp => Self::identifier("AKP"),
            ProtonPassPasskeyKeyType::HssLms => Self::identifier("HSS-LMS"),
            ProtonPassPasskeyKeyType::WalnutDsa => Self::identifier("WalnutDSA"),
            ProtonPassPasskeyKeyType::Reserved => Self::identifier("Reserved"),
            ProtonPassPasskeyKeyType::Text => Self::Phrase(Key::PasskeyDetailTextLabel),
            ProtonPassPasskeyKeyType::Unrecognized => Self::Phrase(Key::PasskeyDetailUnrecognized),
        }
    }
}

impl From<ProtonPassPasskeyAlgorithm> for ProtonPassPasskeySkipDetail {
    /// IANA COSE algorithm names; non-names are catalog phrases.
    fn from(value: ProtonPassPasskeyAlgorithm) -> Self {
        use ImportFeedbackKey as Key;
        match value {
            ProtonPassPasskeyAlgorithm::Absent => Self::Phrase(Key::PasskeyDetailNone),
            ProtonPassPasskeyAlgorithm::EdDsa => Self::identifier("EdDSA"),
            ProtonPassPasskeyAlgorithm::Ed25519 => Self::identifier("Ed25519"),
            ProtonPassPasskeyAlgorithm::Es384 => Self::identifier("ES384"),
            ProtonPassPasskeyAlgorithm::Es512 => Self::identifier("ES512"),
            ProtonPassPasskeyAlgorithm::Es256K => Self::identifier("ES256K"),
            ProtonPassPasskeyAlgorithm::Rsa => Self::identifier("RSA"),
            ProtonPassPasskeyAlgorithm::MlDsa => Self::identifier("ML-DSA"),
            ProtonPassPasskeyAlgorithm::PrivateUse => Self::Phrase(Key::PasskeyDetailPrivateUse),
            ProtonPassPasskeyAlgorithm::Text => Self::Phrase(Key::PasskeyDetailTextLabel),
            ProtonPassPasskeyAlgorithm::Unrecognized => {
                Self::Phrase(Key::PasskeyDetailUnrecognized)
            }
        }
    }
}

impl From<ProtonPassPasskeyCurve> for ProtonPassPasskeySkipDetail {
    /// IANA COSE curve names; non-names are catalog phrases.
    fn from(value: ProtonPassPasskeyCurve) -> Self {
        match value {
            ProtonPassPasskeyCurve::P384 => Self::identifier("P-384"),
            ProtonPassPasskeyCurve::P521 => Self::identifier("P-521"),
            ProtonPassPasskeyCurve::X25519 => Self::identifier("X25519"),
            ProtonPassPasskeyCurve::X448 => Self::identifier("X448"),
            ProtonPassPasskeyCurve::Ed25519 => Self::identifier("Ed25519"),
            ProtonPassPasskeyCurve::Ed448 => Self::identifier("Ed448"),
            ProtonPassPasskeyCurve::Secp256k1 => Self::identifier("secp256k1"),
            ProtonPassPasskeyCurve::Unrecognized => {
                Self::Phrase(ImportFeedbackKey::PasskeyDetailUnrecognized)
            }
        }
    }
}

impl From<ProtonPassPasskeyKeyParameter> for ProtonPassPasskeySkipDetail {
    /// COSE EC2 key parameter names.
    fn from(value: ProtonPassPasskeyKeyParameter) -> Self {
        Self::identifier(match value {
            ProtonPassPasskeyKeyParameter::Crv => "crv",
            ProtonPassPasskeyKeyParameter::X => "x",
            ProtonPassPasskeyKeyParameter::Y => "y",
            ProtonPassPasskeyKeyParameter::D => "d",
        })
    }
}

/// Skipped passkeys counted per reason, in stable reason order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtonPassPasskeySkips(BTreeMap<ProtonPassPasskeySkipReason, usize>);

impl ProtonPassPasskeySkips {
    #[must_use]
    pub(super) fn record(mut self, reason: ProtonPassPasskeySkipReason) -> Self {
        *self.0.entry(reason).or_default() += 1;
        self
    }

    #[must_use]
    pub(super) fn absorb(mut self, other: Self) -> Self {
        for (reason, count) in other.0 {
            *self.0.entry(reason).or_default() += count;
        }
        self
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

    pub fn counts(&self) -> impl Iterator<Item = ProtonPassPasskeySkip> + '_ {
        self.0
            .iter()
            .map(|(&reason, &count)| ProtonPassPasskeySkip {
                reason,
                count: count.into(),
            })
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
    use ImportFeedbackKey as Key;
    use ProtonPassMessagePackFailure as Failure;
    use ProtonPassPasskeyMember as Member;
    use ProtonPassPasskeySkipDetail::{Phrase, Version};
    use ProtonPassPasskeySkipLabel::{Detailed, Plain};
    use ProtonPassPasskeySkipReason as Reason;

    fn assert_labels(table: &[(Reason, ProtonPassPasskeySkipLabel)]) {
        for &(reason, expected) in table {
            assert_eq!(
                ProtonPassPasskeySkipLabel::from(reason),
                expected,
                "{reason:?}"
            );
        }
    }

    #[test]
    fn plain_reasons_map_to_their_catalog_entries() {
        assert_labels(&[
            (Reason::MalformedEntry, Plain(Key::PasskeyMalformedEntry)),
            (Reason::ContentTooLarge, Plain(Key::PasskeyContentTooLarge)),
            (Reason::RpIdMismatch, Plain(Key::PasskeyRpIdMismatch)),
            (
                Reason::CredentialIdMismatch,
                Plain(Key::PasskeyCredentialIdMismatch),
            ),
            (
                Reason::UserHandleMismatch,
                Plain(Key::PasskeyUserHandleMismatch),
            ),
            (Reason::UserIdMismatch, Plain(Key::PasskeyUserIdMismatch)),
            (
                Reason::MissingUserHandle,
                Plain(Key::PasskeyMissingUserHandle),
            ),
            (
                Reason::CounterExhausted,
                Plain(Key::PasskeyCounterExhausted),
            ),
            (Reason::InvalidKey, Plain(Key::PasskeyInvalidKey)),
            (
                Reason::InvalidKeyOperations,
                Plain(Key::PasskeyInvalidKeyOperations),
            ),
            (
                Reason::SigningNotPermitted,
                Plain(Key::PasskeySigningNotPermitted),
            ),
            (
                Reason::UnsupportedExtension,
                Plain(Key::PasskeyUnsupportedExtension),
            ),
            (Reason::PrfState, Plain(Key::PasskeyPrfState)),
        ]);
    }

    #[test]
    fn record_fields_map_to_their_catalog_entries() {
        use PasskeyRecordField as Field;
        assert_labels(&[
            (
                Reason::InvalidRecord(Field::RpId),
                Plain(Key::PasskeyInvalidRpId),
            ),
            (
                Reason::InvalidRecord(Field::RpName),
                Plain(Key::PasskeyInvalidRpName),
            ),
            (
                Reason::InvalidRecord(Field::CredentialId),
                Plain(Key::PasskeyInvalidCredentialId),
            ),
            (
                Reason::InvalidRecord(Field::UserHandle),
                Plain(Key::PasskeyInvalidUserHandle),
            ),
            (
                Reason::InvalidRecord(Field::UserName),
                Plain(Key::PasskeyInvalidUserName),
            ),
            (
                Reason::InvalidRecord(Field::UserDisplayName),
                Plain(Key::PasskeyInvalidUserDisplayName),
            ),
            (
                Reason::InvalidRecord(Field::Key),
                Plain(Key::PasskeyInvalidKey),
            ),
            (
                Reason::InvalidRecord(Field::Discoverability),
                Plain(Key::PasskeyInvalidFlags),
            ),
            (
                Reason::InvalidRecord(Field::BackupState),
                Plain(Key::PasskeyInvalidFlags),
            ),
        ]);
    }

    #[test]
    fn export_fields_and_versions_show_protocol_values() {
        use ProtonPassPasskeyField as Field;
        let base64 = |detail| Detailed {
            key: Key::PasskeyBase64,
            detail,
        };
        assert_labels(&[
            (
                Reason::Base64(Field::Content),
                base64(ProtonPassPasskeySkipDetail::identifier("content")),
            ),
            (
                Reason::Base64(Field::CredentialId),
                base64(ProtonPassPasskeySkipDetail::identifier("credentialId")),
            ),
            (
                Reason::Base64(Field::UserHandle),
                base64(ProtonPassPasskeySkipDetail::identifier("userHandle")),
            ),
            (
                Reason::Base64(Field::UserId),
                base64(ProtonPassPasskeySkipDetail::identifier("userId")),
            ),
            (
                Reason::EnvelopeVersion(2.into()),
                Detailed {
                    key: Key::PasskeyEnvelopeVersion,
                    detail: Version(2.into()),
                },
            ),
        ]);
    }

    #[test]
    fn decode_failures_are_translated_phrases() {
        let phrases = [
            (Failure::Truncated, Key::PasskeyDetailTruncated),
            (Failure::TypeMismatch, Key::PasskeyDetailTypeMismatch),
            (Failure::OutOfRange, Key::PasskeyDetailOutOfRange),
            (Failure::LengthMismatch, Key::PasskeyDetailLengthMismatch),
            (Failure::InvalidUtf8, Key::PasskeyDetailInvalidUtf8),
            (Failure::DepthLimit, Key::PasskeyDetailDepthLimit),
            (Failure::TrailingBytes, Key::PasskeyDetailTrailingBytes),
            (Failure::UnknownVariant, Key::PasskeyDetailUnknownVariant),
            (Failure::InvalidValue, Key::PasskeyDetailInvalidValue),
            (Failure::Malformed, Key::PasskeyDetailMalformed),
        ];
        for (failure, phrase) in phrases {
            assert_labels(&[
                (
                    Reason::EnvelopeDecode(failure),
                    Detailed {
                        key: Key::PasskeyEnvelopeDecode,
                        detail: Phrase(phrase),
                    },
                ),
                (
                    Reason::CredentialDecode(failure),
                    Detailed {
                        key: Key::PasskeyCredentialDecode,
                        detail: Phrase(phrase),
                    },
                ),
            ]);
        }
    }

    #[test]
    fn member_failures_name_the_wire_member() {
        let members = [
            (Member::V, "v"),
            (Member::C, "c"),
            (Member::Key, "key"),
            (Member::Cid, "cid"),
            (Member::Rid, "rid"),
            (Member::Kty, "kty"),
            (Member::Par, "par"),
            (Member::Inner, "inner"),
            (Member::T, "t"),
            (Member::HmacSecret, "hmac_secret"),
        ];
        assert_eq!(members.len(), Member::ALL.len());
        for (member, wire) in members {
            assert_eq!(Member::try_from(wire), Ok(member));
            let detail = ProtonPassPasskeySkipDetail::identifier(wire);
            assert_labels(&[
                (
                    Reason::EnvelopeDecode(Failure::MissingMember(member)),
                    Detailed {
                        key: Key::PasskeyEnvelopeMissingMember,
                        detail,
                    },
                ),
                (
                    Reason::EnvelopeDecode(Failure::DuplicateMember(member)),
                    Detailed {
                        key: Key::PasskeyEnvelopeDuplicateMember,
                        detail,
                    },
                ),
                (
                    Reason::CredentialDecode(Failure::MissingMember(member)),
                    Detailed {
                        key: Key::PasskeyCredentialMissingMember,
                        detail,
                    },
                ),
                (
                    Reason::CredentialDecode(Failure::DuplicateMember(member)),
                    Detailed {
                        key: Key::PasskeyCredentialDuplicateMember,
                        detail,
                    },
                ),
            ]);
        }
        assert_eq!(Member::try_from("uhd"), Err(Failure::Malformed));
    }

    #[test]
    fn key_types_show_cose_names_or_phrases() {
        use ProtonPassPasskeyKeyType as Kind;
        let label = |detail| Detailed {
            key: Key::PasskeyKeyType,
            detail,
        };
        assert_labels(&[
            (
                Reason::KeyType(Kind::Okp),
                label(ProtonPassPasskeySkipDetail::identifier("OKP")),
            ),
            (
                Reason::KeyType(Kind::Rsa),
                label(ProtonPassPasskeySkipDetail::identifier("RSA")),
            ),
            (
                Reason::KeyType(Kind::Symmetric),
                label(ProtonPassPasskeySkipDetail::identifier("Symmetric")),
            ),
            (
                Reason::KeyType(Kind::Akp),
                label(ProtonPassPasskeySkipDetail::identifier("AKP")),
            ),
            (
                Reason::KeyType(Kind::HssLms),
                label(ProtonPassPasskeySkipDetail::identifier("HSS-LMS")),
            ),
            (
                Reason::KeyType(Kind::WalnutDsa),
                label(ProtonPassPasskeySkipDetail::identifier("WalnutDSA")),
            ),
            (
                Reason::KeyType(Kind::Reserved),
                label(ProtonPassPasskeySkipDetail::identifier("Reserved")),
            ),
            (
                Reason::KeyType(Kind::Text),
                label(Phrase(Key::PasskeyDetailTextLabel)),
            ),
            (
                Reason::KeyType(Kind::Unrecognized),
                label(Phrase(Key::PasskeyDetailUnrecognized)),
            ),
        ]);
    }

    #[test]
    fn algorithms_show_cose_names_or_phrases() {
        use ProtonPassPasskeyAlgorithm as Algorithm;
        let label = |detail| Detailed {
            key: Key::PasskeyAlgorithm,
            detail,
        };
        assert_labels(&[
            (
                Reason::Algorithm(Algorithm::Absent),
                label(Phrase(Key::PasskeyDetailNone)),
            ),
            (
                Reason::Algorithm(Algorithm::EdDsa),
                label(ProtonPassPasskeySkipDetail::identifier("EdDSA")),
            ),
            (
                Reason::Algorithm(Algorithm::Ed25519),
                label(ProtonPassPasskeySkipDetail::identifier("Ed25519")),
            ),
            (
                Reason::Algorithm(Algorithm::Es384),
                label(ProtonPassPasskeySkipDetail::identifier("ES384")),
            ),
            (
                Reason::Algorithm(Algorithm::Es512),
                label(ProtonPassPasskeySkipDetail::identifier("ES512")),
            ),
            (
                Reason::Algorithm(Algorithm::Es256K),
                label(ProtonPassPasskeySkipDetail::identifier("ES256K")),
            ),
            (
                Reason::Algorithm(Algorithm::Rsa),
                label(ProtonPassPasskeySkipDetail::identifier("RSA")),
            ),
            (
                Reason::Algorithm(Algorithm::MlDsa),
                label(ProtonPassPasskeySkipDetail::identifier("ML-DSA")),
            ),
            (
                Reason::Algorithm(Algorithm::PrivateUse),
                label(Phrase(Key::PasskeyDetailPrivateUse)),
            ),
            (
                Reason::Algorithm(Algorithm::Text),
                label(Phrase(Key::PasskeyDetailTextLabel)),
            ),
            (
                Reason::Algorithm(Algorithm::Unrecognized),
                label(Phrase(Key::PasskeyDetailUnrecognized)),
            ),
        ]);
    }

    #[test]
    fn curves_and_parameters_show_cose_names() {
        use ProtonPassPasskeyCurve as Curve;
        use ProtonPassPasskeyKeyParameter as Parameter;
        let curve = |detail| Detailed {
            key: Key::PasskeyCurve,
            detail,
        };
        assert_labels(&[
            (
                Reason::Curve(Curve::P384),
                curve(ProtonPassPasskeySkipDetail::identifier("P-384")),
            ),
            (
                Reason::Curve(Curve::P521),
                curve(ProtonPassPasskeySkipDetail::identifier("P-521")),
            ),
            (
                Reason::Curve(Curve::X25519),
                curve(ProtonPassPasskeySkipDetail::identifier("X25519")),
            ),
            (
                Reason::Curve(Curve::X448),
                curve(ProtonPassPasskeySkipDetail::identifier("X448")),
            ),
            (
                Reason::Curve(Curve::Ed25519),
                curve(ProtonPassPasskeySkipDetail::identifier("Ed25519")),
            ),
            (
                Reason::Curve(Curve::Ed448),
                curve(ProtonPassPasskeySkipDetail::identifier("Ed448")),
            ),
            (
                Reason::Curve(Curve::Secp256k1),
                curve(ProtonPassPasskeySkipDetail::identifier("secp256k1")),
            ),
            (
                Reason::Curve(Curve::Unrecognized),
                curve(Phrase(Key::PasskeyDetailUnrecognized)),
            ),
        ]);
        for (parameter, name) in [
            (Parameter::Crv, "crv"),
            (Parameter::X, "x"),
            (Parameter::Y, "y"),
            (Parameter::D, "d"),
        ] {
            assert_labels(&[
                (
                    Reason::MissingKeyParameter(parameter),
                    Detailed {
                        key: Key::PasskeyMissingKeyParameter,
                        detail: ProtonPassPasskeySkipDetail::identifier(name),
                    },
                ),
                (
                    Reason::InvalidKeyParameter(parameter),
                    Detailed {
                        key: Key::PasskeyInvalidKeyParameter,
                        detail: ProtonPassPasskeySkipDetail::identifier(name),
                    },
                ),
            ]);
        }
    }

    #[test]
    fn counts_accumulate_per_reason_and_total() {
        let first = ProtonPassPasskeySkips::default()
            .record(ProtonPassPasskeySkipReason::PrfState)
            .record(ProtonPassPasskeySkipReason::RpIdMismatch);
        let second =
            ProtonPassPasskeySkips::default().record(ProtonPassPasskeySkipReason::PrfState);
        let first = first.absorb(second);
        assert_eq!(usize::from(first.total()), 3);
        let counts: Vec<_> = first
            .counts()
            .map(|skip| (skip.reason, usize::from(skip.count)))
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
