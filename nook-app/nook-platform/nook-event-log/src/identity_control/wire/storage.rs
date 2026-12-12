//! The envelope revision is outside the signed body. Only the original V1
//! envelope omits it. A missing hint conveys no information about the revision.

use super::{
    AuthKeyId, DeviceSigningPublicKeyV1, Ed25519Signature, EventError, EventId, EventResult,
    EventStorageBytes, IdentityControlOperationV1, IdentityEventBody, IdentityEventSchemaVersion,
    IdentityEventV1, IdentityEventV2, IdentityEventVersions, IdentityId,
    IdentityProvenanceVersions, IsoTimestamp,
};
use crate::{CanonicalEventBodyBytes, IdentityProvenanceV1};
use nook_app_common::{Nested, ObjectVersion, VersionFamily, Versioned};
use semver::Version;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::{fmt, str};

/// There is no caller-supplied version to pair with a V2 payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(into = "u32")]
pub(super) struct IdentityEnvelopeVersion;

impl From<IdentityEnvelopeVersion> for u32 {
    fn from(_: IdentityEnvelopeVersion) -> Self {
        IdentityEventV2::VERSION.get()
    }
}

// A prerelease writer used a semantic version string and plain evidence.
// Numeric envelopes carry tagged evidence, including the earlier numeric pairs.
#[derive(Deserialize)]
#[serde(untagged)]
enum VersionInput {
    Integer(ObjectVersion),
    Draft(Version),
}

#[derive(Default, Deserialize)]
#[serde(try_from = "VersionInput")]
struct EnvelopeRevision(Option<VersionInput>);

impl TryFrom<VersionInput> for EnvelopeRevision {
    type Error = EventError;

    fn try_from(version: VersionInput) -> EventResult<Self> {
        match &version {
            VersionInput::Integer(value) if *value == IdentityEventV2::VERSION => {
                Ok(Self(Some(version)))
            }
            VersionInput::Draft(value) if *value == Version::new(2, 0, 0) => {
                Ok(Self(Some(version)))
            }
            VersionInput::Integer(_) | VersionInput::Draft(_) => Err(EventError::ParseStoredEvent(
                "unsupported identity envelope version".to_owned(),
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ProvenanceInput {
    Nested(Nested<IdentityProvenanceVersions>),
    Draft(IdentityProvenanceV1),
}

#[derive(Default, Deserialize)]
#[serde(try_from = "ProvenanceInput")]
struct ProvenanceField(Option<ProvenanceInput>);

impl TryFrom<ProvenanceInput> for ProvenanceField {
    type Error = EventError;

    fn try_from(value: ProvenanceInput) -> EventResult<Self> {
        let missing = match &value {
            ProvenanceInput::Nested(nested) => IdentityProvenanceVersions::unrecorded(nested),
            ProvenanceInput::Draft(legacy) => matches!(legacy, IdentityProvenanceV1::Unrecorded),
        };
        if missing {
            return Err(EventError::ParseStoredEvent(
                "present provenance requires recorded evidence".to_owned(),
            ));
        }
        Ok(Self(Some(value)))
    }
}

/// Spell out the flattened body for strict reads. Serde's flatten option
/// cannot be combined with `deny_unknown_fields`. Defaults apply to absent
/// keys only, so explicit nulls and duplicate keys are rejected.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedFields {
    #[serde(default)]
    version: EnvelopeRevision,
    schema_version: IdentityEventSchemaVersion,
    identity_id: IdentityId,
    actor_id: AuthKeyId,
    actor_signing_public_key: DeviceSigningPublicKeyV1,
    parents: Vec<EventId>,
    created_at: IsoTimestamp,
    operations: Vec<IdentityControlOperationV1>,
    signature: Ed25519Signature,
    #[serde(default)]
    provenance: ProvenanceField,
}

/// A derived struct also accepts positional sequences. Require a map here so
/// a positional array can never stand in for a versioned envelope. Serde's
/// `MapAccessDeserializer` still delegates every field and duplicate check to
/// the derived reader, including version validation.
pub(super) struct StoredIdentityEvent(TypedFields);

struct EnvelopeMap;

impl<'de> Visitor<'de> for EnvelopeMap {
    type Value = StoredIdentityEvent;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an identity event mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        TypedFields::deserialize(MapAccessDeserializer::new(map)).map(StoredIdentityEvent)
    }
}

impl<'de> Deserialize<'de> for StoredIdentityEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EnvelopeMap)
    }
}

