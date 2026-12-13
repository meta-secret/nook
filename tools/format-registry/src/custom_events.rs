//! Witnesses come from the production readers and writers of custom scalar and omitted fields.
use nook_auth2::{DeviceSigningPublicKey, OpaqueCiphertext, Sha256Hex};
use nook_event_log::{
    Ed25519Signature, EpochMetadataState, EpochVaultName, EventId, VaultOperation,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{error::Error, path::Path};

pub(crate) fn wire(_root: &Path, rust_type: &str) -> Result<Option<Value>, Box<dyn Error>> {
    let value = match rust_type {
        "nook_core::vault::device_access::passkey_observation::DiscardedClientEnvironment" => {
            let mut legacy = serde_json::to_value(nook_core::PasskeyBrowserObservation::default())?;
            let current = legacy.clone();
            legacy["clientEnvironment"] = json!("historical display label");
            let restored: nook_core::PasskeyBrowserObservation = serde_json::from_value(legacy)?;
            if serde_json::to_value(restored)? != current {
                return Err("legacy environment metadata survived reserialization".into());
            }
            json!({"legacy":"clientEnvironment","read":"discard","write":"omit"})
        }
        "nook_auth2::wire::metadata::DeviceSigningPublicKey" => {
            let key = "aF".repeat(32);
            json!({"encoding":"Ed25519 hexadecimal public key or empty string", "examples":[
                scalar::<DeviceSigningPublicKey>("")?, scalar::<DeviceSigningPublicKey>(&key)?
            ], "rejectsMalformed":rejects::<DeviceSigningPublicKey>("short")})
        }
        "nook_event_log::canonical::Ed25519Signature" => {
            let value = format!("ed25519:{}", "01".repeat(64));
            json!({"encoding":"ed25519: followed by 64 hexadecimal octets",
                "example":scalar::<Ed25519Signature>(&value)?,
                "rejectsMalformed":rejects::<Ed25519Signature>("ed25519:00")})
        }
        "nook_event_log::canonical::EventId" => {
            let value = EventId::from_sha256_hex(&"01".repeat(32))?;
            json!({"encoding":"sha256u: followed by unpadded base64url of a 32-byte SHA-256 digest",
                "example":scalar::<EventId>(value.as_str())?,
                "rejectsMalformed":rejects::<EventId>("sha256u:bad")})
        }
        "nook_event_log::epoch_checkpoint_state::EpochMetadataState" => {
            json!({"field":"rotated_meta_records",
                "legacyRetain":checkpoint_field(EpochMetadataState::LegacyRetain, EpochVaultName::Unnamed,"rotated_meta_records")?,
                "replaceEmpty":checkpoint_field(EpochMetadataState::Replace(Vec::new()), EpochVaultName::Unnamed,"rotated_meta_records")?})
        }
        "nook_event_log::epoch_vault_name::EpochVaultName" => {
            let named =
                EpochVaultName::Named(OpaqueCiphertext::from_trusted("ciphertext".to_owned()));
            json!({"field":"vault_name",
                "unnamed":checkpoint_field(EpochMetadataState::LegacyRetain, EpochVaultName::Unnamed,"vault_name")?,
                "named":checkpoint_field(EpochMetadataState::LegacyRetain,named,"vault_name")?})
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn scalar<T: DeserializeOwned + Serialize>(input: &str) -> Result<Value, serde_json::Error> {
    let decoded: T = serde_json::from_value(json!(input))?;
    serde_json::to_value(decoded)
}

fn rejects<T: DeserializeOwned>(input: &str) -> bool {
    serde_json::from_value::<T>(json!(input)).is_err()
}

fn checkpoint_field(
    metadata: EpochMetadataState,
    name: EpochVaultName,
    key: &str,
) -> Result<Value, Box<dyn Error>> {
    let operation = VaultOperation::EpochCheckpoint {
        secrets: Vec::new(),
        members_checkpoint_hash: Sha256Hex::from_trusted("00".repeat(32)),
        rotated_meta_records: metadata,
        vault_name: name,
    };
    let encoded = serde_json::to_value(&operation)?;
    let decoded: VaultOperation = serde_json::from_value(encoded.clone())?;
    if decoded != operation {
        return Err(format!("checkpoint field {key} failed round trip").into());
    }
    Ok(match encoded.get(key) {
        Some(value) => json!({"stored":value}),
        None => json!({"omitted":true}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_custom_checkpoint_states_keep_absence_distinct_from_an_empty_replacement()
    -> Result<(), Box<dyn Error>> {
        let metadata = wire(
            Path::new("."),
            "nook_event_log::epoch_checkpoint_state::EpochMetadataState",
        )?
        .ok_or("missing custom codec")?;
        assert_eq!(metadata["legacyRetain"], json!({"omitted":true}));
        assert_eq!(metadata["replaceEmpty"], json!({"stored":[]}));
        Ok(())
    }
}
