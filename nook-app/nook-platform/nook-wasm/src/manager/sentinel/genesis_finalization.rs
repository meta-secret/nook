use super::super::{CeremonyState, NookVaultManager, VaultNameState};
use super::StoredSentinelGenesisDelivery;
use crate::NookDatabase;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::SentinelDbLoadSentinelGenesisShareDelivery;
use crate::SentinelDbSaveSentinelGenesisShareDelivery;
use crate::storage::indexed_db::SentinelFinalizationJournal;
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::storage::indexed_db::StoredSentinelShareDelivery;

use crate::{NookError, NookSentinelGenesisFinalizeResult};
use nook_core::{
    SentinelGenesisOutput, SentinelGenesisPhase, SigningIdentity, VaultMetaState, VaultNameRef,
    VaultStoreIdentityRef, VaultVersionWrite,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PendingSentinelGenesisFinalization {
    store_id: String,
    vault_name: VaultNameState,
    architecture: nook_core::VaultArchitecture,
    yaml: String,
    request: nook_core::SentinelGenesisRequest,
    participants: Vec<nook_core::SentinelGenesisParticipant>,
    deliveries: Vec<nook_core::SentinelGenesisShareDelivery>,
}

impl PendingSentinelGenesisFinalization {
    pub(super) fn from_output(
        output: SentinelGenesisOutput,
        request: nook_core::SentinelGenesisRequest,
        vault_name: VaultNameState,
    ) -> Result<Self, NookError> {
        let participants = output.participants;
        let store_id = output.store_id.as_str().to_owned();
        let yaml = nook_core::VaultRecordSet::serialize_yaml_with_name_architecture(
            &output.stored_records,
            VaultStoreIdentityRef::Assigned(&store_id),
            match &vault_name {
                VaultNameState::Unnamed => VaultNameRef::Unnamed,
                VaultNameState::Named(name) => VaultNameRef::Named(name),
            },
            VaultVersionWrite::Initial,
            &output.architecture,
        )?;
        Ok(Self {
            store_id,
            vault_name,
            architecture: output.architecture,
            yaml: yaml.into_inner(),
            request,
            participants,
            deliveries: output.participant_deliveries,
        })
    }

    pub(crate) fn validate_for_storage(json: &str) -> Result<(), NookError> {
        let pending: Self = serde_json::from_str(json)
            .map_err(|_| NookError::invariant("Invalid Sentinel finalization."))?;
        let document = nook_core::VaultFormatDocument::new(&pending.yaml);
        document.validate_for_storage()?;
        let request = &pending.request;
        request.policy.validate()?;
        let expected = usize::from(u8::from(request.policy.participant_count));
        if pending.participants.len() != expected
            || pending.deliveries.len() != expected
            || pending.architecture.vault_type != nook_core::VaultType::Sentinel
            || pending.architecture != document.architecture()?
            || !matches!(document.store_id()?, nook_core::VaultStoreIdentity::Assigned(id) if id == pending.store_id)
        {
            return Err(nook_core::MultiDeviceError::InvalidSentinelGenesisPayload.into());
        }
        let mut recipients = BTreeSet::new();
        for delivery in &pending.deliveries {
            delivery.validate_for_storage(request)?;
            if delivery.store_id.as_str() != pending.store_id
                || !recipients.insert(&delivery.device_id)
            {
                return Err(nook_core::MultiDeviceError::InvalidSentinelGenesisPayload.into());
            }
        }
        for participant in &pending.participants {
            participant.validate_for(&request.session_id)?;
            if !recipients.remove(&participant.device_id)
                || !pending.deliveries.iter().any(|delivery| {
                    delivery.device_id == participant.device_id
                        && delivery.encryption_public_key == participant.encryption_public_key
                })
            {
                return Err(nook_core::MultiDeviceError::InvalidSentinelGenesisPayload.into());
            }
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn has_pending_sentinel_genesis_finalization(
        &self,
    ) -> Result<bool, crate::NookRejection> {
        Ok(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::Pending(_)
        ))
    }

    #[wasm_bindgen]
    pub async fn resume_pending_sentinel_genesis_finalization(
        &mut self,
    ) -> Result<NookSentinelGenesisFinalizeResult, crate::NookRejection> {
        let pending_json = match NookDatabase::load_sentinel_genesis_finalization_pending().await? {
            SentinelFinalizationJournal::Pending(value) => Ok(value),
            SentinelFinalizationJournal::NotPending => {
                Err(NookError::invariant("No Sentinel finalization is pending."))
            }
        }?;
        let pending: PendingSentinelGenesisFinalization = serde_json::from_str(&pending_json)
            .map_err(|error| NookError::Serialization(error.to_string()))?;
        self.complete_sentinel_genesis_finalization(pending)
            .await
            .map_err(Into::into)
    }

    /// Atomically create the complete encrypted Sentinel projection. No vault key
    /// is installed in the browser session; opening still requires quorum.
    #[wasm_bindgen]
    pub async fn finalize_sentinel_genesis(
        &mut self,
    ) -> Result<NookSentinelGenesisFinalizeResult, crate::NookRejection> {
        let pending = NookDatabase::load_sentinel_genesis_finalization_pending().await;
        if let SentinelFinalizationJournal::Pending(pending_json) =
            self.observe_sentinel_genesis_journal(pending)?
        {
            let pending: PendingSentinelGenesisFinalization =
                serde_json::from_str(&pending_json)
                    .map_err(|error| NookError::Serialization(error.to_string()))?;
            return self
                .complete_sentinel_genesis_finalization(pending)
                .await
                .map_err(Into::into);
        }

        if matches!(self.sentinel_genesis, CeremonyState::Inactive) {
            if self.sentinel_genesis_phase == SentinelGenesisPhase::AwaitingCompletionCheck {
                self.sentinel_genesis_phase = SentinelGenesisPhase::Inactive;
            }
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::SentinelGenesisInactive,
            )
            .into());
        }
        let signing = self.ensure_signing_identity().await?;
        self.issue_sentinel_genesis(
            &signing,
            #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
            IssuanceCheckpoint::Live,
        )
        .await
        .map_err(Into::into)
    }
}

