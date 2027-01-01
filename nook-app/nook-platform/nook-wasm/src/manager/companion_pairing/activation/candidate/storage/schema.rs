//! Write-only V1 schema for inert activation candidate publication.

use super::super::{CompanionPairingCandidateFailure, PairingActivationCandidate};
use nook_app_common::ObjectVersion;
use nook_companion_core::{CompanionPairingApproval, CompanionPairingEpochMilliseconds};
use nook_core::{EventId, ProviderRows, Sha256Hex, StoreId, VaultApplication};
use serde::Serialize;

#[derive(Serialize)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
#[serde(transparent)]
pub(super) struct ActivationKey(String);

#[derive(Serialize)]
#[serde(transparent)]
pub(super) struct ActivationPayload(String);

impl From<&ActivationPayload> for Sha256Hex {
    fn from(ActivationPayload(json): &ActivationPayload) -> Self {
        Self::from_bytes(json.as_bytes())
    }
}

pub(super) struct ActivationWrite {
    pub(super) key: ActivationKey,
    pub(super) value: ActivationPayload,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct ActivationGate<'a> {
    schema_version: ObjectVersion,
    request_id: &'a str,
    vault_store_id: &'a StoreId,
    application: VaultApplication,
    stored_at: CompanionPairingEpochMilliseconds,
    event_count: u32,
    event_heads: &'a [EventId],
    provider_count: u32,
    event_payload_keys: Vec<&'a ActivationKey>,
    provider_payload_key: &'a ActivationKey,
    event_digests: Vec<Sha256Hex>,
    provider_digest: Sha256Hex,
    approval: &'a CompanionPairingApproval,
}

pub(super) struct EncodedCandidate {
    pub(super) gate: ActivationWrite,
    pub(super) events: Vec<ActivationWrite>,
    pub(super) provider: ActivationWrite,
}

impl TryFrom<&PairingActivationCandidate> for EncodedCandidate {
    type Error = CompanionPairingCandidateFailure;

