//! Tagged keyring events keep signed bodies and provenance in separate fields.

use super::{
    EventError, EventId, EventResult, KeyringEventBody, KeyringEventV2, KeyringEventVersions,
};
use crate::{
    CanonicalEventBodyBytes, CreationRpIdV1, EventStorageBytes, KeyringProvenanceV2,
    KeyringProvenanceVersions,
};
use nook_app_common::VersionFamily;
use nook_auth2::KeyringId;
use serde_json::Value;
use serde_yaml::{Mapping, Value as Yaml};
use std::str;

impl KeyringEventVersions {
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
        let input = str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("keyring event bytes are not UTF-8: {e}"))
        })?;
        let fields: Mapping =
            serde_yaml::from_str(input).map_err(|error| EventError::invalid_event_yaml(&error))?;
        let data = Self::tagged_data(&fields)?;
        if !matches!(data.get("body"), Some(Yaml::Mapping(_))) {
            return Err(EventError::ParseStoredEvent(
                "expected a signed body mapping".to_owned(),
            ));
        }
        let Self::V2(current) = serde_yaml::from_str::<Self>(input)
            .map_err(|error| EventError::invalid_event_yaml(&error))?;
        current.provenance.require_evidence_shape(data)?;
        Ok(Self::V2(current))
    }
}

impl KeyringProvenanceVersions {
    // A derived unit variant can discard extra fields or accept explicit
    // null content. Inspect the decoded variant, never a second tag list.
    fn require_evidence_shape(&self, fields: &Mapping) -> EventResult<()> {
        let invalid = || EventError::ParseStoredEvent("invalid evidence state".to_owned());
        let Some(Yaml::Mapping(evidence)) = fields.get("provenance") else {
            return Err(invalid());
        };
        let data = KeyringEventVersions::tagged_data(evidence)?;
        let Some(Yaml::String(_)) = data.get("state") else {
            return Err(invalid());
        };
        let (observation, fields) = match (self, data.get("rp_id")) {
            (Self::V2(KeyringProvenanceV2::Unrecorded), None) if data.len() == 1 => return Ok(()),
            (
                Self::V2(KeyringProvenanceV2::Recorded { rp_id, .. }),
                Some(Yaml::Mapping(fields)),
            ) => (rp_id.signed(), KeyringEventVersions::tagged_data(fields)?),
            _ => return Err(invalid()),
        };
        match (fields.get("state"), observation) {
            (Some(Yaml::String(_)), CreationRpIdV1::Unrecorded) if fields.len() == 1 => Ok(()),
            (Some(Yaml::String(_)), CreationRpIdV1::Observed(_)) => Ok(()),
            _ => Err(invalid()),
        }
    }
}

impl KeyringEventBody {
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

/// A current record must retain its original storage bytes.
pub enum KeyringEventMigration {
    Current,
    Migrated(Box<KeyringEventV2>),
}

impl KeyringEventV2 {
    /// Explicit local upgrade only. Ordinary readers still require the tagged
    /// envelope. Graph authorization and storage-key checks belong to the caller.
    pub fn migrate_storage_bytes(
        bytes: &EventStorageBytes,
        expected: &KeyringId,
    ) -> EventResult<KeyringEventMigration> {
        let mut fields: Mapping = serde_yaml::from_slice(bytes.as_ref())
            .map_err(|error| EventError::invalid_event_yaml(&error))?;
        match (fields.get("version"), fields.get("schema_version")) {
            (Some(_), None) => {
                Self::parse_storage_bytes(bytes)?.validate_envelope(expected)?;
                Ok(KeyringEventMigration::Current)
            }
            (None, Some(_)) => {
                // v3.6.0 flattened the signed schema-1 body beside the signature.
                // The frozen body codec rejects any remaining envelope fields.
                let signature = fields.remove("signature").ok_or_else(|| {
                    EventError::ParseStoredEvent("missing keyring signature".to_owned())
                })?;
                let event = Self {
                    body: serde_yaml::from_value(Yaml::Mapping(fields))
                        .map_err(|error| EventError::invalid_event_yaml(&error))?,
                    signature: serde_yaml::from_value(signature)
                        .map_err(|error| EventError::invalid_event_yaml(&error))?,
                    provenance: KeyringProvenanceVersions::unrecorded(),
                };
                event.validate_envelope(expected)?;
                Ok(KeyringEventMigration::Migrated(Box::new(event)))
            }
            (None, None) | (Some(_), Some(_)) => Err(EventError::ParseStoredEvent(
                "expected a single keyring event revision".to_owned(),
            )),
        }
    }

    pub fn parse_storage_bytes(bytes: &EventStorageBytes) -> EventResult<Self> {
        let event = KeyringEventVersions::read_storage(bytes)?.curr();
        event.body.schema_version.require_supported()?;
        Ok(event)
    }

