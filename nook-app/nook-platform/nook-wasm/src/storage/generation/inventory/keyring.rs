//! IDB must clone the whole encrypted JSON string. Copy only bounded chunks
//! into WASM and discard each after Serde skips it. No keyring entry is decoded.
use js_sys::JsString;
use nook_auth2::LOCAL_IDENTITY_KEYRING_VERSION;
use nook_core::simple_release::compatibility::SimpleKeyringHeader;
use serde::Deserialize;
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use std::{
    fmt,
    io::{self, Read},
};
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct KeyringHeader {
    version: u32,
    #[serde(rename = "entries")]
    _entries: SkippedEntries,
}

struct SkippedEntries;

impl<'de> Deserialize<'de> for SkippedEntries {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(Self)
    }
}

impl<'de> Visitor<'de> for SkippedEntries {
    type Value = Self;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyring entry list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self, A::Error> {
        while sequence.next_element::<IgnoredAny>()?.is_some() {}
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
        if text.length() > 4 * 1024 * 1024 {
            return SimpleKeyringHeader::Unknown;
        }
        let input = KeyringReader {
            text,
            next: 0,
            chunk: Zeroizing::new(Vec::new()),
            offset: 0,
        };
        match serde_json::from_reader::<_, KeyringHeader>(input) {
            Ok(header) if header.version == LOCAL_IDENTITY_KEYRING_VERSION => {
                SimpleKeyringHeader::V1
            }
            Ok(header) => SimpleKeyringHeader::Other(header.version.into()),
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
