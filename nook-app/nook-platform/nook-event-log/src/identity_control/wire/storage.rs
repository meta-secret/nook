//! The envelope revision is outside the signed body. Only the original V1
//! envelope omits it. A missing hint conveys no information about the revision.

use super::{
    AuthKeyId, DeviceSigningPublicKeyV1, Ed25519Signature, EventError, EventId, EventResult,
    EventStorageBytes, IdentityControlOperationV1, IdentityEventBody, IdentityEventSchemaVersion,
    IdentityEventV1, IdentityEventV2, IdentityEventVersions, IdentityId, IdentityProvenanceV1,
    IsoTimestamp,
};
use nook_app_common::{Revisioned, Version, VersionFamily};
use serde::{Deserialize, Serialize};
use std::str;

/// There is no caller-supplied version to pair with a V2 payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(into = "Version")]
pub(super) struct IdentityEnvelopeVersion;

impl From<IdentityEnvelopeVersion> for Version {
    fn from(_: IdentityEnvelopeVersion) -> Self {
        IdentityEventV2::VERSION
    }
}

#[derive(Default, Deserialize)]
#[serde(try_from = "Version")]
enum EnvelopeRevision {
    #[default]
    Legacy,
    V2,
}

impl TryFrom<Version> for EnvelopeRevision {
    type Error = EventError;

    fn try_from(version: Version) -> EventResult<Self> {
        if version == IdentityEventV2::VERSION {
            Ok(Self::V2)
        } else {
            Err(EventError::ParseStoredEvent(format!(
                "unsupported identity envelope version {version}"
            )))
        }
    }
}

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

/// Spell out the flattened body for strict reads. Serde's flatten option
/// cannot be combined with deny_unknown_fields. Defaults apply to absent
/// keys only, so explicit nulls and duplicate keys are rejected.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredIdentityEvent {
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

impl StoredIdentityEvent {
    fn into_revision(self) -> EventResult<IdentityEventVersions> {
        match self.version {
            EnvelopeRevision::Legacy => {
                IdentityEventV1::try_from(self).map(IdentityEventVersions::V1)
            }
            EnvelopeRevision::V2 => IdentityEventV2::try_from(self).map(IdentityEventVersions::V2),
        }
    }

    fn body_and_signature(self) -> EventResult<(IdentityEventBody, Ed25519Signature)> {
        self.schema_version.require_supported()?;
        Ok((
            IdentityEventBody {
                schema_version: self.schema_version,
                identity_id: self.identity_id,
                actor_id: self.actor_id,
                actor_signing_public_key: self.actor_signing_public_key,
                parents: self.parents,
                created_at: self.created_at,
                operations: self.operations,
            },
            self.signature,
        ))
    }
}

impl TryFrom<StoredIdentityEvent> for IdentityEventV1 {
    type Error = EventError;

    fn try_from(stored: StoredIdentityEvent) -> EventResult<Self> {
        if !matches!(stored.version, EnvelopeRevision::Legacy)
            || !matches!(stored.provenance, ProvenanceField::Missing)
        {
            return Err(EventError::ParseStoredEvent(
                "legacy identity events cannot contain a version or provenance".to_owned(),
            ));
        }
        let (body, signature) = stored.body_and_signature()?;
        Ok(Self { body, signature })
    }
}

impl TryFrom<StoredIdentityEvent> for IdentityEventV2 {
    type Error = EventError;

    fn try_from(mut stored: StoredIdentityEvent) -> EventResult<Self> {
        if !matches!(stored.version, EnvelopeRevision::V2) {
            return Err(EventError::ParseStoredEvent(
                "missing identity envelope version".to_owned(),
            ));
        }
        let provenance = match std::mem::take(&mut stored.provenance) {
            ProvenanceField::Missing => IdentityProvenanceV1::Unrecorded,
            ProvenanceField::Present(value @ IdentityProvenanceV1::Recorded { .. }) => value,
            ProvenanceField::Present(IdentityProvenanceV1::Unrecorded) => {
                return Err(EventError::ParseStoredEvent(
                    "present provenance requires recorded evidence".to_owned(),
                ));
            }
        };
        let (body, signature) = stored.body_and_signature()?;
        Ok(Self {
            version: IdentityEnvelopeVersion,
            body,
            signature,
            provenance,
        })
    }
}

impl IdentityEventV2 {
    pub fn parse_storage_bytes(bytes: &EventStorageBytes) -> EventResult<Self> {
        let text = str::from_utf8(bytes.as_ref()).map_err(|e| {
            EventError::ParseStoredEvent(format!("identity event bytes are not UTF-8: {e}"))
        })?;
        let stored = serde_yaml::from_str::<StoredIdentityEvent>(text)
            .map_err(|e| EventError::ParseStoredEvent(format!("YAML parse failed: {e}")))?;
        stored
            .into_revision()?
            .curr()
            .map_err(|error| EventError::ParseStoredEvent(error.to_string()))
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
    use crate::IdentityEvent;
    use crate::identity_control::test_fixtures::Fixture;
    use nook_app_common::{Migration, MigrationError};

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
        assert_eq!(current.provenance, IdentityProvenanceV1::Unrecorded);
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
        assert_eq!(target.into_payload()?, current);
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
    fn malformed_and_unsupported_envelopes_have_no_fallback() -> anyhow::Result<()> {
        let legacy = Fixture::new()?.signed_v1()?;
        let yaml = serde_yaml::to_string(&legacy)?;
        for field in [
            "version: null",
            "version: []",
            "version: {}",
            "version: 2",
            "version: 1.0.0",
            "version: 2.0.0-beta",
            "version: 2.0.0+future",
            "version: 2.1.0",
            "version: 3.0.0",
            "version: 2.0.0\nversion: 2.0.0",
            "extra: true",
            "version: 2.0.0\nextra: true",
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
