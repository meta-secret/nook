//! Git wire compatibility only. The object identifier cannot establish
//! event identity, signature validity, authorization or graph admission.
use crate::{EventStorageBytes, Sha256Hex};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::fmt;

/// A full canonical object identifier on GitHub's SHA-1 wire protocol.
/// A parsed object name makes no claim about the contents it references.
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

impl fmt::Display for GitObjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(value) = self;
        formatter.write_str(value)
    }
}

impl From<&GitObjectId> for Sha256Hex {
    fn from(GitObjectId(value): &GitObjectId) -> Self {
        Self::from_bytes(value.as_bytes())
    }
}

/// Only computing the hash over a complete storage document creates this
/// evidence. An untrusted identifier can never be turned into a checksum.
#[derive(Serialize)]
#[serde(transparent)]
pub struct GitBlobChecksum(GitObjectId);

impl From<GitBlobChecksum> for GitObjectId {
    fn from(GitBlobChecksum(id): GitBlobChecksum) -> Self {
        id
    }
}

impl From<&EventStorageBytes> for GitBlobChecksum {
    fn from(event: &EventStorageBytes) -> Self {
        let bytes = event.as_ref();
        let mut hash = Sha1::new();
        hash.update(format!("blob {}\0", bytes.len()));
        hash.update(bytes);
        Self(GitObjectId(hex::encode(hash.finalize())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_object_ids_count_utf8_bytes_and_include_the_header() {
        // Reference outputs from git hash-object --stdin.
        for (text, expected) in [
            ("", "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
            ("Nook 🦉\n", "cd344a11c9dc787dbf6f8bced2eb4a3b31280f05"),
        ] {
            assert_eq!(
                GitObjectId::from(GitBlobChecksum::from(&EventStorageBytes::from(
                    text.as_bytes().to_vec()
                )))
                .to_string(),
                expected
            );
        }
    }
}
