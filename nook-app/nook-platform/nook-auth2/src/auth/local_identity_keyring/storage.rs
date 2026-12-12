//! Read named JSON keyring records without broadening either frozen wire shape.
use std::fmt;

use serde::de::{Error, IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};

use super::{
    LocalIdentityKeyringV1, LocalIdentityKeyringV2, LocalIdentityKeyringVersions, ObjectVersion,
    VersionFamily, Versioned,
};

// Derived structs also accept positional records. Require maps before decoding
// the original bytes, keeping all duplicate-field and version checks intact.
#[derive(Deserialize)]
struct KeyringHeader {
    version: ObjectVersion,
}

struct KeyringObject;

impl<'de> Visitor<'de> for KeyringObject {
    type Value = KeyringHeader;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a local identity keyring object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        KeyringHeader::deserialize(MapAccessDeserializer::new(map))
    }
}

struct ProtectionObject;

impl<'de> Deserialize<'de> for ProtectionObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(IgnoredAny)?;
        Ok(Self)
    }
}

#[derive(Deserialize)]
struct EntryShape<WrappedKey> {
    #[serde(rename = "wrappedAppKey")]
    _key: WrappedKey,
}

struct OriginalEntry;

impl<'de> Deserialize<'de> for OriginalEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Self)
    }
}

impl<'de> Visitor<'de> for OriginalEntry {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyring entry with an untagged wrapped key")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        EntryShape::<ProtectionObject>::deserialize(MapAccessDeserializer::new(map))?;
        Ok(self)
    }
}

struct TaggedEntry;

impl<'de> Deserialize<'de> for TaggedEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Self)
    }
}

impl<'de> Visitor<'de> for TaggedEntry {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyring entry with a tagged wrapped key")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        EntryShape::<(ObjectVersion, ProtectionObject)>::deserialize(MapAccessDeserializer::new(
            map,
        ))?;
        Ok(self)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredKeyring<Entry> {
    pub(super) version: ObjectVersion,
    pub(super) entries: Vec<Entry>,
}

impl LocalIdentityKeyringV2 {
    /// The parent selects exactly one layout before any protected key is admitted.
    pub fn decode(raw: &str) -> serde_json::Result<Self> {
        let mut decoder = serde_json::Deserializer::from_str(raw);
        let header = decoder.deserialize_map(KeyringObject)?;
        decoder.end()?;
        let keyring = match header.version {
            LocalIdentityKeyringV1::VERSION => {
                serde_json::from_str::<StoredKeyring<OriginalEntry>>(raw)?;
                let StoredKeyring { version, entries } = serde_json::from_str(raw)?;
                LocalIdentityKeyringVersions::V1(LocalIdentityKeyringV1 { version, entries })
            }
            Self::VERSION => {
                serde_json::from_str::<StoredKeyring<TaggedEntry>>(raw)?;
                let StoredKeyring { version, entries } = serde_json::from_str(raw)?;
                LocalIdentityKeyringVersions::V2(Self { version, entries })
            }
            _ => return Err(Error::custom("unsupported local identity keyring version")),
        };
        let current = keyring.curr().map_err(serde_json::Error::custom)?;
        current
            .validate()
            .map_err(|_| serde_json::Error::custom("invalid local identity keyring"))?;
        Ok(current)
    }
}