impl NookVaultManager {
    pub(super) fn observe_sentinel_genesis_journal(
        &mut self,
        pending: Result<SentinelFinalizationJournal, NookError>,
    ) -> Result<SentinelFinalizationJournal, NookError> {
        let pending = pending?;
        if let SentinelFinalizationJournal::Pending(_) = pending {
            self.sentinel_genesis = CeremonyState::Inactive;
            self.sentinel_genesis_phase = SentinelGenesisPhase::AwaitingCompletionCheck;
        }
        Ok(pending)
    }

    async fn issue_sentinel_genesis(
        &mut self,
        signing: &SigningIdentity,
        #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
        checkpoint: IssuanceCheckpoint,
    ) -> Result<NookSentinelGenesisFinalizeResult, NookError> {
        let session = match mem::replace(&mut self.sentinel_genesis, CeremonyState::Inactive) {
            CeremonyState::Active(session) => session,
            CeremonyState::Inactive => {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::SentinelGenesisInactive,
                ));
            }
        };
        let genesis_request = session.request().clone();
        let ready = match session.prepare(signing.signing_key()) {
            Ok(ready) => ready,
            Err(rejected) => {
                let (session, error) = rejected.into_parts();
                self.sentinel_genesis_phase = SentinelGenesisPhase::from_session(&session);
                self.sentinel_genesis = CeremonyState::Active(session);
                return Err(error.into());
            }
        };
        // Issuance is terminal for this collecting owner, including future Drop.
        self.sentinel_genesis_phase = SentinelGenesisPhase::Inactive;
        let output = SentinelGenesisOutput::from_ready(ready)?;
        let pending = PendingSentinelGenesisFinalization::from_output(
            output,
            genesis_request,
            self.vault.vault_name.clone(),
        )?;
        let pending_json = serde_json::to_string(&pending)
            .map_err(|error| NookError::Serialization(error.to_string()))?;
        // This public/encrypted plan is the commit marker. Every subsequent
        // write is idempotent and a retry resumes this exact store/root.
        #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
        checkpoint.before_save().await;
        self.sentinel_genesis_phase = SentinelGenesisPhase::AwaitingCompletionCheck;
        NookDatabase::save_sentinel_genesis_finalization_pending(&pending_json).await?;
        #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
        checkpoint.after_save()?;
        self.complete_sentinel_genesis_finalization(pending).await
    }
}

