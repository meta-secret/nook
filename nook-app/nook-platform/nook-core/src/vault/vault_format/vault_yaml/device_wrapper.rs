//! Inspect opaque rows for browser-local credentials without decoding a vault version.

use serde::de::value::SeqAccessDeserializer;
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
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
        // Corrupt or future wrappers may lack a recognizable protection mode.
        let has_fields =
            |required: &[&str]| required.iter().all(|field| fields.contains_key(*field));
        has_fields(&["credentialId", "userHandle", "prfInput", "kdf"])
            || has_fields(&["kdf", "iterations", "salt", "cipher", "nonce", "ciphertext"])
    }
}

impl<'de> Visitor<'de> for DeviceWrapper {
    type Value = bool;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a device wrapper object or legacy array")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<bool, M::Error> {
        let mut direct = Map::new();
        let mut named = false;
        while let Some((key, value)) = map.next_entry::<String, Value>()? {
            // Inspect every occurrence before a duplicate key can hide an earlier wrapper.
            if key == "data" {
                named |= Self::has_markers(&value);
            } else {
                direct.insert(key, value);
            }
        }
        Ok(named || Self::has_markers(&Value::Object(direct)))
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
