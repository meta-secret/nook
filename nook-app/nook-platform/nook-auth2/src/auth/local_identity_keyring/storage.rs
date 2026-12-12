//! Read named JSON keyring records without broadening either frozen wire shape.
use std::{fmt, marker::PhantomData};

use serde::de::{Error, IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};

use super::{
    LocalIdentityKeyringEntry, LocalIdentityKeyringEntryV2, LocalIdentityKeyringV1,
    LocalIdentityKeyringV2, LocalIdentityKeyringVersions, ObjectVersion, VersionFamily, Versioned,
};

// Derive also accepts positional records. Require maps for the envelope,
// entries and protection records without changing their historical Serde tags.
struct Object<T>(T);
struct NamedFields<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedFields<T> {
    type Value = Object<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a named keyring record")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(Object)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(NamedFields(PhantomData))
    }
}

#[derive(Deserialize)]
struct KeyringHeader {
    version: ObjectVersion,
}

#[derive(Deserialize)]
struct EntryShape<WrappedKey> {
    #[serde(rename = "wrappedAppKey")]
    _key: WrappedKey,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredKeyring<Entry> {
    pub(super) version: ObjectVersion,
    pub(super) entries: Vec<Entry>,
}

impl<Entry> StoredKeyring<Entry> {
    // Only inspect the required map boundaries here. The original input
    // then goes straight to the typed decoder, preserving duplicate fields.
    fn read<'de, WrappedKey: Deserialize<'de>>(raw: &'de str) -> serde_json::Result<Self>
    where
        Entry: Deserialize<'de>,
    {
        serde_json::from_str::<StoredKeyring<Object<EntryShape<WrappedKey>>>>(raw)?;
        serde_json::from_str(raw)
    }
}

impl LocalIdentityKeyringV2 {
    /// The parent selects exactly one layout before any protected key is admitted.
    pub fn decode(raw: &str) -> serde_json::Result<Self> {
        let Object(header): Object<KeyringHeader> = serde_json::from_str(raw)?;
        let keyring = match header.version {
            LocalIdentityKeyringV1::VERSION => {
                let StoredKeyring { version, entries } =
                    StoredKeyring::<LocalIdentityKeyringEntry>::read::<Object<IgnoredAny>>(raw)?;
                LocalIdentityKeyringVersions::V1(LocalIdentityKeyringV1 { version, entries })
            }
            Self::VERSION => {
                let StoredKeyring { version, entries } = StoredKeyring::<
                    LocalIdentityKeyringEntryV2,
                >::read::<(ObjectVersion, Object<IgnoredAny>)>(
                    raw
                )?;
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
