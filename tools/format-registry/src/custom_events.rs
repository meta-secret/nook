//! Witnesses come from the production readers and writers of custom scalar and omitted fields.
use crate::custom::CodecError;
use nook_auth2::{DeviceSigningPublicKey, OpaqueCiphertext, Sha256Hex};
use nook_event_log::{
    Ed25519Signature, EpochMetadataState, EpochVaultName, EventError, EventId, VaultOperation,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::path::Path;

/// Checkpoint fields inspected by the release registry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, strum::Display, strum::EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum CheckpointField {
    VaultName,
    RotatedMetaRecords,
}

pub(crate) fn wire(_root: &Path, rust_type: &str) -> Result<Option<Value>, CodecError> {
    let value = match rust_type {
        "nook_auth2::wire::metadata::DeviceSigningPublicKey" => {
            let key = "aF".repeat(32);
            json!({"encoding":"Ed25519 hexadecimal public key or empty string", "examples":[
                scalar::<DeviceSigningPublicKey>("")?, scalar::<DeviceSigningPublicKey>(key)?
            ], "rejectsMalformed":rejects::<DeviceSigningPublicKey>("short")})
        }
        "nook_event_log::canonical::Ed25519Signature" => {
            let value = format!("ed25519:{}", "01".repeat(64));
            json!({"encoding":"ed25519: followed by 64 hexadecimal octets",
                "example":scalar::<Ed25519Signature>(value)?,
                "rejectsMalformed":rejects::<Ed25519Signature>("ed25519:00")})
        }
        "nook_event_log::canonical::EventId" => {
            let value = EventId::from_sha256_hex(&"01".repeat(32))?;
            json!({"encoding":"sha256u: followed by unpadded base64url of a 32-byte SHA-256 digest",
                "example":scalar::<EventId>(value)?,
                "rejectsMalformed":rejects::<EventId>("sha256u:bad")})
        }
        "nook_event_log::epoch_vault_name::EpochVaultName" => {
            let named = EpochVaultName::from(OpaqueCiphertext::from("ciphertext".to_owned()));
            let field = CheckpointField::VaultName;
            json!({"field":field,
                "unnamed":field.witness(EpochVaultName::Unnamed)?,
                "named":field.witness(named)?})
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn scalar<T: DeserializeOwned + Serialize>(
    input: impl Serialize,
) -> Result<Value, serde_json::Error> {
    let decoded: T = serde_json::from_value(serde_json::to_value(input)?)?;
    serde_json::to_value(decoded)
}

fn rejects<T: DeserializeOwned>(input: &str) -> bool {
    serde_json::from_value::<T>(json!(input)).is_err()
}

impl CheckpointField {
    fn witness(self, name: EpochVaultName) -> Result<Value, CodecError> {
        let operation = VaultOperation::EpochCheckpoint {
            secrets: Vec::new(),
            members_checkpoint_hash: Sha256Hex::try_from("00".repeat(32))
                .map_err(EventError::from)?,
            rotated_meta_records: EpochMetadataState::from(Vec::new()),
            vault_name: name,
        };
        let encoded = serde_json::to_value(&operation)?;
        match serde_json::from_value::<VaultOperation>(encoded.clone()) {
            Ok(decoded) if decoded == operation => {}
            Ok(_) => return Err(CodecError::CheckpointRoundTrip { key: self }),
            Err(error) => return Err(error.into()),
        }
        let stored = encoded
            .as_object()
            .into_iter()
            .flatten()
            .find_map(|(key, value)| match key.parse::<Self>() {
                Ok(field) if field == self => Some(value),
                Ok(_) | Err(_) => None,
            });
        Ok(match stored {
            Some(value) => json!({"stored":value}),
            None => json!({"omitted":true}),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_witnesses_preserve_the_released_digest_and_vault_name_encoding()
    -> Result<(), CodecError> {
        assert_eq!(
            wire(Path::new("."), "nook_event_log::canonical::EventId")?,
            Some(json!({
                "encoding": "sha256u: followed by unpadded base64url of a 32-byte SHA-256 digest",
                "example": "sha256u:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
                "rejectsMalformed": true,
            }))
        );
        assert_eq!(
            wire(
                Path::new("."),
                "nook_event_log::epoch_vault_name::EpochVaultName"
            )?,
            Some(json!({
                "field": "vault_name",
                "unnamed": {"omitted": true},
                "named": {"stored": "ciphertext"},
            }))
        );
        Ok(())
    }

    #[test]
    fn checkpoints_require_an_explicit_metadata_replacement() -> Result<(), CodecError> {
        let key = CheckpointField::RotatedMetaRecords;
        assert_eq!(key.witness(EpochVaultName::Unnamed)?, json!({"stored":[]}));
        assert_eq!(
            CodecError::CheckpointRoundTrip { key }.to_string(),
            "checkpoint field rotated_meta_records failed round trip"
        );
        Ok(())
    }
}
