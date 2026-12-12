//! Serde's internally tagged enum reader also accepts positional sequences.
//! Require a mapping before asking Serde to read the state and signed fields.

use super::{
    CreationOrigin, CreationRpIdV1, CreationRpIdVersions, Ed25519Signature, IdentityProvenanceV1,
    IdentityProvenanceV2, MemberSealedPlatform, Nested,
};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use std::fmt;

#[derive(Deserialize)]
#[serde(tag = "state", deny_unknown_fields)]
enum Evidence<Rp> {
    Unrecorded {},
    Recorded(Recorded<Rp>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recorded<Rp> {
    origin: CreationOrigin,
    rp_id: Rp,
    recipients: Vec<MemberSealedPlatform>,
    signature: Ed25519Signature,
}

struct EvidenceV1Map;

impl<'de> Visitor<'de> for EvidenceV1Map {
    type Value = Evidence<CreationRpIdV1>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a V1 identity provenance mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Evidence::deserialize(MapAccessDeserializer::new(map))
    }
}

impl<'de> Deserialize<'de> for IdentityProvenanceV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let evidence = deserializer.deserialize_map(EvidenceV1Map)?;
        Ok(match evidence {
            Evidence::Unrecorded {} => Self::Unrecorded,
            Evidence::Recorded(fields) => Self::Recorded {
                origin: fields.origin,
                rp_id: fields.rp_id,
                recipients: fields.recipients,
                signature: fields.signature,
            },
        })
    }
}

struct EvidenceV2Map;

impl<'de> Visitor<'de> for EvidenceV2Map {
    type Value = Evidence<Nested<CreationRpIdVersions>>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a V2 identity provenance mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Evidence::deserialize(MapAccessDeserializer::new(map))
    }
}

impl<'de> Deserialize<'de> for IdentityProvenanceV2 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let evidence = deserializer.deserialize_map(EvidenceV2Map)?;
        Ok(match evidence {
            Evidence::Unrecorded {} => Self::Unrecorded,
            Evidence::Recorded(fields) => Self::Recorded {
                origin: fields.origin,
                rp_id: fields.rp_id,
                recipients: fields.recipients,
                signature: fields.signature,
            },
        })
    }
}
