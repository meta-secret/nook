//! A decrypted record has exactly one discriminator, owned by its payload.

use super::{SecretType, SecretValue};
use crate::SecretId;
use serde::{Deserialize, Serialize, Serializer};
use zeroize::Zeroize;

/// Typed plaintext secret (in memory only).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(try_from = "DeclaredRecord")]
pub struct SecretRecord {
    pub id: SecretId,
    pub data: SecretValue,
}

#[derive(Deserialize)]
struct DeclaredRecord {
    id: SecretId,
    #[serde(rename = "type")]
    declared: SecretType,
    data: SecretValue,
}

#[derive(Debug, thiserror::Error)]
#[error("secret type does not match its payload")]
struct MismatchedDeclaration;

impl TryFrom<DeclaredRecord> for SecretRecord {
    type Error = MismatchedDeclaration;

    fn try_from(record: DeclaredRecord) -> Result<Self, Self::Error> {
        let expected = SecretType::from(&record.data);
        (record.declared == expected)
            .then_some(Self {
                id: record.id,
                data: record.data,
            })
            .ok_or(MismatchedDeclaration)
    }
}

#[derive(Serialize)]
struct EncodedRecord<'a> {
    id: &'a SecretId,
    #[serde(rename = "type")]
    declared: SecretType,
    data: &'a SecretValue,
}

impl<'a> From<&'a SecretRecord> for EncodedRecord<'a> {
    fn from(record: &'a SecretRecord) -> Self {
        Self {
            id: &record.id,
            declared: SecretType::from(&record.data),
            data: &record.data,
        }
    }
}

// Serde's into attribute clones the source. Delegate to a derived borrowed
// view to preserve the original three fields without copying plaintext.
impl Serialize for SecretRecord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        EncodedRecord::from(self).serialize(serializer)
    }
}

impl Zeroize for SecretRecord {
    fn zeroize(&mut self) {
        self.data.zeroize();
    }
}

impl SecretRecord {
    pub fn zeroize_plaintext(&mut self) {
        self.data.zeroize_plaintext();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecureNoteSecret;
    use zeroize::Zeroizing;

    #[test]
    fn record_wire_derives_the_tag_and_rejects_an_inconsistent_declaration() -> anyhow::Result<()> {
        let record = SecretRecord {
            id: SecretId::parse("secret_SMypl8K0w9Y")?,
            data: SecretValue::SecureNote(SecureNoteSecret {
                title: "Example".into(),
                note: "text".into(),
            }),
        };
        let encoded = Zeroizing::new(serde_json::to_string(&record)?);
        assert_eq!(serde_json::from_str::<SecretRecord>(&encoded)?, record);
        let mut conflicting = EncodedRecord::from(&record);
        conflicting.declared = SecretType::Login;
        let malformed = Zeroizing::new(serde_json::to_string(&conflicting)?);
        assert!(serde_json::from_str::<SecretRecord>(&malformed).is_err());
        Ok(())
    }
}