impl NookVaultManager {
    async fn complete_sentinel_genesis_finalization(
        &mut self,
        pending: PendingSentinelGenesisFinalization,
    ) -> Result<NookSentinelGenesisFinalizeResult, NookError> {
        let format = nook_core::VaultFormatDocument::new(&pending.yaml).detect()?;
        let records = nook_core::VaultFormatDocument::new(&pending.yaml).deserialize(format)?;
        pending.architecture.validate_records(&records)?;
        let meta = VaultMetaState::from_stored_records(&records)?;

        NookDatabase::save_to_indexed_db(&pending.yaml).await?;
        self.vault.reset();
        self.vault.store_id.clone_from(&pending.store_id);
        self.vault.vault_name.clone_from(&pending.vault_name);
        self.vault.architecture = pending.architecture.clone();
        self.vault.meta = meta;
        self.vault.last_synced_content.clone_from(&pending.yaml);
        self.event_log.reset();
        self.ensure_sentinel_genesis_event(&pending.participants, &pending.deliveries)
            .await?;

        let identity = self.device_identity()?;
        let own_delivery = pending
            .deliveries
            .iter()
            .find(|delivery| delivery.device_id == *identity.app_id())
            .ok_or_else(|| {
                NookError::invariant(
                    "Sentinel genesis did not issue the initiator's encrypted share.",
                )
            })?;
        let _ = own_delivery
            .check(&nook_core::SentinelGenesisDeliveryRecipient {
                expected_request: &pending.request,
                identity: &identity,
            })
            .and_then(nook_core::CheckedSentinelGenesisDelivery::into_record)?;
        let stored_json = serde_json::to_string(&StoredSentinelGenesisDelivery {
            request: pending.request.clone(),
            delivery: own_delivery.clone(),
        })
        .map_err(|error| NookError::Serialization(error.to_string()))?;
        NookDatabase::save_sentinel_genesis_share_delivery(
            SentinelDbSaveSentinelGenesisShareDelivery {
                store_id: &pending.store_id,
                device_id: identity.app_id().as_str(),
                delivery_json: &stored_json,
            },
        )
        .await?;
        NookDatabase::clear_sentinel_genesis_finalization_pending().await?;
        self.sentinel_genesis = CeremonyState::Inactive;
        self.sentinel_genesis_phase = SentinelGenesisPhase::DeliveringShares;

        NookSentinelGenesisFinalizeResult::from_core(
            pending.store_id,
            pending.architecture,
            &pending.participants,
            &pending.deliveries,
        )
    }
}

