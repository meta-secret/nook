//! IDB must clone the whole encrypted JSON string. Copy only bounded chunks
//! into WASM and discard each after Serde skips it. Inspect only version and protection tags.
use js_sys::JsString;
use nook_core::simple_release::compatibility::SimpleKeyringHeader;
use serde::de::{
    DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer,
};
use serde::{Deserialize, Deserializer};
use std::{
    fmt,
    io::{self, Read},
};
use zeroize::Zeroizing;

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
enum KeyringTag {
    V2,
}

impl TryFrom<String> for KeyringTag {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyringHeader {
    version: KeyringTag,
    #[serde(rename = "data")]
    _data: KeyringData,
}

// Require exactly the named entries field, never a positional array.
#[derive(Deserialize)]
enum KeyringData {
    #[serde(rename = "entries")]
    Entries(EntryHeaders),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryHeader {
    #[serde(rename = "identityId")]
    _identity_id: IgnoredAny,
    #[serde(rename = "appId")]
    _app_id: IgnoredAny,
    #[serde(rename = "wrappedAppKey", deserialize_with = "HeaderObject::wrapped")]
    _wrapped_app_key: (),
    #[serde(rename = "signingSeedEnvelope")]
    _signing_seed_envelope: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProtectionHeader {
    #[serde(rename = "version")]
    _version: KeyringTag,
    #[serde(rename = "data", deserialize_with = "HeaderObject::passkey")]
    _data: (),
}

#[derive(Deserialize)]
struct PasskeyHeader {
    #[serde(rename = "protection")]
    _protection: ProtectionKind,
}

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
#[strum(serialize_all = "kebab-case")]
enum ProtectionKind {
    PasskeyWrappedLocal,
    PasskeyDerived,
}

impl TryFrom<String> for ProtectionKind {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

// Serde also admits positional arrays for structs. Require a map at each
// named boundary while the derived headers check fields and skip ciphertext.
enum HeaderObject {
    Entry,
    Wrapped,
    Passkey,
}

impl HeaderObject {
    fn wrapped<'de, D: Deserializer<'de>>(decoder: D) -> Result<(), D::Error> {
        decoder.deserialize_map(Self::Wrapped)
    }
    fn passkey<'de, D: Deserializer<'de>>(decoder: D) -> Result<(), D::Error> {
        decoder.deserialize_map(Self::Passkey)
    }
}

impl<'de> DeserializeSeed<'de> for HeaderObject {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<(), D::Error> {
        decoder.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for HeaderObject {
    type Value = ();
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a named keyring header")
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        let fields = MapAccessDeserializer::new(map);
        match self {
            Self::Entry => EntryHeader::deserialize(fields).map(|_| ()),
            Self::Wrapped => ProtectionHeader::deserialize(fields).map(|_| ()),
            Self::Passkey => PasskeyHeader::deserialize(fields).map(|_| ()),
        }
    }
}

struct EntryHeaders;

impl<'de> Deserialize<'de> for EntryHeaders {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(Self)
    }
}

impl<'de> Visitor<'de> for EntryHeaders {
    type Value = Self;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyring entry list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self, A::Error> {
        while sequence.next_element_seed(HeaderObject::Entry)?.is_some() {}
        Ok(self)
    }
}

pub(super) struct KeyringReader<'a> {
    text: &'a JsString,
    next: u32,
    chunk: Zeroizing<Vec<u8>>,
    offset: usize,
}

impl KeyringReader<'_> {
    pub(super) fn inspect(text: &JsString) -> SimpleKeyringHeader {
        // This limit affects inspection only. Large or malformed records use normal opening.
        if text.length() > 4 * 1024 * 1024 || !text.trim_start().starts_with("{", 0) {
            return SimpleKeyringHeader::Unknown;
        }
        let input = KeyringReader {
            text,
            next: 0,
            chunk: Zeroizing::new(Vec::new()),
            offset: 0,
        };
        match serde_json::from_reader::<_, KeyringHeader>(input) {
            Ok(KeyringHeader {
                version: KeyringTag::V2,
                ..
            }) => SimpleKeyringHeader::V2,
            Err(_) => SimpleKeyringHeader::Unknown,
        }
    }
}

impl Read for KeyringReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        if self.offset == self.chunk.len() {
            if self.next == self.text.length() {
                return Ok(0);
            }
            let mut end = self.next.saturating_add(4096).min(self.text.length());
            // Keep a JS surrogate pair in one UTF-8 conversion.
            if end < self.text.length()
                && (55296.0..=56319.0).contains(&self.text.char_code_at(end - 1))
            {
                end += 1;
            }
            self.chunk =
                Zeroizing::new(String::from(&self.text.slice(self.next, end)).into_bytes());
            self.next = end;
            self.offset = 0;
        }
        let mut rest = self
            .chunk
            .get(self.offset..)
            .ok_or(io::ErrorKind::InvalidData)?;
        let count = rest.read(output)?;
        self.offset += count;
        Ok(count)
    }
}
