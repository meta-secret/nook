//! Nested objects use the family's Serde variant names. Only the legacy reader
//! translates a positive integer into a name, without inspecting the payload.

use super::{Current, ObjectVersion, VersionFamily};
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{
    DeserializeSeed, Error, IgnoredAny, IntoDeserializer, MapAccess, SeqAccess, Visitor,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// Serializes directly as the family's tagged `{ "version": "Vn", "data": ... }` object.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Nested<F: VersionFamily>(F);

impl<F: VersionFamily> Nested<F> {
    #[must_use]
    pub fn new(family: F) -> Self {
        Self::from(family)
    }

    /// Resolve this child and its descendants to their current payloads.
    #[must_use]
    pub fn curr(self) -> Current<F> {
        let Self(family) = self;
        family.curr()
    }
}

impl<F: VersionFamily> AsRef<F> for Nested<F> {
    fn as_ref(&self) -> &F {
        let Self(family) = self;
        family
    }
}

impl<F: VersionFamily> From<F> for Nested<F> {
    fn from(family: F) -> Self {
        Self(family)
    }
}

impl<'de, F: VersionFamily + Deserialize<'de>> Deserialize<'de> for Nested<F> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NestedVisitor(Self::new))
    }
}

struct NestedVisitor<F: VersionFamily>(fn(F) -> Nested<F>);

impl<'de, F: VersionFamily + Deserialize<'de>> Visitor<'de> for NestedVisitor<F> {
    type Value = Nested<F>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a named version and data object or a legacy integer pair")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        let Self(wrap) = self;
        let named = NamedObject {
            map,
            next: Field::Data,
            data: Data::Missing,
        };
        F::deserialize(MapAccessDeserializer::new(named)).map(wrap)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut pair: A) -> Result<Self::Value, A::Error> {
        let version = pair
            .next_element::<ObjectVersion>()?
            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
        let legacy = LegacyPair {
            pair: &mut pair,
            next: LegacyElement::Version(version),
        };
        let family = F::deserialize(SeqAccessDeserializer::new(legacy))?;
        match pair.next_element::<IgnoredAny>()? {
            Some(_) => Err(A::Error::invalid_length(3, &self)),
            None => {
                let Self(wrap) = self;
                Ok(wrap(family))
            }
        }
    }
}

// Serde's adjacent enum decoder also accepts numeric variant indexes and
// externally tagged maps. Only string names are valid in the version field.
struct NamedObject<A> {
    map: A,
    next: Field,
    data: Data,
}

enum Field {
    Version,
    Data,
}

enum Data {
    Missing,
    Present,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for NamedObject<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some(key) = self.map.next_key::<String>()? else {
            // Even a nullable payload requires an explicit data field.
            return match self.data {
                Data::Missing => Err(A::Error::missing_field("data")),
                Data::Present => Ok(None),
            };
        };
        self.next = match key.as_str() {
            "version" => Field::Version,
            "data" => Field::Data,
            other => return Err(A::Error::unknown_field(other, &["version", "data"])),
        };
        seed.deserialize(key.into_deserializer()).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        match self.next {
            Field::Version => {
                let name = self.map.next_value::<String>()?;
                seed.deserialize(name.into_deserializer())
            }
            Field::Data => {
                self.data = Data::Present;
                self.map.next_value_seed(seed)
            }
        }
    }
}

// Feed the generated adjacent enum decoder its name first, then pass the
// original sequence directly to its selected concrete payload decoder.
struct LegacyPair<A> {
    pair: A,
    next: LegacyElement,
}

enum LegacyElement {
    Version(ObjectVersion),
    Payload,
}

impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for LegacyPair<A> {
    type Error = A::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        match self.next {
            LegacyElement::Version(version) => {
                self.next = LegacyElement::Payload;
                seed.deserialize(format!("V{version}").into_deserializer())
                    .map(Some)
            }
            LegacyElement::Payload => self.pair.next_element_seed(seed),
        }
    }
}
