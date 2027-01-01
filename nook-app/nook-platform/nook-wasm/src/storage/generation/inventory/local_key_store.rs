//! Inspect the version and protection tags of a size-limited encrypted record.
//! Only the derived header types are retained. No key material is opened.
use js_sys::JsString;
use nook_core::simple_release::compatibility::SimpleKeyringHeader;
use serde::Deserialize;
use serde::de::IgnoredAny;
use std::io::{self, Read};
use zeroize::Zeroizing;

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
enum LocalKeyStoreTag {
    V2,
}

impl TryFrom<String> for LocalKeyStoreTag {
    type Error = strum::ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

// Named untagged variants require objects. Ordinary struct derives also
// accept positional arrays, which aren't valid local key store records.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum LocalKeyStoreHeader {
    Historical {
        #[serde(rename = "version")]
        _version: u32,
        #[serde(rename = "entries")]
        _entries: IgnoredAny,
    },
    Envelope {
        version: LocalKeyStoreTag,
        #[serde(rename = "data")]
        _data: LocalKeyStoreData,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum LocalKeyStoreData {
    Entries {
        #[serde(rename = "entries")]
        _entries: Vec<EntryHeader>,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum EntryHeader {
    Member {
        #[serde(rename = "identityId")]
        _keyring_id: IgnoredAny,
        #[serde(rename = "appId")]
        _app_id: IgnoredAny,
        #[serde(rename = "wrappedAppKey")]
        _wrapped_app_key: ProtectionHeader,
        #[serde(rename = "signingSeedEnvelope")]
        _signing_seed_envelope: IgnoredAny,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ProtectionHeader {
    Passkey {
        #[serde(rename = "version")]
        _version: LocalKeyStoreTag,
        #[serde(rename = "data")]
        _data: PasskeyData,
    },
    Current {
        #[serde(rename = "version")]
        _version: CurrentProtectionTag,
        #[serde(rename = "data")]
        _data: CurrentProtectionData,
    },
}

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
enum CurrentProtectionTag {
    V3,
}

impl TryFrom<String> for CurrentProtectionTag {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PasskeyData {
    Protected {
        #[serde(rename = "protection")]
        _protection: PasskeyKind,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CurrentProtectionData {
    Protected {
        #[serde(rename = "protection")]
        _protection: ProtectionKind,
    },
}

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
#[strum(serialize_all = "kebab-case")]
enum PasskeyKind {
    PasskeyWrappedLocal,
    PasskeyDerived,
}

impl TryFrom<String> for PasskeyKind {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Deserialize, strum::EnumString)]
#[serde(try_from = "String")]
#[strum(serialize_all = "kebab-case")]
enum ProtectionKind {
    PasskeyWrappedLocal,
    PasskeyDerived,
    // The V3 envelope discriminator remains `word-pin`.
    WordPin,
}

impl TryFrom<String> for ProtectionKind {
    type Error = strum::ParseError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

pub(super) struct LocalKeyStoreReader<'a> {
    text: &'a JsString,
    next: u32,
    chunk: Zeroizing<Vec<u8>>,
    offset: usize,
}

impl LocalKeyStoreReader<'_> {
    pub(super) fn inspect(text: &JsString) -> SimpleKeyringHeader {
        // This limit affects inspection only. Large or malformed records use normal opening.
        if text.length() > 4 * 1024 * 1024 {
            return SimpleKeyringHeader::Unknown;
        }
        let input = LocalKeyStoreReader {
            text,
            next: 0,
            chunk: Zeroizing::new(Vec::new()),
            offset: 0,
        };
        match serde_json::from_reader::<_, LocalKeyStoreHeader>(input) {
            Ok(LocalKeyStoreHeader::Envelope {
                version: LocalKeyStoreTag::V2,
                ..
            }) => SimpleKeyringHeader::V2,
            Ok(LocalKeyStoreHeader::Historical { .. }) => {
                // Only the historical decoder can establish that every entry
                // has supported passkey protection. A numeric tag alone cannot.
                let Ok(raw) = super::super::SimpleGeneration::text(text).map(Zeroizing::new) else {
                    return SimpleKeyringHeader::Unknown;
                };
                match nook_auth2::LocalKeyStore::migrate_v3_6_0(&raw) {
                    Ok(store) if !store.entries().is_empty() => SimpleKeyringHeader::PasskeyV1,
                    Ok(_) | Err(_) => SimpleKeyringHeader::Unknown,
                }
            }
            Err(_) => SimpleKeyringHeader::Unknown,
        }
    }
}

impl Read for LocalKeyStoreReader<'_> {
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
