//! Serde's internally tagged enum reader also accepts positional sequences.
//! Require a mapping before asking Serde to read the state and signed fields.

use super::{
    CreationOrigin, CreationRpIdV1, CreationRpIdVersions, Ed25519Signature, IdentityProvenanceV1,
    IdentityProvenanceV2, MemberSealedPlatform, Nested,
};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use std::{fmt, marker::PhantomData};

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

struct EvidenceMap<Rp>(PhantomData<Rp>);

impl<'de, Rp: Deserialize<'de>> Visitor<'de> for EvidenceMap<Rp> {
    type Value = Evidence<Rp>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an identity provenance mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Evidence::deserialize(MapAccessDeserializer::new(map))
    }
}

impl<'de> Deserialize<'de> for IdentityProvenanceV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let evidence = deserializer.deserialize_map(EvidenceMap::<CreationRpIdV1>(PhantomData))?;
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

impl<'de> Deserialize<'de> for IdentityProvenanceV2 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let evidence = deserializer
            .deserialize_map(EvidenceMap::<Nested<CreationRpIdVersions>>(PhantomData))?;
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
