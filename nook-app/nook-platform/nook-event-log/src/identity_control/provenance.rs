//! Non-authoritative site hints. A second actor signature binds these to the
//! original event without changing its content address or its control signature.

use ed25519_dalek::VerifyingKey;
use nook_auth2::{AgeArmoredCiphertext, AppId};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::{
    CanonicalEventBodyBytes, Ed25519Signature, EventError, EventId, EventResult,
    IdentityControlOperation, IdentityEvent, SigningIdentity,
};

/// A browser's canonical HTTP(S) origin. Exactly one origin, never a page URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CreationOrigin(String);

impl TryFrom<String> for CreationOrigin {
    type Error = EventError;

    fn try_from(raw: String) -> EventResult<Self> {
        match Url::parse(&raw) {
            Ok(url)
                if matches!(url.scheme(), "https" | "http")
                    && url.origin().ascii_serialization() == raw =>
            {
                Ok(Self(raw))
            }
            _ => Err(EventError::IdentityControlInvalid(
                "invalid creation origin".to_owned(),
            )),
        }
    }
}

impl CreationOrigin {
    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(value) = self;
        value
    }
}

/// A host selected by a successful WebAuthn ceremony, without scheme or port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ObservedRpId(String);

impl TryFrom<String> for ObservedRpId {
    type Error = EventError;

    fn try_from(raw: String) -> EventResult<Self> {
        match Host::parse(&raw) {
            Ok(host)
                if host.to_string() == raw
                    && raw.len() <= 253
                    && raw.split('.').all(|label| {
                        (1..=63).contains(&label.len())
                            && !label.starts_with('-')
                            && !label.ends_with('-')
                            && label
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    }) =>
            {
                Ok(Self(raw))
            }
            _ => Err(EventError::IdentityControlInvalid(
                "invalid creation RP ID".to_owned(),
            )),
        }
    }
}

impl ObservedRpId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(value) = self;
        value
    }
}

/// Earlier records and sessions with no passkey ceremony have no RP evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "id", deny_unknown_fields)]
pub enum CreationRpId {
    #[default]
    Unrecorded,
    Observed(ObservedRpId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSealedPlatform {
    pub app_id: AppId,
    pub ciphertext: AgeArmoredCiphertext,
}

/// Older readers omit the whole field. Its absence does not authorize any
/// operation, select a credential or imply a match to the current browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", deny_unknown_fields)]
pub enum IdentityProvenance {
    #[default]
    Unrecorded,
    Recorded {
        origin: CreationOrigin,
        rp_id: CreationRpId,
        recipients: Vec<MemberSealedPlatform>,
        signature: Ed25519Signature,
    },
}

impl IdentityProvenance {
    // Serde's skip_serializing_if callback requires a boolean. Omitting this
    // field preserves the previous storage form for existing records.
    pub(super) fn unrecorded(&self) -> bool {
        matches!(self, Self::Unrecorded)
    }
}

#[derive(Serialize)]
enum SignaturePurpose {
    IdentityProvenanceV1,
}

#[derive(Serialize)]
struct ProvenanceMessage<'a> {
    purpose: SignaturePurpose,
    event_id: EventId,
    origin: &'a CreationOrigin,
    rp_id: &'a CreationRpId,
    recipients: &'a [MemberSealedPlatform],
}

impl ProvenanceMessage<'_> {
    fn canonical_bytes(&self) -> EventResult<CanonicalEventBodyBytes> {
        CanonicalEventBodyBytes::from_json(&serde_json::to_value(self)?)
    }
}

pub struct ProvenanceSigning<'a> {
    pub origin: CreationOrigin,
    pub rp_id: CreationRpId,
    pub recipients: Vec<MemberSealedPlatform>,
    pub signer: &'a SigningIdentity,
}

/// Prefer the annotated copy when an older client re-encoded the same event.
/// Keep exact equality separate since two different annotations must conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventCopyComparison {
    KeepExisting,
    PreferIncoming,
    Diverged,
}

impl IdentityEvent {
    #[must_use]
    pub fn compare_copy(&self, other: &Self) -> EventCopyComparison {
        match (&self.provenance, &other.provenance) {
            _ if self == other => EventCopyComparison::KeepExisting,
            _ if self.body != other.body || self.signature != other.signature => {
                EventCopyComparison::Diverged
            }
            (IdentityProvenance::Unrecorded, IdentityProvenance::Recorded { .. })
                if other.validate_envelope(&self.body.identity_id).is_ok() =>
            {
                EventCopyComparison::PreferIncoming
            }
            (IdentityProvenance::Recorded { .. }, IdentityProvenance::Unrecorded)
                if self.validate_envelope(&self.body.identity_id).is_ok() =>
            {
                EventCopyComparison::KeepExisting
            }
            _ => EventCopyComparison::Diverged,
        }
    }

    fn provenance_id(&self) -> EventResult<EventId> {
        match self.body.operations.as_slice() {
            [IdentityControlOperation::IdentityCreated { .. }] => self.id(),
            operations
                if operations
                    .iter()
                    .any(|op| matches!(op, IdentityControlOperation::VaultRegistered { .. })) =>
            {
                self.id()
            }
            _ => Err(EventError::IdentityControlInvalid(
                "provenance requires keyring creation or vault registration".to_owned(),
            )),
        }
    }

    pub fn with_provenance(mut self, request: ProvenanceSigning<'_>) -> EventResult<Self> {
        let ProvenanceSigning {
            origin,
            rp_id,
            recipients,
            signer,
        } = request;
        let message = ProvenanceMessage {
            purpose: SignaturePurpose::IdentityProvenanceV1,
            event_id: self.provenance_id()?,
            origin: &origin,
            rp_id: &rp_id,
            recipients: &recipients,
        };
        let signature = Ed25519Signature::sign(&message.canonical_bytes()?, signer.signing_key());
        self.provenance = IdentityProvenance::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        };
        Ok(self)
    }

    pub(super) fn verify_provenance(&self, key: &VerifyingKey) -> EventResult<()> {
        let IdentityProvenance::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = &self.provenance
        else {
            return Ok(());
        };
        let message = ProvenanceMessage {
            purpose: SignaturePurpose::IdentityProvenanceV1,
            event_id: self.provenance_id()?,
            origin,
            rp_id,
            recipients,
        };
        signature.verify(&message.canonical_bytes()?, key)
    }
}
