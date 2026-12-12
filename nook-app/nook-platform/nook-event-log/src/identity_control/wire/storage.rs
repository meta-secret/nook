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
        if !body.schema_version.is_supported() {
            return Err(EventError::UnsupportedIdentitySchemaVersion {
                version: body.schema_version,
            });
        }
        Ok(match provenance {
            ProvenanceField::Missing => {
                IdentityEventVersions::V1(IdentityEventV1 { body, signature })
            }
            ProvenanceField::Present(provenance) => IdentityEventVersions::V2(IdentityEventV2 {
                body,
                signature,
                provenance,
            }),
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
