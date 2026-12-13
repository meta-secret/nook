//! Non-authoritative site hints. A second actor signature binds these to the
//! original event without changing its content address or its control signature.

use ed25519_dalek::VerifyingKey;
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionError, VersionFamily, Versioned, VersionedObject,
};
use nook_auth2::{AgeArmoredCiphertext, AppId};
use serde::{Deserialize, Serialize};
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

/// Sessions without a passkey ceremony have no RP evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "id", deny_unknown_fields)]
pub enum CreationRpIdV1 {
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

/// Absence of evidence does not authorize any operation, select a credential
/// or imply a match to the current browser.
/// The RP observation has its own revision inside current evidence. The
/// original signature covers the observation itself, never its storage tag.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", deny_unknown_fields)]
pub enum IdentityProvenanceV2 {
    #[default]
    Unrecorded,
    Recorded {
        origin: CreationOrigin,
        rp_id: CreationRpIdVersions,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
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

impl VersionFamily for CreationRpIdVersions {
    const ID: ObjectId = ObjectId::CreationRpId;
    type Current = CreationRpIdV1;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V1(rp_id) = self;
        rp_id
    }
}

impl Versioned for IdentityProvenanceV2 {
    type Family = IdentityProvenanceVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum IdentityProvenanceVersions {
    V2(IdentityProvenanceV2),
}

impl From<IdentityProvenanceV2> for IdentityProvenanceVersions {
    fn from(value: IdentityProvenanceV2) -> Self {
        Self::V2(value)
    }
}

impl VersionFamily for IdentityProvenanceVersions {
    const ID: ObjectId = ObjectId::IdentityProvenance;
    type Current = IdentityProvenanceV2;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(provenance) = self;
        match provenance {
            IdentityProvenanceV2::Unrecorded => IdentityProvenanceV2::Unrecorded,
            IdentityProvenanceV2::Recorded {
                origin,
                rp_id,
                recipients,
                signature,
            } => IdentityProvenanceV2::Recorded {
                origin,
                rp_id: rp_id.curr().into(),
                recipients,
                signature,
            },
        }
    }
}

impl IdentityProvenanceVersions {
    pub(super) fn unrecorded() -> Self {
        Self::V2(IdentityProvenance::Unrecorded)
    }
}

/// The signature domain is independent of the storage revision.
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

/// Prefer the signed annotation over an unrecorded copy of the same event.
/// Keep exact equality separate since two different annotations must conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventCopyComparison {
    KeepExisting,
    PreferIncoming,
    Diverged,
}

impl IdentityEventV2 {
    #[must_use]
    pub fn provenance(&self) -> &IdentityProvenance {
        let IdentityProvenanceVersions::V2(evidence) = &self.provenance;
        evidence
    }

