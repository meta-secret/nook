//! Published V1 events use a flat signed record. New writes always carry the
//! family tag, with the signed body and provenance in separate fields.

use super::{
    EventError, EventId, EventResult, IdentityEventBody, IdentityEventV1, IdentityEventV2,
    IdentityEventVersions,
};
use crate::{
    CanonicalEventBodyBytes, CreationRpIdV1, EventStorageBytes, IdentityProvenanceV1,
    IdentityProvenanceV2, IdentityProvenanceVersions,
};
use nook_app_common::VersionFamily;
use serde_json::Value;
use serde_yaml::{Mapping, Value as Yaml};

impl IdentityEventVersions {
    // Serde also accepts positional structs and ordinal variant tags. Require
    // the stored mapping form, leaving variant selection to the derived enum.
    fn tagged_data(fields: &Mapping) -> EventResult<&Mapping> {
        match (fields.get("version"), fields.get("data")) {
            (Some(Yaml::String(_)), Some(Yaml::Mapping(data))) => Ok(data),
            _ => Err(EventError::ParseStoredEvent(
                "expected a text version and a data mapping".to_owned(),
            )),
        }
    }

    fn read_storage(bytes: &EventStorageBytes) -> EventResult<Self> {
        // Every signed body field is required by the frozen derive. Count
        // fields as well to reject extras that flatten would silently drop.
        const BODY_FIELDS: usize = 7;
        let input = std::str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("identity event bytes are not UTF-8: {e}"))
        })?;
        let invalid = |error| EventError::ParseStoredEvent(format!("YAML parse failed: {error}"));
        let fields: Mapping = serde_yaml::from_str(input).map_err(invalid)?;
        if !fields.contains_key("version") && !fields.contains_key("data") {
            if fields.len() != BODY_FIELDS + 1 {
                return Err(EventError::ParseStoredEvent(
                    "invalid legacy identity event fields".to_owned(),
                ));
            }
            return serde_yaml::from_str::<IdentityEventV1>(input)
                .map(Self::V1)
                .map_err(invalid);
        }
        let data = Self::tagged_data(&fields)?;
        match serde_yaml::from_str::<Self>(input).map_err(invalid)? {
            Self::V1(_) => Err(EventError::ParseStoredEvent(
                "legacy identity events must be flat".to_owned(),
            )),
            Self::V2(current) => {
                match data.get("body") {
                    Some(Yaml::Mapping(body)) if body.len() == BODY_FIELDS => {}
                    _ => {
                        return Err(EventError::ParseStoredEvent(
                            "invalid signed body fields".to_owned(),
                        ));
                    }
                }
                current.provenance.require_evidence_shape(data)?;
                Ok(Self::V2(current))
            }
        }
    }
}

impl IdentityProvenanceVersions {
    // A derived unit variant can discard extra fields or accept explicit
    // null content. Inspect the decoded variant, never a second tag list.
    fn require_evidence_shape(&self, fields: &Mapping) -> EventResult<()> {
        let invalid = || EventError::ParseStoredEvent("invalid evidence state".to_owned());
        let Some(Yaml::Mapping(evidence)) = fields.get("provenance") else {
            return Err(invalid());
        };
        let data = IdentityEventVersions::tagged_data(evidence)?;
        let Some(Yaml::String(_)) = data.get("state") else {
            return Err(invalid());
        };
        let (observation, fields) = match (self, data.get("rp_id")) {
            (
                Self::V1(IdentityProvenanceV1::Unrecorded)
                | Self::V2(IdentityProvenanceV2::Unrecorded),
                None,
            ) if data.len() == 1 => return Ok(()),
            (
                Self::V1(IdentityProvenanceV1::Recorded { rp_id, .. }),
                Some(Yaml::Mapping(fields)),
            ) => (rp_id, fields),
            (
                Self::V2(IdentityProvenanceV2::Recorded { rp_id, .. }),
                Some(Yaml::Mapping(fields)),
            ) => (rp_id.signed(), IdentityEventVersions::tagged_data(fields)?),
            _ => return Err(invalid()),
        };
        match (fields.get("state"), observation) {
            (Some(Yaml::String(_)), CreationRpIdV1::Unrecorded) if fields.len() == 1 => Ok(()),
            (Some(Yaml::String(_)), CreationRpIdV1::Observed(_)) => Ok(()),
            _ => Err(invalid()),
        }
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
        let event = IdentityEventVersions::read_storage(bytes)?.curr();
        event.body.schema_version.require_supported()?;
        Ok(event)
    }

    pub fn serialize_storage_yaml(&self) -> EventResult<EventStorageBytes> {
        let mut yaml = serde_yaml::to_string(&IdentityEventVersions::V2(self.clone()))
            .map_err(|e| EventError::EventSerialize(e.to_string()))?;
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
        CreationOrigin, IdentityEvent, IdentityEventSigning, IdentityGenesisRequest, ObservedRpId,
        ProvenanceSigning, SigningIdentity,
    };
    use nook_app_common::{Migration, MigrationError, Versioned};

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