    fn try_from(candidate: &PairingActivationCandidate) -> Result<Self, Self::Error> {
        let activation_id = Sha256Hex::from_bytes(
            format!("{}:{}", candidate.request_id, candidate.vault_store_id).as_bytes(),
        );
        let prefix = format!("companion-pairing-activation:{activation_id}");
        let events = candidate
            .events
            .iter()
            .map(|event| {
                let row = event.bytes.storage_row(&event.event_id);
                Ok(ActivationWrite {
                    key: ActivationKey(format!("{prefix}:event:{}", event.event_id)),
                    value: ActivationPayload(
                        serde_json::to_string(&row).map_err(|_| Self::Error::Integrity)?,
                    ),
                })
            })
            .collect::<Result<Vec<_>, Self::Error>>()?;
        let rows = ProviderRows::from(&candidate.providers);
        let provider = ActivationWrite {
            key: ActivationKey(format!("{prefix}:providers")),
            value: ActivationPayload(
                serde_json::to_string(&candidate.providers).map_err(|_| Self::Error::Integrity)?,
            ),
        };
        let gate = ActivationGate {
            schema_version: ObjectVersion::new(1),
            request_id: &candidate.request_id,
            vault_store_id: &candidate.vault_store_id,
            application: candidate.application,
            stored_at: candidate.stored_at,
            event_count: u32::try_from(events.len()).map_err(|_| Self::Error::Integrity)?,
            event_heads: &candidate.event_heads,
            provider_count: u32::try_from(rows.providers.len())
                .map_err(|_| Self::Error::Integrity)?,
            event_payload_keys: events.iter().map(|write| &write.key).collect(),
            provider_payload_key: &provider.key,
            event_digests: events
                .iter()
                .map(|write| Sha256Hex::from(&write.value))
                .collect(),
            provider_digest: Sha256Hex::from(&provider.value),
            approval: &candidate.approval,
        };
        Ok(Self {
            gate: ActivationWrite {
                key: ActivationKey(format!(
                    "companion-pairing-activation:gate:{}",
                    candidate.vault_store_id
                )),
                value: ActivationPayload(
                    serde_json::to_string(&gate).map_err(|_| Self::Error::Integrity)?,
                ),
            },
            events,
            provider,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::CandidateFixture;
    use super::super::PairingActivationStorageAdmission;
    use super::*;
    use crate::manager::companion_pairing::activation::tests::ActivationFixture;
    use nook_core::{AuthProvidersSnapshot, EventStorageBytes, RecipientEnvelopes, StoreId};
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct GateEvidence {
        schema_version: ObjectVersion,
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

    impl TryFrom<&ActivationPayload> for GateEvidence {
        type Error = serde_json::Error;

        fn try_from(ActivationPayload(json): &ActivationPayload) -> Result<Self, Self::Error> {
            serde_json::from_str(json)
        }
    }

    impl TryFrom<&ActivationPayload> for EventEvidence {
        type Error = serde_json::Error;

        fn try_from(ActivationPayload(json): &ActivationPayload) -> Result<Self, Self::Error> {
            serde_json::from_str(json)
        }
    }

    impl TryFrom<&ActivationPayload> for AuthProvidersSnapshot {
        type Error = serde_json::Error;

        fn try_from(ActivationPayload(json): &ActivationPayload) -> Result<Self, Self::Error> {
            serde_json::from_str(json)
        }
    }

    impl GateEvidence {
        fn assert_real_v1_payload_relationships() -> anyhow::Result<()> {
            let candidate = CandidateFixture::candidate()?;
            let encoded = EncodedCandidate::try_from(&candidate)?;
            let gate = Self::try_from(&encoded.gate.value)?;
            assert_eq!(gate.schema_version, ObjectVersion::new(1));
            assert_eq!(gate.request_id, candidate.request_id);
            assert_eq!(gate.vault_store_id, StoreId::parse("store_testtoken11")?);
            assert_eq!(gate.event_heads, candidate.event_heads);
            assert_eq!(gate.event_heads.len(), 1);
            assert_eq!(gate.event_count, 1);
            assert_eq!(gate.event_count, encoded.events.len());
            assert_eq!(gate.event_count, candidate.events.len());
            assert_eq!(
                encoded.gate.key,
                ActivationKey("companion-pairing-activation:gate:store_testtoken11".to_owned())
            );
            assert!(
                gate.provider_payload_key
                    .starts_with("companion-pairing-activation:")
            );
            assert_eq!(gate.provider_count, 0);
            assert_eq!(gate.event_payload_keys.len(), gate.event_count);
            assert_eq!(gate.event_digests.len(), gate.event_count);
            for (write, event) in encoded.events.iter().zip(&candidate.events) {
                let row = EventEvidence::try_from(&write.value)?;
                assert_eq!(row.event_id, event.event_id);
                assert_eq!(EventStorageBytes::from(row.bytes), event.bytes);
            }
            for (write, (expected_key, digest)) in encoded
                .events
                .iter()
                .zip(gate.event_payload_keys.into_iter().zip(&gate.event_digests))
            {
                assert!(expected_key.starts_with("companion-pairing-activation:"));
                assert_eq!(write.key, ActivationKey(expected_key));
                assert_eq!(*digest, Sha256Hex::from(&write.value));
            }
            assert_eq!(
                ActivationKey(gate.provider_payload_key),
                encoded.provider.key
            );
            assert_eq!(
                gate.provider_digest,
                Sha256Hex::from(&encoded.provider.value)
            );
            Ok(())
        }
    }

    #[test]
    fn serialized_v1_gate_commits_exact_payload_relationships() -> anyhow::Result<()> {
        GateEvidence::assert_real_v1_payload_relationships()
    }

    #[test]
    fn serialized_provider_payload_authenticates_for_the_approved_recipient() -> anyhow::Result<()>
    {
        let fixture = CandidateFixture::with_sealed_provider()?
            .into_commit_fixture(ActivationFixture::epoch("160")?)?;
        let admission = PairingActivationStorageAdmission {
            candidate: fixture.candidate,
            envelopes: fixture.envelopes,
            manager: &fixture.manager,
        };
        admission.validate_effect(ActivationFixture::epoch("161")?)?;
        let encoded = EncodedCandidate::try_from(&admission.candidate)?;
        let gate = GateEvidence::try_from(&encoded.gate.value)?;
        assert_eq!(gate.provider_count, 1);
        let snapshot = AuthProvidersSnapshot::try_from(&encoded.provider.value)?;
        assert_eq!(snapshot.providers.len(), gate.provider_count);
        assert_eq!(
            admission.candidate.approval.provider_manifest_digest,
            snapshot.companion_pairing_manifest_digest()?
        );
        let envelopes = RecipientEnvelopes::try_from(snapshot)
            .map_err(|_| anyhow::anyhow!("pairing wrote an unsealed credential"))?;
        envelopes.authenticate_for(&fixture.manager.device_identity()?)?;
        Ok(())
    }
}
