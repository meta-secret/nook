#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Atomic core integration for provider-independent Sentinel genesis.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    MemberLabel, MultiDeviceError, SentinelConfiguration, VaultFormatError, VaultOperation,
};
use nook_auth2::SentinelPayloadError;

use crate::{
    AppKey, DeviceMode, ReadySentinelGenesis, ReplicationType, SentinelGenesisReadiness,
    SentinelGenesisSession, SentinelGenesisShareDelivery, SentinelParticipantCount, SentinelPolicy,
    SentinelThreshold, SigningIdentity, StoredSecretRecord, VaultArchitecture, VaultType,
};
#[cfg(test)]
use crate::{
    CheckedSentinelGenesisResponse, IsoTimestamp, SentinelGenesisResponder,
    VaultMetaOperationApplier, VaultMetaOperationRequest,
};
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// Typed command for starting a Sentinel genesis ceremony.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct StartSentinelGenesisArgs {
    pub label: String,
    #[tsify(type = "number")]
    pub participant_count: SentinelParticipantCount,
    #[tsify(type = "number")]
    pub threshold: SentinelThreshold,
}

/// Portable Sentinel setup phase shared by every host.
/// Explicit values preserve the published WebAssembly discriminants.
///
/// Hosts may separately track request-in-flight state while a transition is
/// being performed; that transient UI state is not a genesis phase.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentinelGenesisPhase {
    Inactive = 0,
    CollectingParticipants = 1,
    ReadyToFinalize = 2,
    DeliveringShares = 3,
    Complete = 4,
    AwaitingCompletionCheck = 5,
}

impl From<&SentinelGenesisSession> for SentinelGenesisPhase {
    fn from(session: &SentinelGenesisSession) -> Self {
        match session.readiness() {
            SentinelGenesisReadiness::Complete => SentinelGenesisPhase::ReadyToFinalize,
            SentinelGenesisReadiness::Collecting => SentinelGenesisPhase::CollectingParticipants,
        }
    }
}

impl From<SentinelGenesisPhase> for keys::LoginKey {
    fn from(phase: SentinelGenesisPhase) -> Self {
        match phase {
            SentinelGenesisPhase::Inactive => Self::SentinelGenesisPhaseInactive,
            SentinelGenesisPhase::CollectingParticipants => {
                Self::SentinelGenesisPhaseCollectingParticipants
            }
            SentinelGenesisPhase::ReadyToFinalize => Self::SentinelGenesisPhaseReadyToFinalize,
            SentinelGenesisPhase::DeliveringShares => Self::SentinelGenesisPhaseDeliveringShares,
            SentinelGenesisPhase::Complete => Self::SentinelGenesisPhaseComplete,
            SentinelGenesisPhase::AwaitingCompletionCheck => {
                Self::SentinelGenesisPhaseAwaitingCompletionCheck
            }
        }
    }
}

