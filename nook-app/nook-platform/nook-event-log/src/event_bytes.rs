//! Typed byte representations owned by the signed event protocol.

use crate::{Ed25519Signature, EventError, EventResult};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use nook_auth2::Sha256Hex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fmt, str, string::FromUtf8Error};

#[derive(Clone, PartialEq, Eq)]
pub struct CanonicalEventBodyBytes(Vec<u8>);

impl fmt::Debug for CanonicalEventBodyBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CanonicalEventBodyBytes([REDACTED])")
    }
}

pub(crate) struct CanonicalVerification<'a> {
    pub(crate) key: &'a VerifyingKey,
    pub(crate) signature: Signature,
}

impl CanonicalEventBodyBytes {
    pub(crate) fn sign(&self, signing_key: &SigningKey) -> Ed25519Signature {
        signing_key.sign(&self.0).into()
    }

    pub(crate) fn verify(&self, check: &CanonicalVerification<'_>) -> EventResult<()> {
        check
            .key
            .verify(&self.0, &check.signature)
            .map_err(|_| EventError::SignatureVerificationFailed)
    }

    pub fn from_json(value: &Value) -> EventResult<Self> {
        let canonical = Self::canonical_value(value);
        serde_json::to_vec(&canonical)
            .map(Into::into)
            .map_err(EventError::from)
    }

    pub(crate) fn canonical_value(value: &Value) -> Value {
        Self::canonicalize_json(value)
    }

    fn canonicalize_json(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut sorted = Map::new();
                let mut entries = map.iter().collect::<Vec<_>>();
                entries.sort_by_key(|(key, _)| *key);
                for (key, item) in entries {
                    sorted.insert(key.clone(), Self::canonicalize_json(item));
                }
                Value::Object(sorted)
            }
            Value::Array(items) => {
                Value::Array(items.iter().map(Self::canonicalize_json).collect())
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value.clone(),
        }
    }
}

impl From<Vec<u8>> for CanonicalEventBodyBytes {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: captures canonical JSON bytes emitted by the event encoder"
        )
    )]
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl AsRef<[u8]> for CanonicalEventBodyBytes {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: projects canonical event-body bytes for hashing and signing"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EventStorageBytes(Vec<u8>);

/// A borrowed storage document for a text-only protocol. Keep the original
/// spelling, including newlines, even when other spellings decode identically.
#[derive(Serialize)]
#[serde(transparent)]
pub struct EventStorageText<'a>(&'a str);

impl<'a> TryFrom<&'a EventStorageBytes> for EventStorageText<'a> {
    type Error = str::Utf8Error;

    fn try_from(EventStorageBytes(bytes): &'a EventStorageBytes) -> Result<Self, Self::Error> {
        str::from_utf8(bytes).map(Self)
    }
}

impl EventStorageText<'_> {
    /// Write the document directly into the text part of a storage request.
    pub fn write_document(self, part: &mut String) {
        let Self(document) = self;
        part.push_str(document);
    }
}

/// An exact stored document in a text-only persistence record. Deserializing
/// this field supplies bytes to the normal admission checks on recovery.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventStorageDocument(String);

impl fmt::Debug for EventStorageDocument {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("EventStorageDocument([REDACTED])")
    }
}

impl TryFrom<&EventStorageBytes> for EventStorageDocument {
    type Error = str::Utf8Error;

    fn try_from(bytes: &EventStorageBytes) -> Result<Self, Self::Error> {
        let EventStorageText(document) = EventStorageText::try_from(bytes)?;
        Ok(Self(document.to_owned()))
    }
}

impl TryFrom<EventStorageBytes> for EventStorageDocument {
    type Error = FromUtf8Error;

    fn try_from(EventStorageBytes(bytes): EventStorageBytes) -> Result<Self, Self::Error> {
        String::from_utf8(bytes).map(Self)
    }
}

impl From<&EventStorageDocument> for EventStorageBytes {
    fn from(EventStorageDocument(document): &EventStorageDocument) -> Self {
        Self(document.as_bytes().to_vec())
    }
}

impl From<EventStorageDocument> for EventStorageBytes {
    fn from(EventStorageDocument(document): EventStorageDocument) -> Self {
        Self(document.into_bytes())
    }
}

impl EventStorageBytes {
    /// Encode the unchanged document directly into a Base64 wire field.
    pub fn write_base64(&self, field: &mut String) {
        let Self(bytes) = self;
        STANDARD.encode_string(bytes, field);
    }
}

/// The whole stored envelope, including its signature, contributes to a
/// storage checksum. This digest is distinct from the event's content ID.
impl From<&EventStorageBytes> for Sha256Hex {
    fn from(EventStorageBytes(bytes): &EventStorageBytes) -> Self {
        Self::from_bytes(bytes)
    }
}

impl fmt::Debug for EventStorageBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("EventStorageBytes([REDACTED])")
    }
}

impl From<Vec<u8>> for EventStorageBytes {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "database boundary: captures immutable serialized event bytes"
        )
    )]
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl From<EventStorageBytes> for Vec<u8> {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "database boundary: releases immutable serialized event bytes to a storage adapter"
        )
    )]
    fn from(value: EventStorageBytes) -> Self {
        value.0
    }
}

impl AsRef<[u8]> for EventStorageBytes {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "database boundary: borrows immutable serialized event bytes for decoding"
        )
    )]
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_signed_and_unvalidated_payloads() {
        let canonical = CanonicalEventBodyBytes::from(vec![1, 2, 3]);
        let stored = EventStorageBytes::from(vec![4, 5, 6]);
        assert_eq!(
            format!("{canonical:?}"),
            "CanonicalEventBodyBytes([REDACTED])"
        );
        assert_eq!(format!("{stored:?}"), "EventStorageBytes([REDACTED])");
    }
}
