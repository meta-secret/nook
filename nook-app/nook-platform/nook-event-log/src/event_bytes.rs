//! Typed byte representations owned by the signed event protocol.

use crate::{Ed25519Signature, EventError, EventId, EventResult};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use nook_auth2::Sha256Hex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fmt, str};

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

/// The complete binary event row in a pairing activation record. The bytes
/// retain their original sequence and their published JSON array encoding.
#[derive(Serialize)]
pub struct EventStorageRow<'a> {
    event_id: &'a EventId,
    bytes: &'a [u8],
}

impl EventStorageBytes {
    #[must_use]
    pub fn storage_row<'a>(&'a self, event_id: &'a EventId) -> EventStorageRow<'a> {
        let Self(bytes) = self;
        EventStorageRow { event_id, bytes }
    }
}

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
    type Error = str::Utf8Error;

    fn try_from(EventStorageBytes(bytes): EventStorageBytes) -> Result<Self, Self::Error> {
        String::from_utf8(bytes)
            .map(Self)
            .map_err(|error| error.utf8_error())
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

/// A complete final MIME part of a multipart event upload. Framing is
/// mandatory, including the content type and the closing delimiter.
pub struct MultipartEvent<'a> {
    pub boundary: &'static str,
    pub document: EventStorageText<'a>,
}

impl fmt::Display for MultipartEvent<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            boundary,
            document: EventStorageText(document),
        } = self;
        write!(
            formatter,
            "\r\n--{boundary}\r\nContent-Type: application/x-yaml\r\n\r\n{document}\r\n--{boundary}--"
        )
    }
}

/// Base64 transport field for a complete stored envelope.
#[derive(Serialize)]
#[serde(transparent)]
pub struct Base64EventDocument(String);

impl From<&EventStorageBytes> for Base64EventDocument {
    fn from(EventStorageBytes(bytes): &EventStorageBytes) -> Self {
        Self(STANDARD.encode(bytes))
    }
}

/// A canonical Git object identifier. A parsed name alone makes no claim
/// about its contents or the validity of a signed event.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(try_from = "String")]
pub struct GitObjectId(String);

#[derive(Debug, thiserror::Error)]
#[error("Invalid Git object ID")]
pub struct InvalidGitObjectId;

impl TryFrom<String> for GitObjectId {
    type Error = InvalidGitObjectId;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.len() {
            40 if value
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) =>
            {
                Ok(Self(value))
            }
            _ => Err(InvalidGitObjectId),
        }
    }
}

impl From<&GitObjectId> for Sha256Hex {
    fn from(GitObjectId(value): &GitObjectId) -> Self {
        Self::from_bytes(value.as_bytes())
    }
}

/// Write only validated object references into an existing Git request.
pub enum GitObjectReference<'a> {
    Object(&'a GitObjectId),
    Range {
        base: &'a GitObjectId,
        head: &'a GitObjectId,
    },
}

impl GitObjectReference<'_> {
    pub fn append_to(self, path: &mut url::PathSegmentsMut<'_>) {
        match self {
            Self::Object(GitObjectId(id)) => {
                path.push(id);
            }
            Self::Range {
                base: GitObjectId(base),
                head: GitObjectId(head),
            } => {
                path.push(&format!("{base}...{head}"));
            }
        }
    }
}

/// The Git blob checksum is for wire compatibility only. It cannot establish
/// event identity, signature validity, authorization or graph admission.
#[derive(Serialize)]
#[serde(transparent)]
pub struct GitBlobChecksum(GitObjectId);

impl From<GitBlobChecksum> for GitObjectId {
    fn from(GitBlobChecksum(id): GitBlobChecksum) -> Self {
        id
    }
}

impl From<&EventStorageBytes> for GitBlobChecksum {
    fn from(EventStorageBytes(bytes): &EventStorageBytes) -> Self {
        use sha1::{Digest, Sha1};
        let mut hash = Sha1::new();
        hash.update(format!("blob {}\0", bytes.len()));
        hash.update(bytes);
        Self(GitObjectId(hex::encode(hash.finalize())))
    }
}

/// The whole stored envelope, including its signature, contributes to a
/// storage checksum. This digest is distinct from the event's content ID.
impl From<&EventStorageBytes> for Sha256Hex {
    fn from(EventStorageBytes(bytes): &EventStorageBytes) -> Self {
        Self::from_bytes(bytes)
    }
}

/// Seal both exact signed documents and the replacement keys as one recovery plan.
pub struct EpochRecoveryDocuments<'a> {
    pub new_secrets_key: &'a nook_auth2::SymmetricKey,
    pub new_members_key: &'a nook_auth2::SymmetricKey,
    pub trigger: &'a EventStorageDocument,
    pub checkpoint: &'a EventStorageDocument,
}

impl EpochRecoveryDocuments<'_> {
    pub fn seal_for(
        self,
        identity: &nook_auth2::AppKey,
    ) -> Result<nook_auth2::AgeArmoredCiphertext, nook_auth2::MultiDeviceError> {
        let EventStorageDocument(trigger_event_yaml) = self.trigger;
        let EventStorageDocument(checkpoint_event_yaml) = self.checkpoint;
        nook_auth2::EpochRecoverySeal {
            new_secrets_key: self.new_secrets_key,
            new_members_key: self.new_members_key,
            trigger_event_yaml,
            checkpoint_event_yaml,
        }
        .seal_for(identity)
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
