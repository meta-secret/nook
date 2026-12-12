//! A child carries its original version until the owner explicitly selects current.
//! Serde derive cannot select the type of the second tuple element from the
//! first. The family's reader selects the concrete payload before decoding it once.

use super::{Current, MigrationError, ObjectVersion, VersionFamily, Versioned};
use serde::de::{Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cmp::Ordering, fmt};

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

/// The stored tag always comes from the borrowed payload's variant.
#[derive(Serialize)]
struct NestedWire<'a, F: VersionFamily>(ObjectVersion, &'a F);

impl<'a, F: VersionFamily> From<&'a F> for NestedWire<'a, F> {
    fn from(family: &'a F) -> Self {
        Self(family.version(), family)
    }
}

// Serde's `into` attribute clones the source and cannot borrow this view.
impl<F: VersionFamily + Serialize> Serialize for Nested<F> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        NestedWire::from(self.as_family()).serialize(serializer)
    }
}

/// Implemented by each enum stored as a nested value.
pub trait ReadNested: VersionFamily {
    /// The enum variant that wraps the current concrete payload.
    const CURRENT_VARIANT: fn(Self::Current) -> Self;

    /// Select a historical payload using its explicit wire version.
    ///
    /// # Errors
    /// Reject an unknown version or malformed payload.
    fn read_older<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        Err(payload.unsupported())
    }
}

/// The version has been read. The next sequence element is its payload.
pub struct NestedPayload<A> {
    version: ObjectVersion,
    pair: A,
}

impl<A> NestedPayload<A> {
    #[must_use]
    pub const fn version(&self) -> ObjectVersion {
        self.version
    }

    /// Read exactly one concrete payload, checking its tag before deserializing.
    ///
    /// # Errors
    /// Reject a mismatched tag or missing or invalid payload.
    pub fn read<'de, T>(mut self) -> Result<T, A::Error>
    where
        A: SeqAccess<'de>,
        T: Versioned + Deserialize<'de>,
    {
        match self.version.cmp(&T::VERSION) {
            Ordering::Equal => self
                .pair
                .next_element()?
                .ok_or_else(|| A::Error::custom("missing nested payload")),
            Ordering::Less | Ordering::Greater => Err(self.unsupported()),
        }
    }

    /// Reject an unknown tag without consuming its payload.
    #[must_use]
    pub fn unsupported<'de>(self) -> A::Error
    where
        A: SeqAccess<'de>,
    {
        A::Error::custom(format_args!(
            "unsupported nested object version {}",
            self.version
        ))
    }
}

impl<'de, F: ReadNested> Deserialize<'de> for Nested<F>
where
    F::Current: Deserialize<'de>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_tuple(
            2,
            NestedVisitor {
                current: F::CURRENT_VARIANT,
            },
        )
    }
}

struct NestedVisitor<F: VersionFamily> {
    current: fn(F::Current) -> F,
}

impl<'de, F: ReadNested> Visitor<'de> for NestedVisitor<F>
where
    F::Current: Deserialize<'de>,
{
    type Value = Nested<F>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a pair of object version and payload")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut pair: A) -> Result<Self::Value, A::Error> {
        let version = pair
            .next_element::<ObjectVersion>()?
            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
        let payload = NestedPayload {
            version,
            pair: &mut pair,
        };
        let family = match version.cmp(&F::Current::VERSION) {
            Ordering::Equal => (self.current)(payload.read()?),
            Ordering::Less => F::read_older(payload)?,
            Ordering::Greater => return Err(payload.unsupported()),
        };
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
