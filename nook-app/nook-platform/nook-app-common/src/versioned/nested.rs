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

    /// # Errors
    /// Propagate migration failures for this child or any of its descendants.
    pub fn curr(self) -> Result<Current<F>, MigrationError> {
        let Self(family) = self;
        family.curr()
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

    /// Supply the constructors for supported historical variants.
    ///
    /// # Errors
    /// Propagate errors from the selected payload's decoder.
    fn read_older<'de, A: SeqAccess<'de>>(
        _reader: &mut NestedReader<A, Self>,
    ) -> Result<(), A::Error> {
        Ok(())
    }
}

/// Reads one payload from Serde's sequence using the matching variant constructor.
pub struct NestedReader<A, F: VersionFamily> {
    version: ObjectVersion,
    pair: A,
    state: ReadState<F>,
}

enum ReadState<F> {
    Pending,
    Decoded(F),
}

impl<A, F: VersionFamily> NestedReader<A, F> {
    /// Only the matching variant consumes the payload through `SeqAccess::next_element`.
    ///
    /// # Errors
    /// Reject duplicate matching constructors and missing or malformed payloads.
    pub fn variant<'de, T>(&mut self, wrap: fn(T) -> F) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
        T: Versioned<Family = F> + Deserialize<'de>,
    {
        match self.version.cmp(&T::VERSION) {
            Ordering::Less | Ordering::Greater => return Ok(()),
            Ordering::Equal => {}
        }
        match self.state {
            ReadState::Pending => {}
            ReadState::Decoded(_) => {
                return Err(A::Error::custom("duplicate nested object version"));
            }
        }
        let payload = self
            .pair
            .next_element()?
            .ok_or_else(|| A::Error::custom("missing nested payload"))?;
        self.state = ReadState::Decoded(wrap(payload));
        Ok(())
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
        let mut reader = NestedReader {
            version,
            pair: &mut pair,
            state: ReadState::Pending,
        };
        match version.cmp(&F::Current::VERSION) {
            Ordering::Equal => reader.variant(self.current)?,
            Ordering::Less => F::read_older(&mut reader)?,
            Ordering::Greater => {}
        }
        let ReadState::Decoded(family) = reader.state else {
            return Err(A::Error::custom(format_args!(
                "unsupported nested object version {version}"
            )));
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