    #[must_use]
    pub fn compare_copy(&self, other: &Self) -> EventCopyComparison {
        match (self.provenance(), other.provenance()) {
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
        self.provenance = IdentityProvenanceVersions::V2(IdentityProvenance::Recorded {
            origin,
            rp_id: rp_id.into(),
            recipients,
            signature,
        });
        Ok(self)
    }

    pub(super) fn verify_provenance(&self, key: &VerifyingKey) -> EventResult<()> {
        let IdentityProvenance::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = self.provenance()
        else {
            return Ok(());
        };
        let message = ProvenanceMessage {
            purpose: SignaturePurpose::IdentityProvenanceV1,
            event_id: self.provenance_id()?,
            origin,
            rp_id: rp_id.signed(),
            recipients,
        };
        signature.verify(&message.canonical_bytes()?, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_control::test_fixtures::{
        AppKey, IdentityControlLog, IdentityEventInsertStatus, IdentityEventSigning,
        IdentityGenesisRequest, IdentityId, IdentityMemberKeys, IsoTimestamp, MemberLabel,
    };
    use crate::{IdentityEvent, IdentityEventVersions};

    #[test]
    fn only_canonical_site_origins_and_bare_rp_hosts_are_recordable() -> anyhow::Result<()> {
        for malformed in [
            "{state: Unrecorded, origin: 'https://nokey.sh'}",
            "{state: Unrecorded, id: nokey.sh}",
            "{state: Observed}",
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
    fn annotated_and_unrecorded_copies_retain_the_signed_body_event_id_and_deduplication()
    -> anyhow::Result<()> {
        let author = Author::new()?;
        let bare = author.genesis()?;
        let annotated = bare
            .clone()
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let storage = annotated.serialize_storage_yaml()?;
        assert_eq!(IdentityEvent::parse_storage_bytes(&storage)?, annotated);
        let unrecorded = IdentityEvent::parse_storage_bytes(&bare.serialize_storage_yaml()?)?;
        assert_eq!(unrecorded, bare);
        let id = &bare.body.identity_id;
        assert_eq!(
            unrecorded.validate_envelope(id)?,
            annotated.validate_envelope(id)?
        );
        assert_eq!(
            unrecorded.compare_copy(&annotated),
            EventCopyComparison::PreferIncoming
        );
        assert_eq!(
            annotated.compare_copy(&unrecorded),
            EventCopyComparison::KeepExisting
        );
        for (first, next) in [(&unrecorded, &annotated), (&annotated, &unrecorded)] {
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

    #[test]
    fn a_versioned_evidence_payload_requires_named_fields() -> anyhow::Result<()> {
        let author = Author::new()?;
        let event = author
            .genesis()?
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let IdentityProvenance::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = event.provenance()
        else {
            anyhow::bail!("missing signed evidence");
        };
        let positional =
            serde_json::to_string(&("Recorded", origin, rp_id, recipients, signature))?;
        let named = serde_json::to_string(event.provenance())?;
        let json = serde_json::to_string(&IdentityEventVersions::V2(event))?;
        let altered = json.replacen(&named, &positional, 1);
        assert_ne!(altered, json);
        assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
        Ok(())
    }

    #[test]
    fn an_rp_observation_always_requires_named_fields() -> anyhow::Result<()> {
        let author = Author::new()?;
        let event = author
            .genesis()?
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let json = serde_json::to_string(&IdentityEventVersions::V2(event))?;
        for malformed in [
            r#"[1,"nokey.sh"]"#,
            "[0,null]",
            r#"["Observed","nokey.sh"]"#,
            r#"{"state":"Unrecorded","id":null}"#,
            r#"{"state":1,"id":"nokey.sh"}"#,
        ] {
            let altered = json.replacen(r#"{"state":"Observed","id":"nokey.sh"}"#, malformed, 1);
            assert_ne!(altered, json);
            assert!(IdentityEvent::parse_storage_bytes(&altered.into_bytes().into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn nested_tags_must_match_the_signed_evidence_and_the_parent_format() -> anyhow::Result<()> {
        let author = Author::new()?;
        let event = author
            .genesis()?
            .with_provenance(author.evidence("https://app.nokey.sh")?)?;
        let json = serde_json::to_string(&IdentityEventVersions::V2(event))?;
        for (field, replacement) in [
            (
                r#""provenance":{"version":"V2""#,
                r#""provenance":{"version":1"#,
            ),
            (
                r#""provenance":{"version":"V2""#,
                r#""provenance":{"version":"V1""#,
            ),
            (
                r#""provenance":{"version":"V2""#,
                r#""provenance":{"version":"V3""#,
            ),
            (r#""rp_id":{"version":"V1""#, r#""rp_id":{"version":0"#),
            (r#""rp_id":{"version":"V1""#, r#""rp_id":{"version":"V2""#),
            (
                r#""rp_id":{"version":"V1""#,
                r#""rp_id":{"version":"V1","version":"V1""#,
            ),
            (
                r#""rp_id":{"version":"V1""#,
                r#""rp_id":{"version":"V1","extra":1"#,
            ),
            (r#""rp_id":{"version":"V1","#, r#""rp_id":{"#),
        ] {
            let altered = json.replacen(field, replacement, 1);
            assert_ne!(altered, json);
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
        let mut evidence = tampered.provenance.curr();
        let IdentityProvenance::Recorded { rp_id, .. } = &mut evidence else {
            anyhow::bail!("missing signed evidence");
        };
        *rp_id = CreationRpIdVersions::V1(CreationRpId::Unrecorded);
        tampered.provenance = IdentityProvenanceVersions::V2(evidence);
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
