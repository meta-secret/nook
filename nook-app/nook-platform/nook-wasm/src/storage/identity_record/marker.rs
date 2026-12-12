//! Require objects for both the marker and its internally tagged state.
//! The typed readers run afterward and own the exact fields and valid states.
use serde::de::{IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use serde_json::Deserializer as JsonDeserializer;
use std::fmt;

pub(super) enum PendingMarker {
    Genesis,
    Reconciliation,
}

impl PendingMarker {
    pub(super) fn check_objects(self, raw: &str) -> serde_json::Result<()> {
        let mut decoder = JsonDeserializer::from_str(raw);
        decoder.deserialize_map(self)?;
        decoder.end()
    }
}

#[derive(Deserialize)]
struct GenesisFields {
    #[serde(rename = "eventState")]
    _event_state: StateObject,
}

#[derive(Deserialize)]
struct ReconciliationFields {
    #[serde(rename = "progress")]
    _progress: StateObject,
}

impl<'de> Visitor<'de> for PendingMarker {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an identity transaction marker object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        let fields = MapAccessDeserializer::new(map);
        match self {
            Self::Genesis => GenesisFields::deserialize(fields).map(|_| ()),
            Self::Reconciliation => ReconciliationFields::deserialize(fields).map(|_| ()),
        }
    }
}

struct StateObject;

impl<'de> Deserialize<'de> for StateObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Self)
    }
}

impl<'de> Visitor<'de> for StateObject {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an identity transaction state object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        // Skip signed events and sealed envelopes without copying them.
        IgnoredAny::deserialize(MapAccessDeserializer::new(map))?;
        Ok(self)
    }
}