impl StoredIdentityEvent {
    fn into_revision(self) -> EventResult<IdentityEventVersions> {
        let Self(fields) = self;
        fields.schema_version.require_supported()?;
        let body = IdentityEventBody {
            schema_version: fields.schema_version,
            identity_id: fields.identity_id,
            actor_id: fields.actor_id,
            actor_signing_public_key: fields.actor_signing_public_key,
            parents: fields.parents,
            created_at: fields.created_at,
            operations: fields.operations,
        };
        let signature = fields.signature;
        let ProvenanceField(provenance) = fields.provenance;
        if let EnvelopeRevision(Some(source)) = fields.version {
            let provenance = match (source, provenance) {
                (_, None) => IdentityProvenanceVersions::missing(),
                (VersionInput::Integer(_), Some(ProvenanceInput::Nested(value))) => value,
                (VersionInput::Draft(_), Some(ProvenanceInput::Draft(value))) => {
                    Nested::new(IdentityProvenanceVersions::V1(value))
                }
                (VersionInput::Integer(_), Some(ProvenanceInput::Draft(_)))
                | (VersionInput::Draft(_), Some(ProvenanceInput::Nested(_))) => {
                    return Err(EventError::ParseStoredEvent(
                        "identity evidence does not match envelope format".to_owned(),
                    ));
                }
            };
            return Ok(IdentityEventVersions::V2(IdentityEventV2 {
                version: IdentityEnvelopeVersion,
                body,
                signature,
                provenance,
            }));
        }

        // Only the original wire format had no discriminator.
        if provenance.is_some() {
            return Err(EventError::ParseStoredEvent(
                "legacy identity events cannot contain provenance".to_owned(),
            ));
        }
        Ok(IdentityEventVersions::V1(IdentityEventV1 {
            body,
            signature,
        }))
    }
}

impl TryFrom<StoredIdentityEvent> for IdentityEventV1 {
    type Error = EventError;

    fn try_from(stored: StoredIdentityEvent) -> EventResult<Self> {
        let IdentityEventVersions::V1(legacy) = stored.into_revision()? else {
            return Err(EventError::ParseStoredEvent(
                "expected a legacy identity event".to_owned(),
            ));
        };
        Ok(legacy)
    }
}

impl TryFrom<StoredIdentityEvent> for IdentityEventV2 {
    type Error = EventError;

    fn try_from(stored: StoredIdentityEvent) -> EventResult<Self> {
        let IdentityEventVersions::V2(current) = stored.into_revision()? else {
            return Err(EventError::ParseStoredEvent(
                "missing identity envelope version".to_owned(),
            ));
        };
        Ok(IdentityEventVersions::V2(current).curr())
    }
}

impl IdentityEventBody {
    pub fn to_canonical_bytes(&self) -> EventResult<CanonicalEventBodyBytes> {
        let mut body = self.clone();
        body.parents
            .sort_by(|left, right| left.as_str().cmp(right.as_str()));
        // The generic canonical JSON writer is the signing wire boundary.
        let value: Value = serde_json::to_value(&body).map_err(EventError::EventBodySerialize)?;
        CanonicalEventBodyBytes::from_json(&value)
    }

    pub fn event_id(&self) -> EventResult<EventId> {
        Ok(EventId::from_body_bytes(&self.to_canonical_bytes()?))
    }

    #[must_use]
    pub fn is_genesis(&self) -> bool {
        self.parents.is_empty()
    }
}