    pub fn serialize_storage_yaml(&self) -> EventResult<EventStorageBytes> {
        let mut yaml = serde_yaml::to_string(&KeyringEventVersions::V2(self.clone()))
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
    use crate::keyring_control::test_fixtures::Fixture;
    use crate::{
        CreationOrigin, KeyringEvent, KeyringEventSigning, KeyringGenesisRequest, ObservedRpId,
        ProvenanceSigning, SigningIdentity,
    };
    use nook_app_common::Versioned;
    use nook_auth2::IsoTimestamp;

    impl Fixture {
        fn genesis_for(&self, signer: &SigningIdentity) -> EventResult<KeyringEvent> {
            let mut founder = self.founder.keys("Laptop");
            founder.signing_public_key = signer.public_key();
            KeyringEvent::genesis(KeyringGenesisRequest {
                keyring_id: &self.keyring_id,
                founder,
                signing: KeyringEventSigning {
                    signing_key: signer.signing_key(),
                    created_at: &self.at,
                },
            })
        }

        fn signed_genesis(&self) -> anyhow::Result<KeyringEvent> {
            self.log
                .genesis_id()
                .and_then(|id| self.log.event(id))
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("fixture has no genesis"))
        }
    }

    #[test]
    fn data_first_mappings_restore_both_signatures() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let (signer, _) = SigningIdentity::generate()?;
        let bare = fixture.genesis_for(&signer)?;
        let with_evidence = bare.clone().with_provenance(ProvenanceSigning {
            origin: CreationOrigin::try_from("https://app.nokey.sh".to_owned())?,
            rp_id: CreationRpIdV1::Observed(ObservedRpId::try_from("nokey.sh".to_owned())?),
            recipients: vec![],
            signer: &signer,
        })?;
        let written = with_evidence.serialize_storage_yaml()?;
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
        assert!(matches!(
            KeyringEvent::migrate_storage_bytes(&reversed, &fixture.keyring_id)?,
            KeyringEventMigration::Current
        ));
        let restored = KeyringEvent::parse_storage_bytes(&reversed)?;
        assert_eq!(restored, with_evidence);
        assert_eq!(restored.validate_envelope(&fixture.keyring_id)?, bare.id()?);
        assert_eq!(restored.serialize_storage_yaml()?, written);
        Ok(())
    }

    #[test]
    fn current_envelope_preserves_signed_bytes_and_rejects_flat_events() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let signed = fixture.signed_genesis()?;
        let bytes = signed.serialize_storage_yaml()?;
        let decoded = KeyringEventVersions::read_storage(&bytes)?;
        assert_eq!(decoded.version(), KeyringEventV2::VERSION);
        let current = KeyringEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(current.provenance(), &KeyringProvenanceV2::Unrecorded);
        assert_eq!(
            current.body.to_canonical_bytes()?,
            signed.body.to_canonical_bytes()?
        );
        assert_eq!(current.signature, signed.signature);
        assert_eq!(
            current.validate_envelope(&fixture.keyring_id)?,
            signed.id()?
        );
        assert_eq!(current.serialize_storage_yaml()?, bytes);
        let mut flat = serde_yaml::to_value(&signed.body)?;
        let Some(fields) = flat.as_mapping_mut() else {
            anyhow::bail!("expected an event body mapping");
        };
        fields.insert(
            Yaml::from("signature"),
            serde_yaml::to_value(&signed.signature)?,
        );
        let flat = serde_yaml::to_string(&flat)?.into_bytes().into();
        assert!(KeyringEvent::parse_storage_bytes(&flat).is_err());

