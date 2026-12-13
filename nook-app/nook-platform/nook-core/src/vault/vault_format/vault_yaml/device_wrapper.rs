//! Inspect opaque rows for browser-local credentials without decoding a vault version.

use serde::de::value::SeqAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt;

pub(super) struct DeviceWrapper;

impl DeviceWrapper {
    pub(super) fn detected_in(value: &str) -> bool {
        let mut json = serde_json::Deserializer::from_str(value);
        matches!(json.deserialize_any(Self), Ok(true)) && json.end().is_ok()
    }

    fn has_markers(candidate: &Value) -> bool {
        if let Some([_, protection, ..]) = candidate.as_array().map(Vec::as_slice) {
            return matches!(
                protection.as_str(),
                Some("passkey-derived" | "passkey-wrapped-local" | "pin")
            );
        }
        let Some(fields) = candidate.as_object() else {
            return false;
        };
        Self::has_wrapper_fields(|field| fields.contains_key(field))
    }

    fn has_wrapper_fields(contains: impl Fn(&str) -> bool) -> bool {
        // Corrupt or future wrappers may lack a recognizable protection mode.
        let has_fields = |required: &[&str]| required.iter().copied().all(&contains);
        has_fields(&["credentialId", "userHandle", "prfInput", "kdf"])
            || has_fields(&["kdf", "iterations", "salt", "cipher", "nonce", "ciphertext"])
    }
}

impl<'de> Visitor<'de> for DeviceWrapper {
    type Value = bool;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a suspected device wrapper object or sequence")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<bool, M::Error> {
        let mut direct = BTreeSet::new();
        let mut named = false;
        while let Some(key) = map.next_key::<String>()? {
            // Inspect every occurrence before a duplicate key can hide an earlier wrapper.
            if key == "data" {
                named |= Self::has_markers(&map.next_value::<Value>()?);
            } else {
                map.next_value::<IgnoredAny>()?;
                direct.insert(key);
            }
        }
        Ok(named || Self::has_wrapper_fields(|field| direct.contains(field)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<bool, A::Error> {
        let payload = Value::deserialize(SeqAccessDeserializer::new(seq))?;
        let candidate = match payload.as_array().map(Vec::as_slice) {
            Some([_, wrapper]) => wrapper,
            _ => &payload,
        };
        Ok(Self::has_markers(candidate))
    }
}
