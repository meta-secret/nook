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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, derive_more::From)]
pub struct ProtonPassPasskeyFormatVersion(u8);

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
    fn fill_detail(self, template: &mut String) {
        let Self(name) = self;
        *template = template.replace("{detail}", name);
    }
}
impl ProtonPassPasskeyFormatVersion {
    fn fill_detail(self, template: &mut String) {
        let Self(version) = self;
        *template = template.replace("{detail}", &version.to_string());
    }
}

impl ProtonPassPasskeySkipReason {
    #[must_use]
    pub fn label(self) -> ProtonPassPasskeySkipLabel {
        use ImportFeedbackKey as Key;
        use ProtonPassMessagePackFailure as Failure;
        use ProtonPassPasskeySkipLabel::Plain;
        let detailed = |key, detail| ProtonPassPasskeySkipLabel::Detailed { key, detail };
        match self {
            Self::MalformedEntry => Plain(Key::PasskeyMalformedEntry),
            Self::ContentTooLarge => Plain(Key::PasskeyContentTooLarge),
            Self::Base64(field) => detailed(Key::PasskeyBase64, field.detail()),
            Self::EnvelopeDecode(Failure::MissingMember(member)) => {
                detailed(Key::PasskeyEnvelopeMissingMember, member.detail())
            }
            Self::EnvelopeDecode(Failure::DuplicateMember(member)) => {
                detailed(Key::PasskeyEnvelopeDuplicateMember, member.detail())
            }
            Self::EnvelopeDecode(failure) => detailed(Key::PasskeyEnvelopeDecode, failure.detail()),
            Self::EnvelopeVersion(version) => detailed(
                Key::PasskeyEnvelopeVersion,
                ProtonPassPasskeySkipDetail::Version(version),
            ),
            Self::CredentialDecode(Failure::MissingMember(member)) => {
                detailed(Key::PasskeyCredentialMissingMember, member.detail())
            }
            Self::CredentialDecode(Failure::DuplicateMember(member)) => {
                detailed(Key::PasskeyCredentialDuplicateMember, member.detail())
            }
            Self::CredentialDecode(failure) => {
                detailed(Key::PasskeyCredentialDecode, failure.detail())
            }
            Self::RpIdMismatch => Plain(Key::PasskeyRpIdMismatch),
            Self::CredentialIdMismatch => Plain(Key::PasskeyCredentialIdMismatch),
            Self::UserHandleMismatch => Plain(Key::PasskeyUserHandleMismatch),
            Self::UserIdMismatch => Plain(Key::PasskeyUserIdMismatch),
            Self::MissingUserHandle => Plain(Key::PasskeyMissingUserHandle),
            Self::KeyType(kind) => detailed(Key::PasskeyKeyType, kind.detail()),
            Self::InvalidKeyOperations => Plain(Key::PasskeyInvalidKeyOperations),
            Self::SigningNotPermitted => Plain(Key::PasskeySigningNotPermitted),
            Self::Algorithm(algorithm) => detailed(Key::PasskeyAlgorithm, algorithm.detail()),
            Self::Curve(curve) => detailed(Key::PasskeyCurve, curve.detail()),
            Self::MissingKeyParameter(parameter) => {
                detailed(Key::PasskeyMissingKeyParameter, parameter.detail())
            }
            Self::InvalidKeyParameter(parameter) => {
                detailed(Key::PasskeyInvalidKeyParameter, parameter.detail())
            }
            Self::CounterExhausted => Plain(Key::PasskeyCounterExhausted),
            Self::InvalidKey | Self::InvalidRecord(PasskeyRecordField::Key) => {
                Plain(Key::PasskeyInvalidKey)
            }
            Self::UnsupportedExtension => Plain(Key::PasskeyUnsupportedExtension),
            Self::PrfState => Plain(Key::PasskeyPrfState),
            Self::InvalidRecord(PasskeyRecordField::RpId) => Plain(Key::PasskeyInvalidRpId),
            Self::InvalidRecord(PasskeyRecordField::RpName) => Plain(Key::PasskeyInvalidRpName),
            Self::InvalidRecord(PasskeyRecordField::CredentialId) => {
                Plain(Key::PasskeyInvalidCredentialId)
            }
            Self::InvalidRecord(PasskeyRecordField::UserHandle) => {
                Plain(Key::PasskeyInvalidUserHandle)
            }
            Self::InvalidRecord(PasskeyRecordField::UserName) => Plain(Key::PasskeyInvalidUserName),
            Self::InvalidRecord(PasskeyRecordField::UserDisplayName) => {
                Plain(Key::PasskeyInvalidUserDisplayName)
            }
            Self::InvalidRecord(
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

impl ProtonPassPasskeyField {
    /// The export member name written by `WebClients` `sanitizePasskey`.
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        ProtonPassPasskeySkipDetail::identifier(match self {
            Self::Content => "content",
            Self::CredentialId => "credentialId",
            Self::UserHandle => "userHandle",
            Self::UserId => "userId",
        })
    }
}

impl ProtonPassMessagePackFailure {
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        use ImportFeedbackKey as Key;
        match self {
            Self::Truncated => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailTruncated),
            Self::TypeMismatch => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailTypeMismatch)
            }
            Self::OutOfRange => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailOutOfRange),
            Self::LengthMismatch => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailLengthMismatch)
            }
            Self::InvalidUtf8 => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailInvalidUtf8),
            Self::DepthLimit => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailDepthLimit),
            Self::TrailingBytes => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailTrailingBytes)
            }
            Self::MissingMember(member) | Self::DuplicateMember(member) => member.detail(),
            Self::UnknownVariant => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailUnknownVariant)
            }
            Self::InvalidValue => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailInvalidValue)
            }
            Self::Malformed => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailMalformed),
        }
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
            Self::HmacSecret => "hmac_secret",
        }
    }

    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        ProtonPassPasskeySkipDetail::identifier(self.wire_name())
    }

    pub(super) fn from_wire_name(name: &str) -> Result<Self, ProtonPassMessagePackFailure> {
        Self::ALL
            .into_iter()
            .find(|member| member.wire_name() == name)
            .ok_or(ProtonPassMessagePackFailure::Malformed)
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

    /// IANA COSE key type names; non-names are catalog phrases.
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        use ImportFeedbackKey as Key;
        match self {
            Self::Okp => ProtonPassPasskeySkipDetail::identifier("OKP"),
            Self::Rsa => ProtonPassPasskeySkipDetail::identifier("RSA"),
            Self::Symmetric => ProtonPassPasskeySkipDetail::identifier("Symmetric"),
            Self::Akp => ProtonPassPasskeySkipDetail::identifier("AKP"),
            Self::HssLms => ProtonPassPasskeySkipDetail::identifier("HSS-LMS"),
            Self::WalnutDsa => ProtonPassPasskeySkipDetail::identifier("WalnutDSA"),
            Self::Reserved => ProtonPassPasskeySkipDetail::identifier("Reserved"),
            Self::Text => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailTextLabel),
            Self::Unrecognized => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailUnrecognized)
            }
        }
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

    /// IANA COSE algorithm names; non-names are catalog phrases.
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        use ImportFeedbackKey as Key;
        match self {
            Self::Absent => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailNone),
            Self::EdDsa => ProtonPassPasskeySkipDetail::identifier("EdDSA"),
            Self::Ed25519 => ProtonPassPasskeySkipDetail::identifier("Ed25519"),
            Self::Es384 => ProtonPassPasskeySkipDetail::identifier("ES384"),
            Self::Es512 => ProtonPassPasskeySkipDetail::identifier("ES512"),
            Self::Es256K => ProtonPassPasskeySkipDetail::identifier("ES256K"),
            Self::Rsa => ProtonPassPasskeySkipDetail::identifier("RSA"),
            Self::MlDsa => ProtonPassPasskeySkipDetail::identifier("ML-DSA"),
            Self::PrivateUse => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailPrivateUse),
            Self::Text => ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailTextLabel),
            Self::Unrecognized => {
                ProtonPassPasskeySkipDetail::Phrase(Key::PasskeyDetailUnrecognized)
            }
        }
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

    /// IANA COSE curve names; non-names are catalog phrases.
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        match self {
            Self::P384 => ProtonPassPasskeySkipDetail::identifier("P-384"),
            Self::P521 => ProtonPassPasskeySkipDetail::identifier("P-521"),
            Self::X25519 => ProtonPassPasskeySkipDetail::identifier("X25519"),
            Self::X448 => ProtonPassPasskeySkipDetail::identifier("X448"),
            Self::Ed25519 => ProtonPassPasskeySkipDetail::identifier("Ed25519"),
            Self::Ed448 => ProtonPassPasskeySkipDetail::identifier("Ed448"),
            Self::Secp256k1 => ProtonPassPasskeySkipDetail::identifier("secp256k1"),
            Self::Unrecognized => {
                ProtonPassPasskeySkipDetail::Phrase(ImportFeedbackKey::PasskeyDetailUnrecognized)
            }
        }
    }
}

impl ProtonPassPasskeyKeyParameter {
    /// COSE EC2 key parameter names.
    const fn detail(self) -> ProtonPassPasskeySkipDetail {
        ProtonPassPasskeySkipDetail::identifier(match self {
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
            assert_eq!(reason.label(), expected, "{reason:?}");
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
            assert_eq!(Member::from_wire_name(wire), Ok(member));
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
        assert_eq!(Member::from_wire_name("uhd"), Err(Failure::Malformed));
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
        assert_eq!(first.total(), 3.into());
        let counts: Vec<_> = first
            .counts()
            .map(|skip| (skip.reason, skip.count))
            .collect();
        assert_eq!(
            counts,
            [
                (ProtonPassPasskeySkipReason::RpIdMismatch, 1.into()),
                (ProtonPassPasskeySkipReason::PrfState, 2.into()),
            ]
        );
    }
}
