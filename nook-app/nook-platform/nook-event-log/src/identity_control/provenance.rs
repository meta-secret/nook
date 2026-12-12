//! Non-authoritative site hints. A second actor signature binds these to the
//! original event without changing its content address or its control signature.

mod input;

use ed25519_dalek::VerifyingKey;
use nook_app_common::{
    Current, MigrationError, Nested, NestedPayload, ObjectId, ObjectVersion, ReadNested,
    VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::{AgeArmoredCiphertext, AppId};
use serde::de::{MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use url::{Host, Url};

use crate::{
    CanonicalEventBodyBytes, Ed25519Signature, EventError, EventId, EventResult,
    IdentityControlOperation, IdentityEventV2, SigningIdentity,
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

/// A host selected by a successful `WebAuthn` ceremony, without scheme or port.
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
#[serde(try_from = "StoredRpId")]
pub enum CreationRpIdV1 {
    #[default]
    Unrecorded,
    Observed(ObservedRpId),
}

// Serde's adjacent tag reader also accepts [variant_index, content]. Such
// sequences could masquerade as a versioned RP inside old evidence. Require
// the signed mapping shape, and distinguish an absent ID from explicit null.
struct StoredRpId(RpFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RpFields {
    state: RpState,
    #[serde(default)]
    id: RpIdField,
}

#[derive(Deserialize)]
enum RpState {
    Unrecorded,
    Observed,
}

#[derive(Default, Deserialize)]
#[serde(from = "ObservedRpId")]
struct RpIdField(Option<ObservedRpId>);

impl From<ObservedRpId> for RpIdField {
    fn from(id: ObservedRpId) -> Self {
        Self(Some(id))
    }
}

struct RpMap;

impl<'de> Visitor<'de> for RpMap {
    type Value = StoredRpId;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a relying party observation mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        RpFields::deserialize(MapAccessDeserializer::new(map)).map(StoredRpId)
    }
}

impl<'de> Deserialize<'de> for StoredRpId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(RpMap)
    }
}

impl TryFrom<StoredRpId> for CreationRpIdV1 {
    type Error = EventError;

    fn try_from(StoredRpId(fields): StoredRpId) -> EventResult<Self> {
        let RpIdField(id) = fields.id;
        match (fields.state, id) {
            (RpState::Unrecorded, None) => Ok(Self::Unrecorded),
            (RpState::Observed, Some(id)) => Ok(Self::Observed(id)),
            (RpState::Unrecorded, Some(_)) | (RpState::Observed, None) => Err(
                EventError::ParseStoredEvent("inconsistent relying party observation".to_owned()),
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSealedPlatform {
    pub app_id: AppId,
    pub ciphertext: AgeArmoredCiphertext,
}

/// Older readers omit the whole field. Its absence does not authorize any
/// operation, select a credential or imply a match to the current browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", deny_unknown_fields)]
pub enum IdentityProvenanceV1 {
    #[default]
    Unrecorded,
    Recorded {
        origin: CreationOrigin,
        rp_id: CreationRpIdV1,
        recipients: Vec<MemberSealedPlatform>,
        signature: Ed25519Signature,
    },
}

/// The RP observation has its own revision inside current evidence. The
/// original signature covers the observation itself, never its storage tag.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", deny_unknown_fields)]
pub enum IdentityProvenanceV2 {
    #[default]
    Unrecorded,
    Recorded {
        origin: CreationOrigin,
        rp_id: Nested<CreationRpIdVersions>,
        recipients: Vec<MemberSealedPlatform>,
        signature: Ed25519Signature,
    },
}

pub type CreationRpId = Current<CreationRpIdVersions>;
pub type IdentityProvenance = Current<IdentityProvenanceVersions>;

impl Versioned for CreationRpIdV1 {
    type Family = CreationRpIdVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum CreationRpIdVersions {
    V1(CreationRpIdV1),
}

impl From<CreationRpIdV1> for CreationRpIdVersions {
    fn from(value: CreationRpIdV1) -> Self {
        Self::V1(value)
    }
}

impl CreationRpIdVersions {
    /// Borrow the original observation covered by the actor's signature.
    #[must_use]
    pub fn signed(&self) -> &CreationRpIdV1 {
        let Self::V1(value) = self;
        value
    }
}

impl ReadNested for CreationRpIdVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        payload.read().map(Self::V1)
    }
}

impl VersionFamily for CreationRpIdVersions {
    const ID: ObjectId = ObjectId::CreationRpId;
    type Current = CreationRpIdV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(rp_id) = self;
        Ok(rp_id)
    }
}

impl Versioned for IdentityProvenanceV1 {
    type Family = IdentityProvenanceVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

impl Versioned for IdentityProvenanceV2 {
    type Family = IdentityProvenanceVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum IdentityProvenanceVersions {
    V1(IdentityProvenanceV1),
    V2(IdentityProvenanceV2),
}

impl From<IdentityProvenanceV1> for IdentityProvenanceVersions {
    fn from(value: IdentityProvenanceV1) -> Self {
        Self::V1(value)
    }
}

impl From<IdentityProvenanceV2> for IdentityProvenanceVersions {
    fn from(value: IdentityProvenanceV2) -> Self {
        Self::V2(value)
    }
}

impl ReadNested for IdentityProvenanceVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        match payload.version {
            IdentityProvenanceV1::VERSION => payload.read().map(Self::V1),
            IdentityProvenanceV2::VERSION => payload.read().map(Self::V2),
            _ => Err(payload.unsupported()),
        }
    }
}

impl From<IdentityProvenanceV1> for IdentityProvenanceV2 {
    fn from(value: IdentityProvenanceV1) -> Self {
        match value {
            IdentityProvenanceV1::Unrecorded => Self::Unrecorded,
            IdentityProvenanceV1::Recorded {
                origin,
                rp_id,
                recipients,
                signature,
            } => Self::Recorded {
                origin,
                rp_id: Nested::new(CreationRpIdVersions::V1(rp_id)),
                recipients,
                signature,
            },
        }
    }
}

impl VersionFamily for IdentityProvenanceVersions {
    const ID: ObjectId = ObjectId::IdentityProvenance;
    type Current = IdentityProvenanceV2;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn advance(self) -> Self {
        match self {
            Self::V1(value) => Self::V2(value.upgrade()),
            current @ Self::V2(_) => current,
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V2(mut evidence) = self else {
            return Err(MigrationError::TargetMismatch {
                requested: Self::CURRENT,
                actual: self.version(),
            });
        };
        if let IdentityProvenanceV2::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = evidence
        {
            evidence = IdentityProvenanceV2::Recorded {
                origin,
                rp_id: Nested::new(rp_id.curr()?.into()),
                recipients,
                signature,
            };
        }
        Ok(evidence)
    }
}

impl IdentityProvenanceVersions {
    pub(super) fn missing() -> Nested<Self> {
        Nested::new(Self::from(IdentityProvenance::Unrecorded))
    }

    pub(super) fn unrecorded(evidence: &Nested<Self>) -> bool {
        matches!(
            evidence.as_family(),
            Self::V1(IdentityProvenanceV1::Unrecorded) | Self::V2(IdentityProvenanceV2::Unrecorded)
        )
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
    rp_id: &'a CreationRpIdV1,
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

impl IdentityEventV2 {
    /// Storage readers resolve historical evidence before returning an event.
    pub fn provenance(&self) -> EventResult<&IdentityProvenance> {
        match self.provenance.as_family() {
            IdentityProvenanceVersions::V2(evidence) => Ok(evidence),
            IdentityProvenanceVersions::V1(_) => Err(EventError::IdentityControlInvalid(
                "historical evidence requires migration".to_owned(),
            )),
        }
    }

    #[must_use]
    pub fn compare_copy(&self, other: &Self) -> EventCopyComparison {
        match (self.provenance(), other.provenance()) {
            _ if self == other => EventCopyComparison::KeepExisting,
            _ if self.body != other.body || self.signature != other.signature => {
                EventCopyComparison::Diverged
            }
            (Ok(IdentityProvenance::Unrecorded), Ok(IdentityProvenance::Recorded { .. }))
                if other.validate_envelope(&self.body.identity_id).is_ok() =>
            {
                EventCopyComparison::PreferIncoming
            }
            (Ok(IdentityProvenance::Recorded { .. }), Ok(IdentityProvenance::Unrecorded))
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
        self.provenance = Nested::new(IdentityProvenanceVersions::from(
            IdentityProvenance::Recorded {
                origin,
                rp_id: Nested::new(rp_id.into()),
                recipients,
                signature,
            },
        ));
        Ok(self)
    }

    pub(super) fn verify_provenance(&self, key: &VerifyingKey) -> EventResult<()> {
        let IdentityProvenance::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = self.provenance()?
        else {
            return Ok(());
        };
        let message = ProvenanceMessage {
            purpose: SignaturePurpose::IdentityProvenanceV1,
            event_id: self.provenance_id()?,
            origin,
            rp_id: rp_id.as_family().signed(),
            recipients,
        };
        signature.verify(&message.canonical_bytes()?, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_control::test_fixtures::{
        AppKey, IdentityControlLog, IdentityEventBody, IdentityEventInsertStatus,
        IdentityEventSigning, IdentityGenesisRequest, IdentityId, IdentityMemberKeys, IsoTimestamp,
        MemberLabel,
    };
    use crate::{IdentityEvent, IdentityEventV1, IdentityEventVersions};
    use nook_app_common::Migration;

    #[test]
    fn only_canonical_site_origins_and_bare_rp_hosts_are_recordable() -> anyhow::Result<()> {
        for malformed in [
            "{state: Unrecorded, origin: 'https://nokey.sh'}",
            "{state: Unrecorded, id: nokey.sh}",
            "{state: Unrecorded, id: null}",
            "{state: Observed}",
            "[1, nokey.sh]",
            "[0, null]",
            "{state: Observed, id: 'https://nokey.sh'}",
        ] {
            assert!(serde_yaml::from_str::<CreationRpIdV1>(malformed).is_err());
        }
        for value in [
            "https://nokey.sh",
            "https://app.meta-secret.io",
            "http://localhost:5173",
        ] {
            assert_eq!(CreationOrigin::try_from(value.to_owned())?.as_str(), value);
        }
        for value in [
            "null",
            "https://u:p@nokey.sh",
            "https://nokey.sh/path",
            "https://nokey.sh?key=secret",
            "https://nokey.sh#token",
            "chrome-extension://extensionid",
            "file:///private",
            "https://nokey.sh:443",
        ] {
            assert!(CreationOrigin::try_from(value.to_owned()).is_err());
        }
        for value in ["nokey.sh", "localhost"] {
            assert_eq!(ObservedRpId::try_from(value.to_owned())?.as_str(), value);
        }
        for value in [
            "https://nokey.sh",
            "nokey.sh:443",
            "user@example.com",
            "a..b",
            "-bad",
            "example.com/",
        ] {
            assert!(ObservedRpId::try_from(value.to_owned()).is_err());
        }
        Ok(())
    }

    #[derive(Serialize, Deserialize)]
    struct LegacyIdentityEvent {
        #[serde(flatten)]
        body: IdentityEventBody,
        signature: Ed25519Signature,
    }

    struct Author {
        signer: SigningIdentity,
        member: IdentityMemberKeys,
    }

    impl Author {
        fn new() -> anyhow::Result<Self> {
            let (signer, _) = SigningIdentity::generate()?;
            let app = AppKey::generate()?;
            let member = IdentityMemberKeys {
                app_id: app.app_id().clone(),
                encryption_public_key: app.public_key(),
                signing_public_key: signer.public_key(),
                label: MemberLabel::from_trusted(String::new()),
            };
            Ok(Self { signer, member })
        }

        fn genesis(&self) -> anyhow::Result<IdentityEvent> {
            Ok(IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id: &IdentityId::generate()?,
                founder: self.member.clone(),
                signing: IdentityEventSigning {
                    signing_key: self.signer.signing_key(),
                    created_at: &IsoTimestamp::parse("2026-10-12T00:00:00Z")?,
                },
            })?)
        }

        fn evidence(&self, origin: &str) -> EventResult<ProvenanceSigning<'_>> {
            Ok(ProvenanceSigning {
                origin: CreationOrigin::try_from(origin.to_owned())?,
                rp_id: CreationRpId::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
                recipients: vec![],
                signer: &self.signer,
            })
        }
    }

    #[test]
    fn original_readers_retain_the_signed_body_event_id_and_deduplication() -> anyhow::Result<()> {
        let author = Author::new()?;
        let bare = author.genesis()?;
        let annotated = bare
            .clone()
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let storage = annotated.serialize_storage_yaml()?;
        assert_eq!(IdentityEvent::parse_storage_bytes(&storage)?, annotated);
        let downgrade = Migration {
            from: IdentityEventV2::VERSION,
            to: IdentityEventV1::VERSION,
        };
        let source = IdentityEventVersions::V2(annotated.clone());
        assert!(
            matches!(source.migrate(downgrade), Err(MigrationError::Unsupported(path)) if path == downgrade)
        );
        let legacy: LegacyIdentityEvent = serde_yaml::from_slice(storage.as_ref())?;
        let legacy_copy = serde_yaml::to_string(&legacy)?.into_bytes().into();
        assert_ne!(bare.serialize_storage_yaml()?, legacy_copy);
        let stripped = IdentityEvent::parse_storage_bytes(&legacy_copy)?;
        assert_eq!(stripped, bare);
        let id = &bare.body.identity_id;
        assert_eq!(
            stripped.validate_envelope(id)?,
            annotated.validate_envelope(id)?
        );
        assert_eq!(
            stripped.compare_copy(&annotated),
            EventCopyComparison::PreferIncoming
        );
        assert_eq!(
            annotated.compare_copy(&stripped),
            EventCopyComparison::KeepExisting
        );
        for (first, next) in [(&stripped, &annotated), (&annotated, &stripped)] {
            let log = IdentityControlLog::new(id.clone())
                .insert(first.clone())?
                .log;
            let merged = log.insert(next.clone())?;
            assert_eq!(merged.status, IdentityEventInsertStatus::Duplicate);
            assert_eq!(
                merged.log.storage_bytes()?,
                vec![(annotated.id()?, storage.clone())]
            );
        }
        Ok(())
    }

    impl Author {
        fn legacy_evidence(&self, event: &IdentityEvent) -> EventResult<IdentityProvenanceV1> {
            let request = self.evidence("https://app.nokey.sh")?;
            let message = ProvenanceMessage {
                purpose: SignaturePurpose::IdentityProvenanceV1,
                event_id: event.id()?,
                origin: &request.origin,
                rp_id: &request.rp_id,
                recipients: &request.recipients,
            };
            let signature =
                Ed25519Signature::sign(&message.canonical_bytes()?, self.signer.signing_key());
            Ok(IdentityProvenanceV1::Recorded {
                origin: request.origin,
                rp_id: request.rp_id,
                recipients: request.recipients,
                signature,
            })
        }
    }

    #[test]
    fn only_the_evidence_upgrades_inside_a_current_envelope() -> anyhow::Result<()> {
        let author = Author::new()?;
        let mut mixed = author.genesis()?;
        let old = author.legacy_evidence(&mixed)?;
        mixed.provenance = Nested::new(IdentityProvenanceVersions::V1(old.clone()));
        let stored = mixed.serialize_storage_yaml()?;
        assert_eq!(
            VersionedObject::version_of(&mixed),
            IdentityEventV2::VERSION
        );
        assert_eq!(
            mixed.provenance.as_family().version(),
            IdentityProvenanceV1::VERSION
        );
        let current = IdentityEvent::parse_storage_bytes(&stored)?;
        assert_eq!(
            VersionedObject::version_of(&current),
            VersionedObject::version_of(&mixed)
        );
        assert_eq!(
            current.provenance.as_family().version(),
            IdentityProvenanceV2::VERSION
        );
        assert_eq!(
            current.body.to_canonical_bytes()?,
            mixed.body.to_canonical_bytes()?
        );
        assert_eq!(current.signature, mixed.signature);
        assert_eq!(
            current.validate_envelope(&mixed.body.identity_id)?,
            mixed.id()?
        );
        let IdentityProvenanceV1::Recorded {
            rp_id: old_rp,
            signature: old_signature,
            ..
        } = old
        else {
            anyhow::bail!("missing old evidence");
        };
        let IdentityProvenanceV2::Recorded {
            rp_id, signature, ..
        } = current.provenance()?
        else {
            anyhow::bail!("missing migrated evidence");
        };
        assert_eq!(rp_id.as_family().version(), CreationRpIdV1::VERSION);
        assert_eq!(rp_id.as_family().signed(), &old_rp);
        assert_eq!(signature, &old_signature);
        assert_eq!(IdentityEventVersions::V2(mixed).curr()?, current);
        assert_eq!(
            serde_yaml::from_slice::<IdentityEventV2>(stored.as_ref())?,
            current
        );
        let rewritten = current.serialize_storage_yaml()?;
        assert_ne!(stored, rewritten);
        assert_eq!(IdentityEvent::parse_storage_bytes(&rewritten)?, current);
        assert_eq!(
            IdentityEvent::parse_storage_bytes(&rewritten)?.serialize_storage_yaml()?,
            rewritten
        );
        Ok(())
    }

    #[derive(Serialize)]
    struct DraftEnvelope<'a> {
        version: semver::Version,
        #[serde(flatten)]
        body: &'a IdentityEventBody,
        signature: &'a Ed25519Signature,
        #[serde(skip_serializing_if = "Option::is_none")]
        provenance: Option<&'a IdentityProvenanceV1>,
    }

    #[test]
    fn draft_copies_retain_both_signatures_when_reencoded() -> anyhow::Result<()> {
        let author = Author::new()?;
        let bare = author.genesis()?;
        let old = author.legacy_evidence(&bare)?;
        let annotated = bare
            .clone()
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        for (provenance, expected) in [(None, &bare), (Some(&old), &annotated)] {
            let draft = DraftEnvelope {
                version: semver::Version::new(2, 0, 0),
                body: &bare.body,
                signature: &bare.signature,
                provenance,
            };
            let bytes = serde_yaml::to_string(&draft)?.into_bytes().into();
            let current = IdentityEvent::parse_storage_bytes(&bytes)?;
            assert_eq!(&current, expected);
            assert_eq!(
                current.validate_envelope(&bare.body.identity_id)?,
                bare.id()?
            );
            assert_ne!(current.serialize_storage_yaml()?, bytes);
            if provenance.is_some() {
                let json = serde_json::to_string(&draft)?;
                for invalid in ["", r#""version":2,"#] {
                    let altered = json.replacen(r#""version":"2.0.0","#, invalid, 1);
                    assert_ne!(altered, json);
                    assert!(serde_json::from_str::<IdentityEvent>(&altered).is_err());
                    assert!(
                        IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err()
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_versioned_evidence_payload_requires_named_fields() -> anyhow::Result<()> {
        let author = Author::new()?;
        let mut event = author.genesis()?;
        let old = author.legacy_evidence(&event)?;
        let IdentityProvenanceV1::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = &old
        else {
            anyhow::bail!("missing signed evidence");
        };
        let positional =
            serde_json::to_string(&("Recorded", origin, rp_id, recipients, signature))?;
        let current = IdentityProvenanceV2::from(old.clone());
        let IdentityProvenanceV2::Recorded { rp_id, .. } = &current else {
            anyhow::bail!("missing current evidence");
        };
        let positional_current =
            serde_json::to_string(&("Recorded", origin, rp_id, recipients, signature))?;
        let named = serde_json::to_string(&old)?;
        let draft = DraftEnvelope {
            version: semver::Version::new(2, 0, 0),
            body: &event.body,
            signature: &event.signature,
            provenance: Some(&old),
        };
        let legacy_json = serde_json::to_string(&draft)?;
        event.provenance = Nested::new(IdentityProvenanceVersions::V1(old));
        let mixed_json = serde_json::to_string(&event)?;
        let named_current = serde_json::to_string(&current)?;
        event.provenance = Nested::new(IdentityProvenanceVersions::V2(current));
        let current_json = serde_json::to_string(&event)?;
        for (json, named, positional) in [
            (legacy_json, &named, &positional),
            (mixed_json, &named, &positional),
            (current_json, &named_current, &positional_current),
        ] {
            let altered = json.replacen(named, positional, 1);
            assert_ne!(altered, json);
            assert!(serde_json::from_str::<IdentityEvent>(&altered).is_err());
            assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn an_rp_observation_always_requires_named_fields() -> anyhow::Result<()> {
        let author = Author::new()?;
        let mut event = author.genesis()?;
        let old = author.legacy_evidence(&event)?;
        let draft = DraftEnvelope {
            version: semver::Version::new(2, 0, 0),
            body: &event.body,
            signature: &event.signature,
            provenance: Some(&old),
        };
        let legacy_json = serde_json::to_string(&draft)?;
        event.provenance = Nested::new(IdentityProvenanceVersions::V1(old));
        let mixed_json = serde_json::to_string(&event)?;
        let current = IdentityEventVersions::V2(event).curr()?;
        let current_json = serde_json::to_string(&current)?;
        for json in [legacy_json, mixed_json, current_json] {
            for malformed in [
                r#"[1,"nokey.sh"]"#,
                "[0,null]",
                r#"["Observed","nokey.sh"]"#,
            ] {
                let altered =
                    json.replacen(r#"{"state":"Observed","id":"nokey.sh"}"#, malformed, 1);
                assert_ne!(altered, json);
                assert!(
                    serde_json::from_str::<IdentityEvent>(&altered).is_err(),
                    "{malformed}"
                );
                assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn nested_tags_must_match_the_signed_evidence_and_the_parent_format() -> anyhow::Result<()> {
        let author = Author::new()?;
        let annotated = author
            .genesis()?
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let json = serde_json::to_string(&annotated)?;
        for (source, invalid) in [
            (r#""version":2"#, r#""version":"2.0.0""#),
            (r#""provenance":[2,"#, r#""provenance":[0,"#),
            (r#""provenance":[2,"#, r#""provenance":[1,"#),
            (r#""provenance":[2,"#, r#""provenance":[3,"#),
            (r#""provenance":[2,"#, r#""provenance":[null,"#),
            (r#""rp_id":[1,"#, r#""rp_id":[0,"#),
            (r#""rp_id":[1,"#, r#""rp_id":[2,"#),
            (r#""rp_id":[1,"#, r#""rp_id":["1","#),
            (
                r#""rp_id":[1,{"state":"Observed","id":"nokey.sh"}]"#,
                r#""rp_id":[1]"#,
            ),
            (r#""id":"nokey.sh"}]"#, r#""id":"nokey.sh"},0]"#),
        ] {
            let altered = json.replacen(source, invalid, 1);
            assert_ne!(altered, json);
            assert!(serde_json::from_str::<IdentityEvent>(&altered).is_err());
            assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn signed_evidence_requires_one_explicit_current_version() -> anyhow::Result<()> {
        let author = Author::new()?;
        let annotated = author
            .genesis()?
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let json = serde_json::to_string(&annotated)?;
        let version = format!(r#""version":{},"#, IdentityEventV2::VERSION);
        assert!(json.contains(&version));
        assert_eq!(serde_json::from_str::<IdentityEventV2>(&json)?, annotated);
        assert!(serde_json::from_str::<IdentityEventV1>(&json).is_err());
        for replacement in [
            String::new(),
            format!(r#""version":{},"#, IdentityEventV1::VERSION),
            format!("{version}{version}"),
            r#""version":null,"#.to_owned(),
            r#""version":"99.0.0","#.to_owned(),
        ] {
            let altered = json.replacen(&version, &replacement, 1);
            assert!(serde_json::from_str::<IdentityEventV1>(&altered).is_err());
            assert!(serde_json::from_str::<IdentityEventV2>(&altered).is_err());
            assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn mixed_copies_never_hide_tampering_transplants_or_conflicting_hints() -> anyhow::Result<()> {
        let author = Author::new()?;
        let bare = author.genesis()?;
        let annotated = bare
            .clone()
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let different = bare
            .clone()
            .with_provenance(author.evidence("https://nokey.sh")?)?;
        assert_eq!(
            annotated.compare_copy(&different),
            EventCopyComparison::Diverged
        );
        let batch = [
            annotated.serialize_storage_yaml()?,
            bare.serialize_storage_yaml()?,
            different.serialize_storage_yaml()?,
        ];
        let Err(rejection) =
            IdentityControlLog::new(bare.body.identity_id.clone()).union_storage_bytes(&batch)
        else {
            anyhow::bail!("conflicting signed copies cannot be merged");
        };
        assert_eq!(
            rejection.log.storage_bytes()?,
            vec![(annotated.id()?, annotated.serialize_storage_yaml()?)]
        );
        let mut transplanted = author.genesis()?;
        transplanted.provenance = annotated.provenance.clone();
        assert!(
            transplanted
                .validate_envelope(&transplanted.body.identity_id)
                .is_err()
        );
        assert_eq!(
            bare.compare_copy(&transplanted),
            EventCopyComparison::Diverged
        );
        let mut tampered = annotated;
        let mut evidence = tampered.provenance.curr()?;
        let IdentityProvenance::Recorded { rp_id, .. } = &mut evidence else {
            anyhow::bail!("missing signed evidence");
        };
        *rp_id = Nested::new(CreationRpIdVersions::V1(CreationRpId::Unrecorded));
        tampered.provenance = Nested::new(IdentityProvenanceVersions::V2(evidence));
        assert!(tampered.validate_envelope(&bare.body.identity_id).is_err());
        assert_eq!(bare.compare_copy(&tampered), EventCopyComparison::Diverged);
        assert_eq!(tampered.compare_copy(&bare), EventCopyComparison::Diverged);
        let mut invalid = bare.clone();
        invalid.signature = transplanted.signature;
        assert_eq!(
            invalid.compare_copy(&different),
            EventCopyComparison::Diverged
        );
        Ok(())
    }
}