impl SentinelGenesisPhase {
    pub const fn complete_delivery(self) -> Result<Self, SentinelDeliveryNotPending> {
        if matches!(self, Self::DeliveringShares) {
            Ok(Self::Complete)
        } else {
            Err(SentinelDeliveryNotPending)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Sentinel share delivery is not awaiting completion.")]
pub struct SentinelDeliveryNotPending;

/// Complete, persistable Sentinel genesis result. It contains no full-key device
/// envelope. `keys` are intentionally not exposed here; callers open the new
/// vault through the same threshold-share ceremony used after reload/import.
pub struct SentinelGenesisOutput {
    pub store_id: crate::StoreId,
    pub architecture: VaultArchitecture,
    pub stored_records: Vec<StoredSecretRecord>,
    pub participant_deliveries: Vec<SentinelGenesisShareDelivery>,
    pub participants: Vec<crate::SentinelGenesisParticipant>,
}

impl StartSentinelGenesisArgs {
    pub fn start(
        self,
        identity: &AppKey,
        signing: &SigningIdentity,
    ) -> Result<SentinelGenesisSession, crate::MultiDeviceError> {
        SentinelGenesisSession::start(
            identity,
            signing.signing_key(),
            self.participant_count,
            self.threshold,
            self.label,
        )
    }
}

/// Complete public genesis operations for an event-log root. Member
/// enrollment and encrypted shares are emitted together so event-only
/// materialization never loses the Sentinel roster.
impl From<&SentinelGenesisOutput> for Vec<VaultOperation> {
    fn from(output: &SentinelGenesisOutput) -> Self {
        let mut operations = output
            .participants
            .iter()
            .map(|participant| VaultOperation::SentinelParticipantEnrolled {
                device_id: participant.device_id.clone(),
                encryption_public_key: participant.encryption_public_key.clone(),
                signing_public_key: participant.signing_public_key.clone(),
                label: MemberLabel::from(participant.label.clone()),
            })
            .collect::<Vec<_>>();
        operations.push(VaultOperation::SentinelSharesIssued {
            shares: output
                .participant_deliveries
                .iter()
                .map(|delivery| crate::SentinelShareIssuedPayload {
                    device_id: delivery.device_id.clone(),
                    version: delivery.share.version,
                    threshold: delivery.share.threshold,
                    required_participants: delivery.share.required_participants,
                    share_index: delivery.share.share_index,
                    ciphertext: delivery.share.ciphertext.clone(),
                })
                .collect(),
        });
        operations
    }
}

impl SentinelGenesisOutput {
    /// Generate keys, encrypted member rows, and the complete encrypted share set
    /// as one result after all `N` signed participant responses are verified.
    pub fn from_ready(
        ready: ReadySentinelGenesis<'_>,
    ) -> crate::VaultResult<SentinelGenesisOutput> {
        let store_id = crate::StoreId::generate()?;
        let issued = ready.issue(&store_id)?;
        let policy = issued
            .deliveries
            .first()
            .map(|delivery| delivery.policy)
            .ok_or(MultiDeviceError::InvalidSentinelGenesisPayload(
                SentinelPayloadError::Invalid,
            ))?;
        let stored_records = issued.records;
        let architecture = VaultArchitecture {
            device_mode: DeviceMode::Standard,
            vault_type: VaultType::Sentinel,
            // Replication starts personal until a provider is configured.
            replication_type: ReplicationType::Personal,
            sentinel: SentinelConfiguration::Enabled(SentinelPolicy {
                threshold: policy.threshold,
                required_participants: policy.participant_count,
                ready_participants: policy.participant_count,
            }),
        };
        architecture
            .validate_records(&stored_records)
            .map_err(VaultFormatError::from)?;
        Ok(SentinelGenesisOutput {
            store_id,
            architecture,
            stored_records,
            participants: issued.participants,
            participant_deliveries: issued.deliveries,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::VaultMetaState;

    use super::*;
    use crate::{SentinelGenesisParticipantResponse, VaultMetaRecord};

    #[test]
    fn appended_completion_phase_preserves_public_discriminants() {
        for (phase, discriminant) in [
            (SentinelGenesisPhase::Inactive, 0),
            (SentinelGenesisPhase::CollectingParticipants, 1),
            (SentinelGenesisPhase::ReadyToFinalize, 2),
            (SentinelGenesisPhase::DeliveringShares, 3),
            (SentinelGenesisPhase::Complete, 4),
            (SentinelGenesisPhase::AwaitingCompletionCheck, 5),
        ] {
            assert_eq!(phase as u32, discriminant);
        }
    }

    #[test]
    fn start_args_preserve_numeric_json() -> anyhow::Result<()> {
        let encoded = r#"{"label":"Owner","participantCount":3,"threshold":2}"#;
        let args = serde_json::from_str::<StartSentinelGenesisArgs>(encoded)?;
        assert_eq!(serde_json::to_string(&args)?, encoded);
        Ok(())
    }

    #[test]
    fn core_finalization_has_no_full_key_envelope() -> crate::VaultResult<()> {
        assert_eq!(
            keys::LoginKey::from(SentinelGenesisPhase::CollectingParticipants),
            keys::LoginKey::SentinelGenesisPhaseCollectingParticipants
        );
        assert_eq!(
            SentinelGenesisPhase::DeliveringShares.complete_delivery(),
            Ok(SentinelGenesisPhase::Complete)
        );
        assert_eq!(
            SentinelGenesisPhase::ReadyToFinalize.complete_delivery(),
            Err(SentinelDeliveryNotPending)
        );
        let owner = AppKey::generate();
        let (owner_signing, _) = SigningIdentity::generate()?;
        let session = StartSentinelGenesisArgs {
            label: "Owner".to_owned(),
            participant_count: 2.into(),
            threshold: 2.into(),
        }
        .start(&owner, &owner_signing)?;
        assert_eq!(
            SentinelGenesisPhase::from(&session),
            SentinelGenesisPhase::CollectingParticipants
        );
        let peer = AppKey::generate();
        let (peer_signing, _) = SigningIdentity::generate()?;
        let response: SentinelGenesisParticipantResponse = session
            .request()
            .prepare_response(SentinelGenesisResponder {
                identity: &peer,
                signing_key: peer_signing.signing_key(),
                label: "Peer".to_owned(),
            })
            .and_then(CheckedSentinelGenesisResponse::sign)?;
        let session = session.collect(response).map_err(|rejected| {
            let (_, error) = <(_, _)>::from(rejected);
            error
        })?;
        assert_eq!(
            SentinelGenesisPhase::from(&session),
            SentinelGenesisPhase::ReadyToFinalize
        );
        let output = SentinelGenesisOutput::from_ready(
            session
                .prepare(owner_signing.signing_key())
                .map_err(|rejected| {
                    let (_, error) = <(_, _)>::from(rejected);
                    error
                })?,
        )?;
        assert_eq!(output.participant_deliveries.len(), 2);
        let operations = Vec::from(&output);
        assert_eq!(operations.len(), 3);
        let mut materialized = VaultMetaState::default();
        let requested_at = IsoTimestamp::parse("2026-07-09T00:00:00Z")?;
        for operation in &operations {
            VaultMetaOperationApplier::from(&mut materialized).apply(
                &VaultMetaOperationRequest {
                    operation,
                    requested_at: &requested_at,
                },
            )?;
        }
        assert_eq!(materialized.sentinel_participants.len(), 2);
        assert_eq!(materialized.sentinel_shares.len(), 2);
        for record in &output.stored_records {
            assert!(!matches!(
                VaultMetaRecord::try_from(record)?,
                VaultMetaRecord::Auth(..)
            ));
        }
        output
            .architecture
            .validate_records(&output.stored_records)
            .map_err(VaultFormatError::from)?;
        Ok(())
    }
}
