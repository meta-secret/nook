//! A child carries its original version until the owner explicitly selects current.
//! Serde derive cannot select the type of the second tuple element from the
//! first. The family's reader selects the concrete payload before decoding it once.

use super::{Current, ObjectVersion, VersionFamily, Versioned};
use serde::de::{Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::{cmp::Ordering, fmt};

/// Stored as `[version, payload]`. Only the family supplies its version.
/// The family serializes its payload untagged.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct Nested<F: VersionFamily>(ObjectVersion, F);

impl<F: VersionFamily> Nested<F> {
    #[must_use]
    pub fn new(family: F) -> Self {
        Self::from(family)
    }

    /// Resolve this child and its descendants to their current payloads.
    #[must_use]
    pub fn curr(self) -> Current<F> {
        let Self(_, family) = self;
        family.curr()
    }
}

impl<F: VersionFamily> AsRef<F> for Nested<F> {
    fn as_ref(&self) -> &F {
        let Self(_, family) = self;
        family
    }
}

impl<F: VersionFamily> From<F> for Nested<F> {
    fn from(family: F) -> Self {
        Self(family.version(), family)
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
    pair: A,
    state: ReadState<F>,
}

enum ReadState<F> {
    Pending(ObjectVersion),
    Decoded(F),
}

impl<A, F: VersionFamily> NestedReader<A, F> {
    /// Only the matching variant consumes the payload through `SeqAccess::next_element`.
    ///
    /// # Errors
    /// Reject a missing or malformed payload.
    pub fn variant<'de, T>(&mut self, wrap: fn(T) -> F) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
        T: Versioned<Family = F> + Deserialize<'de>,
    {
        let ReadState::Pending(version) = self.state else {
            return Ok(());
        };
        match version.cmp(&T::VERSION) {
            Ordering::Less | Ordering::Greater => return Ok(()),
            Ordering::Equal => {}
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
            pair: &mut pair,
            state: ReadState::Pending(version),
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
        let nested = Nested::from(family);
        let Nested(actual, _) = &nested;
        match actual.cmp(&version) {
            Ordering::Equal => {}
            Ordering::Less | Ordering::Greater => {
                return Err(A::Error::custom(
                    "nested payload changed version during decoding",
                ));
            }
        }
        match pair.next_element::<IgnoredAny>()? {
            Some(_) => Err(A::Error::invalid_length(3, &self)),
            None => Ok(nested),
        }
    }
}