// A narrow test checkpoint surrounds the existing journal write; production
// performs exactly the original write and completion operations.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
enum IssuanceCheckpoint {
    Live,
    BeforeSavePending,
    AfterSaveFailure,
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
impl IssuanceCheckpoint {
    async fn before_save(&self) {
        use std::future;
        if matches!(self, Self::BeforeSavePending) {
            future::pending::<()>().await;
        }
    }
    fn after_save(self) -> Result<(), NookError> {
        match self {
            Self::AfterSaveFailure => Err(NookError::Database(
                "injected failure after genesis journal persistence".to_owned(),
            )),
            Self::Live | Self::BeforeSavePending => Ok(()),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_core::{AppKey, StartSentinelGenesisArgs};
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fixture {
        manager: NookVaultManager,
        signer: SigningIdentity,
    }
    impl Fixture {
        async fn new() -> anyhow::Result<Self> {
            NookDatabase::clear_sentinel_genesis_finalization_pending().await?;
            let identity = AppKey::generate()?;
            let mut manager = NookVaultManager::new();
            manager.protect_test_identity(&identity).await?;
            let signer = manager.ensure_signing_identity().await?;
            let session = Self::args().start(&identity, &signer)?;
            manager.sentinel_genesis_phase = SentinelGenesisPhase::from_session(&session);
            manager.sentinel_genesis = CeremonyState::Active(session);
            manager.assign_vault_name("Genesis fixture");
            Ok(Self { manager, signer })
        }
        fn require_finalization_failure(
            result: Result<NookSentinelGenesisFinalizeResult, crate::NookRejection>,
        ) -> anyhow::Result<()> {
            let error = match result {
                Err(error) => error,
                Ok(_) => return Err(anyhow::anyhow!("expected finalization failure")),
            };
            assert_eq!(
                nook_core::NookFailure::from(&error),
                nook_core::NookFailure::Engine(nook_core::EngineFailure::Precondition(
                    nook_core::EnginePrecondition::SentinelGenesisInactive
                ))
            );
            Ok(())
        }
        fn reject_failed_journal_read(&mut self) -> anyhow::Result<()> {
            let result = self
                .manager
                .observe_sentinel_genesis_journal(Err(NookError::Database(
                    "injected journal read failure".to_owned(),
                )));
            match result {
                Err(NookError::Database(message)) => {
                    assert_eq!(message, "injected journal read failure");
                    Ok(())
                }
                Err(error) => Err(error.into()),
                Ok(_) => Err(anyhow::anyhow!("failed read must not become absence")),
            }
        }
        fn args() -> StartSentinelGenesisArgs {
            StartSentinelGenesisArgs {
                label: "Owner".to_owned(),
                participant_count: 2.into(),
                threshold: 2.into(),
            }
        }
        fn complete_roster(&mut self) -> anyhow::Result<()> {
            let session =
                match mem::replace(&mut self.manager.sentinel_genesis, CeremonyState::Inactive) {
                    CeremonyState::Active(session) => session,
                    CeremonyState::Inactive => {
                        return Err(anyhow::anyhow!("fixture session missing"));
                    }
                };
            let peer = AppKey::generate()?;
            let peer_signer = SigningIdentity::generate()?.0;
            let response = session
                .request()
                .prepare_response(nook_core::SentinelGenesisResponder {
                    identity: &peer,
                    signing_key: peer_signer.signing_key(),
                    label: "Peer".to_owned(),
                })
                .and_then(nook_core::CheckedSentinelGenesisResponse::sign)?;
            let session = session.collect(response)?;
            self.manager.sentinel_genesis_phase = SentinelGenesisPhase::from_session(&session);
            self.manager.sentinel_genesis = CeremonyState::Active(session);
            Ok(())
        }
        fn assert_consumed(&self, phase: SentinelGenesisPhase) {
            assert!(matches!(
                self.manager.sentinel_genesis,
                CeremonyState::Inactive
            ));
            assert_eq!(self.manager.sentinel_genesis_status().phase(), phase);
            assert!(!self.manager.vault.crypto.is_unlocked());
        }
    }

    #[wasm_bindgen_test]
    async fn journal_read_error_preserves_collector_and_completion_uncertainty()
    -> anyhow::Result<()> {
        let mut fixture = Fixture::new().await?;
        let request = fixture
            .manager
            .sentinel_genesis_request_json()
            .map_err(|_| anyhow::anyhow!("initial ceremony request unavailable"))?;
        fixture.reject_failed_journal_read()?;
        assert_eq!(
            fixture
                .manager
                .sentinel_genesis_request_json()
                .map_err(|_| anyhow::anyhow!("retained ceremony request unavailable"))?,
            request
        );
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::CollectingParticipants
        );
        fixture.manager.sentinel_genesis = CeremonyState::Inactive;
        fixture.manager.sentinel_genesis_phase = SentinelGenesisPhase::AwaitingCompletionCheck;
        fixture.reject_failed_journal_read()?;
        fixture.assert_consumed(SentinelGenesisPhase::AwaitingCompletionCheck);
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn confirmed_journal_absence_allows_only_a_new_explicit_start() -> anyhow::Result<()> {
        let mut fixture = Fixture::new().await?;
        fixture.manager.sentinel_genesis = CeremonyState::Inactive;
        fixture.manager.sentinel_genesis_phase = SentinelGenesisPhase::AwaitingCompletionCheck;
        Fixture::require_finalization_failure(fixture.manager.finalize_sentinel_genesis().await)?;
        fixture.assert_consumed(SentinelGenesisPhase::Inactive);
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        fixture
            .manager
            .start_sentinel_genesis(&Fixture::args().into_ts()?)
            .await
            .map_err(|_| anyhow::anyhow!("explicit start after confirmed absence failed"))?;
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::CollectingParticipants
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn preparation_rejection_preserves_session_and_phase() -> anyhow::Result<()> {
        let mut fixture = Fixture::new().await?;
        let wrong = SigningIdentity::generate()?.0;
        assert!(
            fixture
                .manager
                .issue_sentinel_genesis(&wrong, IssuanceCheckpoint::Live)
                .await
                .is_err()
        );
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::CollectingParticipants
        );
        fixture.complete_roster()?;
        assert!(
            fixture
                .manager
                .issue_sentinel_genesis(&wrong, IssuanceCheckpoint::Live)
                .await
                .is_err()
        );
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::ReadyToFinalize
        );
        assert!(matches!(
            fixture.manager.sentinel_genesis,
            CeremonyState::Active(_)
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn dropping_issued_future_cannot_restore_the_roster() -> anyhow::Result<()> {
        let mut fixture = Fixture::new().await?;
        fixture.complete_roster()?;
        let mut future = Box::pin(
            fixture
                .manager
                .issue_sentinel_genesis(&fixture.signer, IssuanceCheckpoint::BeforeSavePending),
        );
        assert!(matches!(
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));
        drop(future);
        fixture.assert_consumed(SentinelGenesisPhase::Inactive);
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        assert!(
            fixture
                .manager
                .issue_sentinel_genesis(&fixture.signer, IssuanceCheckpoint::Live)
                .await
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn uncertain_write_keeps_exact_output_blocks_start_and_resumes() -> anyhow::Result<()> {
        let mut fixture = Fixture::new().await?;
        fixture.complete_roster()?;
        let failed = fixture
            .manager
            .issue_sentinel_genesis(&fixture.signer, IssuanceCheckpoint::AfterSaveFailure)
            .await;
        assert!(
            matches!(failed, Err(NookError::Database(reason)) if reason == "injected failure after genesis journal persistence")
        );
        fixture.assert_consumed(SentinelGenesisPhase::AwaitingCompletionCheck);
        let journal = match NookDatabase::load_sentinel_genesis_finalization_pending().await? {
            SentinelFinalizationJournal::Pending(value) => Ok(value),
            SentinelFinalizationJournal::NotPending => {
                Err(anyhow::anyhow!("issued output must remain durable"))
            }
        }?;
        let pending: PendingSentinelGenesisFinalization = serde_json::from_str(&journal)?;
        let stale = Fixture::args().start(&fixture.manager.device_identity()?, &fixture.signer)?;
        fixture.manager.sentinel_genesis = CeremonyState::Active(stale);
        fixture.manager.sentinel_genesis_phase = SentinelGenesisPhase::CollectingParticipants;
        assert!(
            fixture
                .manager
                .start_sentinel_genesis(&Fixture::args().into_ts()?)
                .await
                .is_err()
        );
        fixture.assert_consumed(SentinelGenesisPhase::AwaitingCompletionCheck);
        let mut reloaded = NookVaultManager::new();
        assert!(
            reloaded
                .start_sentinel_genesis(&Fixture::args().into_ts()?)
                .await
                .is_err()
        );
        assert_eq!(
            reloaded.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::AwaitingCompletionCheck
        );
        assert_eq!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::Pending(journal)
        );
        // There is no collecting capability: this public entry must read the journal.
        let result = fixture
            .manager
            .finalize_sentinel_genesis()
            .await
            .map_err(|_| anyhow::anyhow!("durable genesis completion failed"))?;
        assert_eq!(result.store_id(), pending.store_id);
        assert_eq!(fixture.manager.vault.store_id, pending.store_id);
        let expected = nook_core::VaultFormatDocument::new(&pending.yaml)
            .deserialize(nook_core::VaultFormatDocument::new(&pending.yaml).detect()?)?;
        let actual = fixture.manager.stored_records_snapshot();
        assert_eq!(actual.len(), expected.len());
        assert!(expected.iter().all(|record| actual.contains(record)));
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::DeliveringShares
        );
        assert!(!fixture.manager.vault.crypto.is_unlocked());
        assert!(matches!(
            NookDatabase::load_sentinel_genesis_finalization_pending().await?,
            SentinelFinalizationJournal::NotPending
        ));
        Fixture::require_finalization_failure(fixture.manager.finalize_sentinel_genesis().await)?;
        assert_eq!(
            fixture.manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::DeliveringShares
        );
        NookDatabase::clear_local_event_store(&pending.store_id).await?;
        let stored = match NookDatabase::load_sentinel_genesis_share_delivery(
            SentinelDbLoadSentinelGenesisShareDelivery {
                store_id: &pending.store_id,
                device_id: fixture.manager.device_identity()?.app_id().as_str(),
            },
        )
        .await?
        {
            StoredSentinelShareDelivery::Delivered(value) => Ok(value),
            StoredSentinelShareDelivery::NotDelivered => {
                Err(anyhow::anyhow!("own delivery missing"))
            }
        }?;
        let stored: StoredSentinelGenesisDelivery = serde_json::from_str(&stored)?;
        assert_eq!(stored.request, pending.request);
        assert!(pending.deliveries.contains(&stored.delivery));
        Ok(())
    }
}