    #[test]
    fn data_first_mappings_restore_both_signatures() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let (signer, _) = SigningIdentity::generate()?;
        let bare = fixture.genesis_for(&signer)?;
        let signed = bare.clone().with_provenance(ProvenanceSigning {
            origin: CreationOrigin::try_from("https://app.nokey.sh".to_owned())?,
            rp_id: CreationRpIdV1::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
            recipients: vec![],
            signer: &signer,
        })?;
        let written = signed.serialize_storage_yaml()?;
        let mut record: Yaml = serde_yaml::from_slice(written.as_ref())?;
        for path in [
            &[][..],
            &["data", "provenance"][..],
            &["data", "provenance", "data", "rp_id"][..],
        ] {
            let mut field = &mut record;
            for key in path {
                field = &mut field[*key];
            }
            let Some(fields) = field.as_mapping_mut() else {
                anyhow::bail!("expected a tagged mapping");
            };
            let Some(version) = fields.remove("version") else {
                anyhow::bail!("missing version");
            };
            fields.insert(Yaml::from("version"), version);
        }
        let reversed = serde_yaml::to_string(&record)?.into_bytes().into();
        assert_ne!(written, reversed);
        let restored = IdentityEvent::parse_storage_bytes(&reversed)?;
        assert_eq!(restored, signed);
        assert_eq!(
            restored.validate_envelope(&fixture.identity_id)?,
            bare.id()?
        );
        assert_eq!(restored.serialize_storage_yaml()?, written);
        Ok(())
    }

    #[test]
    fn signed_v1_migrates_without_rewriting_the_signed_body() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let legacy = fixture.signed_v1()?;
        let bytes: EventStorageBytes = serde_yaml::to_string(&legacy)?.into_bytes().into();
        let decoded = IdentityEventVersions::read_storage(&bytes)?;
        assert_eq!(decoded.version(), IdentityEventV1::VERSION);
        assert_eq!(
            serde_yaml::from_slice::<IdentityEventV1>(bytes.as_ref())?,
            legacy
        );
        assert!(serde_yaml::from_slice::<IdentityEventV2>(bytes.as_ref()).is_err());
        let current = IdentityEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(IdentityEventVersions::V1(legacy.clone()).curr(), current);
        assert_eq!(current.provenance()?, &IdentityProvenanceV2::Unrecorded);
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
        let decoded = IdentityEventVersions::read_storage(&written)?;
        assert_eq!(decoded.version(), IdentityEventV2::VERSION);
        assert_eq!(IdentityEvent::parse_storage_bytes(&written)?, current);
        assert_eq!(
            serde_yaml::from_slice::<IdentityEventVersions>(written.as_ref())?.curr(),
            current
        );
        assert!(serde_yaml::from_slice::<IdentityEventV1>(written.as_ref()).is_err());
        Ok(())
    }

    #[test]
    fn only_tagged_current_events_with_explicit_evidence_are_accepted() -> anyhow::Result<()> {
        let legacy = Fixture::new()?.signed_v1()?;
        let tagged_legacy = IdentityEventVersions::V1(legacy);
        let bytes = serde_yaml::to_string(&tagged_legacy)?.into_bytes().into();
        assert!(IdentityEvent::parse_storage_bytes(&bytes).is_err());
        let current = tagged_legacy.curr();
        let named = serde_json::to_string(&current)?;
        let record = serde_json::to_string(&IdentityEventVersions::V2(current.clone()))?;
        let evidence = serde_json::to_string(&current.provenance)?;
        assert_eq!(
            evidence,
            r#"{"version":"V2","data":{"state":"Unrecorded"}}"#
        );
        for invalid in [
            named.clone(),
            format!(r#"["V2",{named}]"#),
            format!(r#"[2,{named}]"#),
            format!(r#"{{"data":{named}}}"#),
            format!(r#"{{"version":1,"data":{named}}}"#),
            format!(r#"{{"version":"2.0.0","data":{named}}}"#),
            format!(r#"{{"version":"V3","data":{named}}}"#),
            format!(r#"{{"version":"V2","data":{named},"extra":0}}"#),
            format!(r#"{{"version":"V2","data":{named},"data":{named}}}"#),
            record.replace(&format!(r#","provenance":{evidence}"#), ""),
            record.replace(&evidence, "null"),
            record.replace(&evidence, r#"[1,{"state":"Unrecorded"}]"#),
            record.replace(&evidence, r#"["V2",{"state":"Unrecorded"}]"#),
            record.replace(&evidence, r#"{"state":"Unrecorded"}"#),
            record.replace(
                &evidence,
                r#"{"version":"V2","data":{"state":"Unrecorded","extra":0}}"#,
            ),
            record.replace(r#""schema_version":1"#, r#""schema_version":2"#),
            record.replace(r#""schema_version":1"#, r#""schema_version":1,"extra":0"#),
        ] {
            assert_ne!(invalid, record);
            assert!(IdentityEvent::parse_storage_bytes(&invalid.into_bytes().into()).is_err());
        }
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
            "version: 2",
            "version: V2",
            "version: 2.0.0",
            "data: {}",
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
