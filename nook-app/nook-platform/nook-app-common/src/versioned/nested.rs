//! A child carries its original version until the owner explicitly selects current.
//! Serde derive cannot select the type of the second tuple element from the
//! first. A seed walks the typed history before decoding that element once.

use super::{
    Current, History, Initial, MigrationError, Next, ObjectVersion, VersionFamily, Versioned,
};
use serde::de::{DeserializeSeed, Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cmp::Ordering, fmt, marker::PhantomData};

/// Stored as `[version, payload]`. The family serializes its payload untagged.
/// Each concrete payload deserializes separately using the version on the wire.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Nested<F: VersionFamily>(F);

impl<F: VersionFamily> Nested<F> {
    #[must_use]
    pub const fn new(family: F) -> Self {
        Self(family)
    }

    #[must_use]
    pub const fn as_family(&self) -> &F {
        let Self(family) = self;
        family
    }

    #[must_use]
    pub fn into_family(self) -> F {
        let Self(family) = self;
        family
    }

    /// # Errors
    /// Propagate migration failures for this child or any of its descendants.
    pub fn curr(self) -> Result<Current<F>, MigrationError> {
        self.into_family().curr()
    }
}

impl<F: VersionFamily> From<F> for Nested<F> {
    fn from(family: F) -> Self {
        Self::new(family)
    }
}

impl<F: VersionFamily + Serialize> Serialize for Nested<F> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        const { F::History::CHECK }
        let family = self.as_family();
        (family.version(), family).serialize(serializer)
    }
}

impl<'de, F: VersionFamily> Deserialize<'de> for Nested<F>
where
    Payload<F::History>: DeserializeSeed<'de, Value = F>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        const { F::History::CHECK }
        deserializer.deserialize_tuple(2, NestedVisitor::<F>(PhantomData))
    }
}

struct NestedVisitor<F>(PhantomData<F>);

impl<'de, F: VersionFamily> Visitor<'de> for NestedVisitor<F>
where
    Payload<F::History>: DeserializeSeed<'de, Value = F>,
{
    type Value = Nested<F>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a pair of object version and payload")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut pair: A) -> Result<Self::Value, A::Error> {
        let version = pair
            .next_element::<ObjectVersion>()?
            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
        let family = pair
            .next_element_seed(Payload::<F::History>::new(version))?
            .ok_or_else(|| A::Error::invalid_length(1, &self))?;
        match family.version().cmp(&version) {
            Ordering::Equal => {}
            Ordering::Less | Ordering::Greater => {
                return Err(A::Error::custom(
                    "nested payload changed version during decoding",
                ));
            }
        }
        match pair.next_element::<IgnoredAny>()? {
            Some(_) => Err(A::Error::invalid_length(3, &self)),
            None => Ok(Nested::new(family)),
        }
    }
}

struct Payload<H> {
    version: ObjectVersion,
    history: PhantomData<H>,
}

impl<H> Payload<H> {
    fn new(version: ObjectVersion) -> Self {
        Self {
            version,
            history: PhantomData,
        }
    }
}

impl<'de, T> DeserializeSeed<'de> for Payload<Initial<T>>
where
    T: Versioned + Deserialize<'de>,
    T::Family: From<T>,
{
    type Value = T::Family;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        match self.version.cmp(&T::VERSION) {
            Ordering::Equal => T::deserialize(deserializer).map(Into::into),
            Ordering::Less | Ordering::Greater => {
                Err(D::Error::custom("unsupported nested object version"))
            }
        }
    }
}

impl<'de, H, T> DeserializeSeed<'de> for Payload<Next<H, T>>
where
    H: History,
    T: Versioned<Family = H::Family> + Deserialize<'de>,
    H::Family: From<T>,
    Payload<H>: DeserializeSeed<'de, Value = H::Family>,
{
    type Value = H::Family;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        match self.version.cmp(&T::VERSION) {
            Ordering::Equal => T::deserialize(deserializer).map(Into::into),
            Ordering::Less => Payload::<H>::new(self.version).deserialize(deserializer),
            Ordering::Greater => Err(D::Error::custom("unsupported nested object version")),
        }
    }
}