impl IdentityEventV2 {
    pub fn parse_storage_bytes(bytes: &EventStorageBytes) -> EventResult<Self> {
        let text = str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("identity event bytes are not UTF-8: {e}"))
        })?;
        let stored = serde_yaml::from_str::<StoredIdentityEvent>(text)
            .map_err(|e| EventError::ParseStoredEvent(format!("YAML parse failed: {e}")))?;
        Ok(stored.into_revision()?.curr())
    }

    pub fn serialize_storage_yaml(&self) -> EventResult<EventStorageBytes> {
        let mut yaml =
            serde_yaml::to_string(self).map_err(|e| EventError::EventSerialize(e.to_string()))?;
        if !yaml.ends_with('\n') {
            yaml.push('\n');
        }
        Ok(yaml.into_bytes().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_control::test_fixtures::Fixture;
    use crate::{
        CreationOrigin, CreationRpIdV1, IdentityEvent, IdentityEventSigning,
        IdentityGenesisRequest, IdentityProvenanceV2, MemberSealedPlatform, ObservedRpId,
        ProvenanceSigning, SigningIdentity,
    };
    use nook_app_common::{Migration, MigrationError};

    impl Fixture {
        fn genesis_for(&self, signer: &SigningIdentity) -> EventResult<IdentityEvent> {
            let mut founder = self.founder.keys("Laptop");
            founder.signing_public_key = signer.public_key();
            IdentityEvent::genesis(IdentityGenesisRequest {
                identity_id: &self.identity_id,
                founder,
                signing: IdentityEventSigning {
                    signing_key: signer.signing_key(),
                    created_at: &self.at,
                },
            })
        }

        fn signed_v1(&self) -> anyhow::Result<IdentityEventV1> {
            let genesis = self
                .log
                .genesis_id()
                .and_then(|id| self.log.event(id))
                .ok_or_else(|| anyhow::anyhow!("fixture has no genesis"))?;
            Ok(IdentityEventV1 {
                body: genesis.body.clone(),
                signature: genesis.signature.clone(),
            })
        }
    }

    #[derive(Serialize)]
    struct EvidenceEnvelope<'a, P> {
        #[serde(flatten)]
        bare: &'a IdentityEvent,
        provenance: P,
    }

    #[derive(Serialize)]
    enum Tag {
        V1,
        V2,
    }

    #[derive(Serialize)]
    struct DataFirst<T> {
        data: T,
        version: Tag,
    }

    #[derive(Serialize)]
    #[serde(tag = "state")]
    enum Evidence<'a, Rp> {
        Recorded {
            origin: &'a CreationOrigin,
            rp_id: Rp,
            recipients: &'a [MemberSealedPlatform],
            signature: &'a Ed25519Signature,
        },
    }

    #[test]
    fn data_first_and_legacy_pairs_restore_both_signatures() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let (signer, _) = SigningIdentity::generate()?;
        let bare = fixture.genesis_for(&signer)?;
        let signed = bare.clone().with_provenance(ProvenanceSigning {
            origin: CreationOrigin::try_from("https://app.nokey.sh".to_owned())?,
            rp_id: CreationRpIdV1::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
            recipients: vec![],
            signer: &signer,
        })?;
        let IdentityProvenanceV2::Recorded {
            origin,
            rp_id,
            recipients,
            signature,
        } = signed.provenance()?
        else {
            anyhow::bail!("missing signed evidence");
        };
        let observation = rp_id.as_ref().signed();
        let data_first = EvidenceEnvelope {
            bare: &bare,
            provenance: DataFirst {
                data: Evidence::Recorded {
                    origin,
                    rp_id: DataFirst {
                        data: observation,
                        version: Tag::V1,
                    },
                    recipients,
                    signature,
                },
                version: Tag::V2,
            },
        };
        let legacy_v1 = EvidenceEnvelope {
            bare: &bare,
            provenance: (
                IdentityProvenanceV1::VERSION,
                Evidence::Recorded {
                    origin,
                    rp_id: observation,
                    recipients,
                    signature,
                },
            ),
        };
        let legacy_v2 = EvidenceEnvelope {
            bare: &bare,
            provenance: (
                IdentityProvenanceV2::VERSION,
                Evidence::Recorded {
                    origin,
                    rp_id: (CreationRpIdV1::VERSION, observation),
                    recipients,
                    signature,
                },
            ),
        };
        let written = serde_json::to_string(&signed)?;
        assert!(written.contains(r#""provenance":{"version":"V2","data":"#));
        assert!(written.contains(r#""rp_id":{"version":"V1","data":"#));
        for record in [
            serde_json::to_string(&data_first)?,
            serde_json::to_string(&legacy_v1)?,
            serde_json::to_string(&legacy_v2)?,
        ] {
            assert_ne!(record, written);
            assert_eq!(serde_json::from_str::<IdentityEvent>(&record)?, signed);
            let restored = IdentityEvent::parse_storage_bytes(&record.into_bytes().into())?;
            assert_eq!(
                restored.validate_envelope(&fixture.identity_id)?,
                bare.id()?
            );
            assert_eq!(serde_json::to_string(&restored)?, written);
        }
        let json = serde_json::to_string(&legacy_v2)?;
        for (source, invalid) in [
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
    fn signed_v1_migrates_without_rewriting_the_signed_body() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let legacy = fixture.signed_v1()?;
        let bytes: EventStorageBytes = serde_yaml::to_string(&legacy)?.into_bytes().into();
        let decoded: StoredIdentityEvent = serde_yaml::from_slice(bytes.as_ref())?;
        assert_eq!(decoded.into_revision()?.version(), IdentityEventV1::VERSION);
        assert_eq!(
            serde_yaml::from_slice::<IdentityEventV1>(bytes.as_ref())?,
            legacy
        );
        assert!(serde_yaml::from_slice::<IdentityEventV2>(bytes.as_ref()).is_err());
        let current = IdentityEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(IdentityEventVersions::V1(legacy.clone()).curr(), current);
        assert!(IdentityProvenanceVersions::unrecorded(&current.provenance));
        assert_eq!(current.body, legacy.body);
        assert_eq!(current.signature, legacy.signature);
        assert_eq!(
            current.body.to_canonical_bytes()?,
            legacy.body.to_canonical_bytes()?
        );
        assert_eq!(
            current.validate_envelope(&fixture.identity_id)?,
            legacy.body.event_id()?
        );
        let target = IdentityEventVersions::V1(legacy).migrate(Migration {
            from: IdentityEventV1::VERSION,
            to: IdentityEventV2::VERSION,
        })?;
        assert_eq!(target.version(), IdentityEventV2::VERSION);
        assert_eq!(target.curr(), current);
        let written = current.serialize_storage_yaml()?;
        let decoded: StoredIdentityEvent = serde_yaml::from_slice(written.as_ref())?;
        assert_eq!(decoded.into_revision()?.version(), IdentityEventV2::VERSION);
        assert_eq!(IdentityEvent::parse_storage_bytes(&written)?, current);
        assert_eq!(
            serde_yaml::from_slice::<IdentityEventV2>(written.as_ref())?,
            current
        );
        assert!(serde_yaml::from_slice::<IdentityEventV1>(written.as_ref()).is_err());
        Ok(())
    }

    #[test]
    fn positional_data_cannot_substitute_for_an_envelope() -> anyhow::Result<()> {
        let legacy = Fixture::new()?.signed_v1()?;
        let body = legacy.body;
        let positional = (
            IdentityEventV2::VERSION,
            body.schema_version,
            body.identity_id,
            body.actor_id,
            body.actor_signing_public_key,
            body.parents,
            body.created_at,
            body.operations,
            legacy.signature,
        );
        let json = serde_json::to_vec(&positional)?;
        assert!(serde_json::from_slice::<IdentityEventV1>(&json).is_err());
        assert!(serde_json::from_slice::<IdentityEventV2>(&json).is_err());
        let yaml = serde_yaml::to_string(&positional)?.into_bytes().into();
        assert!(IdentityEvent::parse_storage_bytes(&yaml).is_err());
        Ok(())
    }

    #[test]
    fn malformed_and_unsupported_envelopes_have_no_fallback() -> anyhow::Result<()> {
        let legacy = Fixture::new()?.signed_v1()?;
        let yaml = serde_yaml::to_string(&legacy)?;
        for field in [
            "version: null",
            "version: []",
            "version: {}",
            "version: -1",
            "version: 0",
            "version: 4294967296",
            "version: 1",
            "version: 3",
            "version: 2.0",
            "version: '2'",
            "version: 2\nversion: 2",
            "version: 1.0.0",
            "version: 2.0.0-beta",
            "version: 2.0.0+future",
            "version: 2.1.0",
            "version: 3.0.0",
            "version: 2.0.0\nversion: 2.0.0",
            "extra: true",
            "version: 2.0.0\nextra: true",
            "version: 2\nextra: true",
            "version: 2\nprovenance: [1, {state: Unrecorded}]",
            "version: 2\nprovenance: [2, {state: Unrecorded}]",
            "version: 2\nprovenance: [3, {state: Unrecorded}]",
            "version: 2\nprovenance: {version: V1, data: {state: Unrecorded}}",
            "version: 2\nprovenance: {data: {state: Unrecorded}, version: V2}",
            "version: 2\nprovenance: {version: V2}",
            "version: 2\nprovenance: {version: V2, data: null}",
            "version: 2\nprovenance: {state: Unrecorded}",
            "version: 2\nprovenance: null",
            "schema_version: 1",
            "provenance: null",
            "provenance: {state: Unrecorded}",
            "version: 2.0.0\nprovenance: null",
            "version: 2.0.0\nprovenance: {}",
            "version: 2.0.0\nprovenance: []",
            "version: 2.0.0\nprovenance: {state: Recorded}",
            "version: 2.0.0\nprovenance: {state: Future}",
            "version: 2.0.0\nprovenance: {state: Unrecorded}",
            "version: 2.0.0\nprovenance: {state: Unrecorded, origin: 'https://nokey.sh'}",
        ] {
            let record = format!("{yaml}{field}\n");
            assert!(
                serde_yaml::from_str::<IdentityEventV1>(&record).is_err(),
                "{field}"
            );
            assert!(
                serde_yaml::from_str::<IdentityEventV2>(&record).is_err(),
                "{field}"
            );
            assert!(
                IdentityEvent::parse_storage_bytes(&record.into_bytes().into()).is_err(),
                "{field}"
            );
        }
        let downgrade = Migration {
            from: IdentityEventV2::VERSION,
            to: IdentityEventV1::VERSION,
        };
        assert!(matches!(
            IdentityEventVersions::V1(legacy).migrate(downgrade),
            Err(MigrationError::SourceMismatch { .. })
        ));
        Ok(())
    }
}
