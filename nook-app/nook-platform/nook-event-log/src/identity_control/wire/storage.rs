//! Both revisions use signed schema 1. Only an absent provenance field denotes
//! the first revision. A present field must decode, including on legacy copies.

use super::{
    Ed25519Signature, EventError, EventResult, EventStorageBytes, IdentityEvent, IdentityEventBody,
    IdentityEventV1, IdentityEventV2, IdentityEventVersions, IdentityProvenanceV1,
};
use nook_app_common::VersionFamily;
use serde::Deserialize;
use std::str;

#[derive(Default, Deserialize)]
#[serde(from = "IdentityProvenanceV1")]
enum ProvenanceField {
    #[default]
    Missing,
    Present(IdentityProvenanceV1),
}

impl From<IdentityProvenanceV1> for ProvenanceField {
    fn from(provenance: IdentityProvenanceV1) -> Self {
        Self::Present(provenance)
    }
}

#[derive(Deserialize)]
struct StoredIdentityEvent {
    #[serde(flatten)]
    body: IdentityEventBody,
    signature: Ed25519Signature,
    #[serde(default)]
    provenance: ProvenanceField,
}

impl StoredIdentityEvent {
    fn into_revision(self) -> EventResult<IdentityEventVersions> {
        let Self {
            body,
            signature,
            provenance,
        } = self;
        body.schema_version.require_supported()?;
        Ok(match provenance {
            ProvenanceField::Missing => {
                IdentityEventVersions::V1(IdentityEventV1 { body, signature })
            }
            // An internally tagged unit variant can discard unknown fields.
            // Unrecorded is represented only by absence on the storage wire.
            ProvenanceField::Present(IdentityProvenanceV1::Unrecorded) => {
                return Err(EventError::ParseStoredEvent(
                    "present provenance requires recorded evidence".to_owned(),
                ));
            }
            ProvenanceField::Present(provenance @ IdentityProvenanceV1::Recorded { .. }) => {
                IdentityEventVersions::V2(IdentityEventV2 {
                    body,
                    signature,
                    provenance,
                })
            }
        })
    }
}

impl IdentityEvent {
    pub fn parse_storage_bytes(bytes: &EventStorageBytes) -> EventResult<Self> {
        let text = str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("identity event bytes are not UTF-8: {e}"))
        })?;
        let stored = serde_yaml::from_str::<StoredIdentityEvent>(text)
            .map_err(|e| EventError::ParseStoredEvent(format!("YAML parse failed: {e}")))?;
        stored
            .into_revision()?
            .into_current()
            .map_err(|error| EventError::ParseStoredEvent(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_control::test_fixtures::Fixture;
    use nook_app_common::{Migration, MigrationError, ObjectVersion};

    impl Fixture {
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
    fn signed_v1_migrates_through_the_reader_without_rewriting_the_event() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let legacy = fixture.signed_v1()?;
        let bytes: EventStorageBytes = serde_yaml::to_string(&legacy)?.into_bytes().into();
        let decoded: StoredIdentityEvent = serde_yaml::from_slice(bytes.as_ref())?;
        assert_eq!(decoded.into_revision()?.version(), ObjectVersion::V1_0_0);
        let current = IdentityEvent::parse_storage_bytes(&bytes)?;
        assert_eq!(current.provenance, IdentityProvenanceV1::Unrecorded);
        assert_eq!(current.body, legacy.body);
        assert_eq!(current.signature, legacy.signature);
        assert_eq!(
            current.validate_envelope(&fixture.identity_id)?,
            legacy.body.event_id()?
        );
        assert_eq!(current.serialize_storage_yaml()?, bytes);
        let target = IdentityEventVersions::V1(legacy).migrate(Migration {
            from: ObjectVersion::V1_0_0,
            to: ObjectVersion::V2_0_0,
        })?;
        assert_eq!(target.version(), ObjectVersion::V2_0_0);
        assert_eq!(target.into_payload()?, current);
        Ok(())
    }

    #[test]
    fn a_present_field_requires_v2_and_cannot_fall_back_to_v1() -> anyhow::Result<()> {
        let legacy = Fixture::new()?.signed_v1()?;
        let yaml = serde_yaml::to_string(&legacy)?;
        for malformed in [
            "null",
            "{}",
            "{state: Recorded}",
            "{state: Future}",
            "{state: Unrecorded}",
            "{state: Unrecorded, origin: 'https://nokey.sh'}",
            "[]",
        ] {
            let bytes = format!("{yaml}provenance: {malformed}\n")
                .into_bytes()
                .into();
            assert!(IdentityEvent::parse_storage_bytes(&bytes).is_err());
        }
        let downgrade = Migration {
            from: ObjectVersion::V2_0_0,
            to: ObjectVersion::V1_0_0,
        };
        assert!(matches!(
            IdentityEventVersions::V1(legacy).migrate(downgrade),
            Err(MigrationError::SourceMismatch { .. })
        ));
        Ok(())
    }
}
