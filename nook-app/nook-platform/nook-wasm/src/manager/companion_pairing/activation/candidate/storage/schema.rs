//! Write-only V1 schema for inert activation candidate publication.

use super::super::{CompanionPairingCandidateFailure, PairingActivationCandidate};
use nook_app_common::ObjectVersion;
use nook_companion_core::{CompanionPairingApproval, CompanionPairingEpochMilliseconds};
use nook_core::{AuthProvidersSnapshot, EventId, Sha256Hex, StoreId, VaultApplication};
use serde::Serialize;

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct ActivationEventRow<'a> {
    event_id: &'a EventId,
    bytes: &'a [u8],
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActivationGate<'a> {
    schema_version: ObjectVersion,
    request_id: &'a str,
    vault_store_id: &'a StoreId,
    application: VaultApplication,
    stored_at: CompanionPairingEpochMilliseconds,
    event_count: u32,
    event_heads: &'a [EventId],
    provider_count: u32,
    pub(super) event_payload_keys: Vec<String>,
    pub(super) provider_payload_key: String,
    event_digests: Vec<Sha256Hex>,
    provider_digest: Sha256Hex,
    approval: &'a CompanionPairingApproval,
}

pub(super) struct EncodedCandidate<'a> {
    pub(super) gate_key: String,
    pub(super) gate: ActivationGate<'a>,
    pub(super) events: Vec<(String, String)>,
    pub(super) providers: String,
}

pub(super) struct CandidateSchema;

impl CandidateSchema {
    pub(super) fn gate_key(vault_store_id: &StoreId) -> String {
        format!("companion-pairing-activation:gate:{vault_store_id}")
    }

    pub(super) fn integrity() -> CompanionPairingCandidateFailure {
        CompanionPairingCandidateFailure::Integrity
    }
}

impl<'a> TryFrom<&'a PairingActivationCandidate> for EncodedCandidate<'a> {
    type Error = CompanionPairingCandidateFailure;

    fn try_from(candidate: &'a PairingActivationCandidate) -> Result<Self, Self::Error> {
        let activation_id = Sha256Hex::from_bytes(
            format!("{}:{}", candidate.request_id, candidate.vault_store_id).as_bytes(),
        );
        let prefix = format!("companion-pairing-activation:{activation_id}");
        let events = candidate
            .events
            .iter()
            .map(|event| {
                let row = ActivationEventRow {
                    event_id: &event.event_id,
                    bytes: event.bytes.as_ref(),
                };
                Ok((
                    format!("{prefix}:event:{}", row.event_id),
                    serde_json::to_string(&row).map_err(|_| CandidateSchema::integrity())?,
                ))
            })
            .collect::<Result<Vec<_>, Self::Error>>()?;
        let snapshot: &AuthProvidersSnapshot = (&candidate.providers).into();
        let providers =
            serde_json::to_string(snapshot).map_err(|_| CandidateSchema::integrity())?;
        Ok(Self {
            gate_key: CandidateSchema::gate_key(&candidate.vault_store_id),
            gate: ActivationGate {
                schema_version: ObjectVersion::new(1),
                request_id: &candidate.request_id,
                vault_store_id: &candidate.vault_store_id,
                application: candidate.application,
                stored_at: candidate.stored_at,
                event_count: u32::try_from(events.len())
                    .map_err(|_| CandidateSchema::integrity())?,
                event_heads: &candidate.event_heads,
                provider_count: u32::try_from(snapshot.providers.len())
                    .map_err(|_| CandidateSchema::integrity())?,
                event_payload_keys: events.iter().map(|(key, _)| key.clone()).collect(),
                provider_payload_key: format!("{prefix}:providers"),
                event_digests: events
                    .iter()
                    .map(|(_, value)| Sha256Hex::from_bytes(value.as_bytes()))
                    .collect(),
                provider_digest: Sha256Hex::from_bytes(providers.as_bytes()),
                approval: &candidate.approval,
            },
            events,
            providers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::CandidateFixture;
    use super::*;
    use nook_core::StoreId;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct GateEvidence {
        request_id: String,
        vault_store_id: StoreId,
        event_heads: Vec<nook_core::EventId>,
        event_count: usize,
        provider_count: usize,
        event_payload_keys: Vec<String>,
        provider_payload_key: String,
        event_digests: Vec<Sha256Hex>,
        provider_digest: Sha256Hex,
    }

    #[derive(Deserialize)]
    struct EventEvidence {
        event_id: EventId,
        bytes: Vec<u8>,
    }

    impl GateEvidence {
        fn assert_real_v1_payload_relationships() -> anyhow::Result<()> {
            let candidate = CandidateFixture::candidate()?;
            let encoded = EncodedCandidate::try_from(&candidate)?;
            let gate: Self = serde_json::from_str(&serde_json::to_string(&encoded.gate)?)?;
            assert_eq!(gate.request_id, candidate.request_id);
            assert_eq!(gate.vault_store_id, StoreId::parse("store_testtoken11")?);
            assert_eq!(gate.event_heads, candidate.event_heads);
            assert_eq!(gate.event_heads.len(), 1);
            assert_eq!(gate.event_count, 1);
            assert_eq!(gate.event_count, encoded.events.len());
            assert_eq!(gate.event_count, candidate.events.len());
            assert!(
                encoded
                    .gate_key
                    .starts_with("companion-pairing-activation:gate:")
            );
            assert!(
                gate.provider_payload_key
                    .starts_with("companion-pairing-activation:")
            );
            assert_eq!(gate.provider_count, 0);
            for ((_, payload), event) in encoded.events.iter().zip(&candidate.events) {
                let row: EventEvidence = serde_json::from_str(payload)?;
                assert_eq!(row.event_id, event.event_id);
                assert_eq!(row.bytes.as_slice(), event.bytes.as_ref());
            }
            for ((key, payload), (expected_key, digest)) in encoded
                .events
                .iter()
                .zip(gate.event_payload_keys.iter().zip(&gate.event_digests))
            {
                assert!(key.starts_with("companion-pairing-activation:"));
                assert_eq!(key, expected_key);
                assert_eq!(*digest, Sha256Hex::from_bytes(payload.as_bytes()));
            }
            assert_eq!(gate.provider_payload_key, encoded.gate.provider_payload_key);
            assert_eq!(
                gate.provider_digest,
                Sha256Hex::from_bytes(encoded.providers.as_bytes())
            );
            Ok(())
        }
    }

    #[test]
    fn serialized_v1_gate_commits_exact_payload_relationships() -> anyhow::Result<()> {
        GateEvidence::assert_real_v1_payload_relationships()
    }
}
