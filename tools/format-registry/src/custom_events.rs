//! Witnesses come from the production readers and writers of custom scalar and omitted fields.
use nook_app_common::Versioned;
use nook_auth2::{DeviceSigningPublicKey, OpaqueCiphertext, Sha256Hex};
use nook_event_log::{
    Ed25519Signature, EpochMetadataState, EpochVaultName, EventId, IdentityEventV1,
    IdentityEventV2, VaultOperation,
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
        "nook_event_log::identity_control::provenance::StoredRpId" => {
            use nook_event_log::CreationRpIdV1;
            let observation = json!({"state":"Observed","id":"example.test"});
            let payload: CreationRpIdV1 = serde_json::from_value(observation.clone())?;
            if serde_json::to_value(payload)? != observation
                || serde_json::from_value::<CreationRpIdV1>(json!([1, "example.test"])).is_ok()
                || serde_json::from_value::<CreationRpIdV1>(json!({"state":"Unrecorded","id":null}))
                    .is_ok()
            {
                return Err("unexpected relying party evidence codec".into());
            }
            json!({"input":"map","observed":observation,"unrecorded":{"state":"Unrecorded"}})
        }
        "nook_event_log::identity_control::wire::storage::StoredIdentityEvent" => {
            EnvelopeReader::observe()?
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

/// These stricter readers accept only the existing named writer fields. Keep
/// the derived writer descriptor intact, including archived V1 signatures.
pub(crate) struct EvidenceReader;

impl EvidenceReader {
    pub(crate) fn validate(path: &str) -> Result<bool, Box<dyn Error>> {
        use nook_event_log::{CreationRpIdV1, IdentityProvenanceV1, IdentityProvenanceV2};
        let observation = || json!({"state":"Observed","id":"example.test"});
        match path {
            "nook_event_log::identity_control::provenance::IdentityProvenanceV1" => {
                Self::check::<IdentityProvenanceV1>(observation())?
            }
            "nook_event_log::identity_control::provenance::IdentityProvenanceV2" => {
                Self::check::<IdentityProvenanceV2>(json!({
                    "version": format!("V{}", CreationRpIdV1::VERSION),
                    "data": observation()
                }))?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check<T: DeserializeOwned + Serialize>(observation: Value) -> Result<(), Box<dyn Error>> {
        let recorded = json!({
            "state":"Recorded", "origin":"https://example.test",
            "rp_id":observation, "recipients":[],
            "signature":format!("ed25519:{}", "03".repeat(64)),
        });
        let positional = json!([
            "Recorded",
            recorded["origin"],
            recorded["rp_id"],
            [],
            recorded["signature"]
        ]);
        for valid in [recorded, json!({"state":"Unrecorded"})] {
            let payload: T = serde_json::from_value(valid.clone())?;
            if serde_json::to_value(payload)? != valid {
                return Err("evidence reader changed a named field".into());
            }
        }
        for invalid in [
            positional,
            json!(["Unrecorded"]),
            json!({"state":"Unrecorded","rp_id":null}),
        ] {
            if serde_json::from_value::<T>(invalid).is_ok() {
                return Err("evidence reader accepted invalid fields".into());
            }
        }
        Ok(())
    }
}

struct EnvelopeReader;

impl EnvelopeReader {
    /// Exercise the production map visitor and its writer with public fixture
    /// data. No signature verification or authority is inferred by this probe.
    fn observe() -> Result<Value, Box<dyn Error>> {
        let legacy = json!({
            "schema_version": 1,
            "identity_id": "idn_abcdefghijk",
            "actor_id": format!("key_{}", "01".repeat(32)),
            "actor_signing_public_key": "02".repeat(32),
            "parents": [],
            "created_at": "2026-07-22T00:00:00Z",
            "operations": [],
            "signature": format!("ed25519:{}", "03".repeat(64)),
        });
        let original: IdentityEventV1 = serde_json::from_value(legacy.clone())?;
        let current = IdentityEventV2::from(original);
        let encoded = serde_json::to_value(&current)?;
        let decoded: IdentityEventV2 = serde_json::from_value(encoded.clone())?;
        if encoded["version"] != json!(IdentityEventV2::VERSION)
            || current != decoded
            || serde_json::from_value::<IdentityEventV2>(legacy).is_ok()
            || serde_json::from_value::<IdentityEventV1>(encoded.clone()).is_ok()
        {
            return Err("identity envelope reader and writer disagree".into());
        }
        let positional = json!([
            encoded["version"],
            encoded["schema_version"],
            encoded["identity_id"],
            encoded["actor_id"],
            encoded["actor_signing_public_key"],
            encoded["parents"],
            encoded["created_at"],
            encoded["operations"],
            encoded["signature"]
        ]);
        if serde_json::from_value::<IdentityEventV2>(positional).is_ok() {
            return Err("identity envelope reader accepted positional fields".into());
        }
        let mut draft = encoded.clone();
        draft["version"] = json!("2.0.0");
        if serde_json::from_value::<IdentityEventV2>(draft.clone())? != current {
            return Err("identity draft envelope changed its payload".into());
        }
        draft["version"] = json!("2.0.1");
        if serde_json::from_value::<IdentityEventV2>(draft).is_ok() {
            return Err("identity draft reader accepted an unknown version".into());
        }
        Ok(
            json!({"input":"map", "untagged":"legacy", "draft":"2.0.0", "version":encoded["version"]}),
        )
    }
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
    fn evidence_readers_require_exact_named_fields() -> Result<(), Box<dyn Error>> {
        for path in [
            "nook_event_log::identity_control::provenance::IdentityProvenanceV1",
            "nook_event_log::identity_control::provenance::IdentityProvenanceV2",
        ] {
            assert!(EvidenceReader::validate(path)?);
        }
        assert!(!EvidenceReader::validate("other::IdentityProvenanceV1")?);
        Ok(())
    }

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

    #[test]
    fn the_shared_identity_reader_discriminates_before_returning_a_payload()
    -> Result<(), Box<dyn Error>> {
        let observed = EnvelopeReader::observe()?;
        assert_eq!(observed["version"], json!(IdentityEventV2::VERSION));
        Ok(())
    }
}