        let KeyringEventMigration::Migrated(migrated) =
            KeyringEvent::migrate_storage_bytes(&flat, &fixture.keyring_id)?
        else {
            anyhow::bail!("a flat v3.6.0 event must be migrated");
        };
        assert_eq!(migrated.serialize_storage_yaml()?, bytes);
        assert_eq!(migrated.id()?, signed.id()?);
        assert!(matches!(
            KeyringEvent::migrate_storage_bytes(&bytes, &fixture.keyring_id)?,
            KeyringEventMigration::Current
        ));
        assert!(KeyringEvent::migrate_storage_bytes(&flat, &KeyringId::generate()?).is_err());
        Ok(())
    }

    // Independently signed fixture in the flat v3.6.0 wire format.
    #[test]
    fn flat_identity_event_retains_the_original_signed_id() -> anyhow::Result<()> {
        let bytes = include_bytes!("../../../tests/fixtures/v3.6.0/identity-event.yaml")
            .to_vec()
            .into();
        let keyring = KeyringId::parse("idn_abcdefghijk")?;
        let KeyringEventMigration::Migrated(event) =
            KeyringEvent::migrate_storage_bytes(&bytes, &keyring)?
        else {
            anyhow::bail!("expected a historical event");
        };
        let restored = KeyringEvent::parse_storage_bytes(&event.serialize_storage_yaml()?)?;
        assert_eq!(restored.provenance(), &KeyringProvenanceV2::Unrecorded);
        assert_eq!(
            restored.validate_envelope(&keyring)?,
            EventId::parse("sha256u:gz8dmegGa32h7CHt_iNCXfr5-eYB52gmnACQMZIK6u0")?
        );
        Ok(())
    }

    #[test]
    fn migration_rejects_tampering_and_ambiguous_envelopes() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let mut signed = fixture.signed_genesis()?;
        let mut fields = serde_yaml::to_value(&signed.body)?;
        let Some(flat) = fields.as_mapping_mut() else {
            anyhow::bail!("expected a signed body");
        };
        flat.insert(
            Yaml::from("signature"),
            serde_yaml::to_value(&signed.signature)?,
        );
        flat.insert(Yaml::from("version"), Yaml::from("V2"));
        let mixed = serde_yaml::to_string(flat)?.into_bytes().into();
        assert!(KeyringEvent::migrate_storage_bytes(&mixed, &fixture.keyring_id).is_err());
        assert!(flat.remove("version").is_some());
        flat.insert(
            Yaml::from("provenance"),
            serde_yaml::to_value(&signed.provenance)?,
        );
        let mixed = serde_yaml::to_string(flat)?.into_bytes().into();
        assert!(KeyringEvent::migrate_storage_bytes(&mixed, &fixture.keyring_id).is_err());
        assert!(flat.remove("provenance").is_some());
        signed.body.created_at = IsoTimestamp::from_trusted("2026-11-10T00:00:00Z".to_owned());
        flat.insert(
            Yaml::from("created_at"),
            serde_yaml::to_value(&signed.body.created_at)?,
        );
        let altered = serde_yaml::to_string(flat)?.into_bytes().into();
        for bytes in [altered, signed.serialize_storage_yaml()?] {
            assert!(KeyringEvent::migrate_storage_bytes(&bytes, &fixture.keyring_id).is_err());
        }
        Ok(())
    }

    #[test]
    fn only_tagged_current_events_with_explicit_evidence_are_accepted() -> anyhow::Result<()> {
        let current = Fixture::new()?.signed_genesis()?;
        let named = serde_json::to_string(&current)?;
        let record = serde_json::to_string(&KeyringEventVersions::V2(current.clone()))?;
        let evidence = serde_json::to_string(&current.provenance)?;
        assert_eq!(
            evidence,
            r#"{"version":"V2","data":{"state":"Unrecorded"}}"#
        );
        for invalid in [
            named.clone(),
            format!(r#"["V2",{named}]"#),
            format!("[2,{named}]"),
            format!(r#"{{"data":{named}}}"#),
            format!(r#"{{"version":1,"data":{named}}}"#),
            format!(r#"{{"version":"2.0.0","data":{named}}}"#),
            format!(r#"{{"version":"V1","data":{named}}}"#),
            format!(r#"{{"version":"V3","data":{named}}}"#),
            format!(r#"{{"version":"V2","data":{named},"extra":0}}"#),
            format!(r#"{{"version":"V2","data":{named},"data":{named}}}"#),
            record.replace(&format!(r#","provenance":{evidence}"#), ""),
            record.replace(&evidence, "null"),
            record.replace(
                &evidence,
                r#"{"version":"V1","data":{"state":"Unrecorded"}}"#,
            ),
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
            assert!(KeyringEvent::parse_storage_bytes(&invalid.into_bytes().into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn positional_data_cannot_substitute_for_an_envelope() -> anyhow::Result<()> {
        let signed = Fixture::new()?.signed_genesis()?;
        let body = signed.body;
        let positional = (
            KeyringEventV2::VERSION,
            body.schema_version,
            body.keyring_id,
            body.actor_id,
            body.actor_signing_public_key,
            body.parents,
            body.created_at,
            body.operations,
            signed.signature,
        );
        let yaml = serde_yaml::to_string(&positional)?.into_bytes().into();
        assert!(KeyringEvent::parse_storage_bytes(&yaml).is_err());
        Ok(())
    }

    #[test]
    fn malformed_and_unsupported_envelopes_have_no_fallback() -> anyhow::Result<()> {
        let signed = Fixture::new()?.signed_genesis()?;
        let yaml = serde_yaml::to_string(&KeyringEventVersions::V2(signed))?;
        for field in [
            "version: V2",
            "version: 2",
            "version: null",
            "data: {}",
            "extra: true",
        ] {
            let record = format!("{yaml}{field}\n");
            assert!(
                KeyringEvent::parse_storage_bytes(&record.into_bytes().into()).is_err(),
                "{field}"
            );
        }
        Ok(())
    }
}
