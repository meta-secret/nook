//! Atomic storage for inert candidates; the gate is the only publication point.

use super::{
    ActivationClock, CompanionPairingCandidateFailure, PairingActivationCandidate,
    PairingActivationStorageAdmission,
};
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
use crate::ExtensionPairingDatabase;
use crate::NookDatabase;

use rexie::TransactionMode;

mod schema;
use schema::{ActivationKey, ActivationWrite, EncodedCandidate};

const VAULT_STORE: &str = "vault";

pub(super) struct PairingActivationCommit<'a> {
    pub(super) admission: PairingActivationStorageAdmission<'a>,
    pub(super) clock: &'a dyn ActivationClock,
}

pub(super) struct StoredPairingActivationCandidate {
    _candidate: PairingActivationCandidate,
}

struct AdmittedActivation<'a> {
    writable: WritableActivationTransaction,
    encoded: EncodedCandidate,
    commit: PairingActivationCommit<'a>,
}

struct StagedActivation<'a> {
    writable: WritableActivationTransaction,
    gate: ActivationWrite,
    commit: PairingActivationCommit<'a>,
}

enum ActivationGatePresence {
    Uncommitted,
    Committed,
}

struct ActivationGateRead<'a> {
    store: &'a rexie::Store,
    key: &'a ActivationKey,
}

struct WritableActivationTransaction {
    transaction: rexie::Transaction,
    store: rexie::Store,
}

impl WritableActivationTransaction {
    async fn write(self, write: ActivationWrite) -> Result<Self, CompanionPairingCandidateFailure> {
        match write.put(&self.store).await {
            Ok(()) => Ok(self),
            Err(failure) => Err(self.abort(failure).await),
        }
    }

    async fn abort(
        self,
        failure: CompanionPairingCandidateFailure,
    ) -> CompanionPairingCandidateFailure {
        self.transaction
            .abort()
            .await
            .map_or(CompanionPairingCandidateFailure::Storage, |()| failure)
    }

    async fn done(self) -> Result<(), CompanionPairingCandidateFailure> {
        self.transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|_| CompanionPairingCandidateFailure::Storage)
    }
}

impl ActivationGateRead<'_> {
    async fn observe(self) -> Result<ActivationGatePresence, CompanionPairingCandidateFailure> {
        let key = serde_wasm_bindgen::to_value(self.key)
            .map_err(|_| CompanionPairingCandidateFailure::Integrity)?;
        match self
            .store
            .get(key)
            .await
            .map_err(|_| CompanionPairingCandidateFailure::Storage)?
        {
            None => Ok(ActivationGatePresence::Uncommitted),
            Some(value) => {
                let _: String = serde_wasm_bindgen::from_value(value)
                    .map_err(|_| CompanionPairingCandidateFailure::Integrity)?;
                Ok(ActivationGatePresence::Committed)
            }
        }
    }
}

impl ActivationWrite {
    async fn put(self, store: &rexie::Store) -> Result<(), CompanionPairingCandidateFailure> {
        let key = serde_wasm_bindgen::to_value(&self.key)
            .map_err(|_| CompanionPairingCandidateFailure::Integrity)?;
        let value = serde_wasm_bindgen::to_value(&self.value)
            .map_err(|_| CompanionPairingCandidateFailure::Integrity)?;
        store
            .put(&value, Some(&key))
            .await
            .map(|_| ())
            .map_err(|_| CompanionPairingCandidateFailure::Storage)
    }
}

impl<'a> PairingActivationCommit<'a> {
    pub(super) async fn commit(
        self,
    ) -> Result<StoredPairingActivationCandidate, CompanionPairingCandidateFailure> {
        self.admit().await?.write_payloads().await?.publish().await
    }

    async fn admit(self) -> Result<AdmittedActivation<'a>, CompanionPairingCandidateFailure> {
        let encoded = EncodedCandidate::try_from(&self.admission.candidate)?;
        let connection = NookDatabase::open_nook_database()
            .await
            .map_err(|_| CompanionPairingCandidateFailure::Storage)?;
        let transaction = connection
            .transaction(&[VAULT_STORE], TransactionMode::ReadWrite)
            .map_err(|_| CompanionPairingCandidateFailure::Storage)?;
        let store = transaction
            .store(VAULT_STORE)
            .map_err(|_| CompanionPairingCandidateFailure::Storage)?;
        let gate = ActivationGateRead {
            store: &store,
            key: &encoded.gate.key,
        };
        match gate.observe().await? {
            ActivationGatePresence::Committed => Err(CompanionPairingCandidateFailure::Replay),
            ActivationGatePresence::Uncommitted => {
                self.admission
                    .validate_effect(self.clock.observe()?.epoch)?;
                Ok(AdmittedActivation {
                    writable: WritableActivationTransaction { transaction, store },
                    encoded,
                    commit: self,
                })
            }
        }
    }

    async fn require_fresh(
        &self,
        writable: WritableActivationTransaction,
    ) -> Result<WritableActivationTransaction, CompanionPairingCandidateFailure> {
        let observed = self
            .clock
            .observe()
            .and_then(|observation| self.admission.validate_expiry(observation.epoch));
        match observed {
            Ok(()) => Ok(writable),
            Err(failure) => Err(writable.abort(failure).await),
        }
    }
}

impl<'a> AdmittedActivation<'a> {
    async fn write_payloads(
        self,
    ) -> Result<StagedActivation<'a>, CompanionPairingCandidateFailure> {
        let Self {
            mut writable,
            encoded,
            commit,
        } = self;
        for event in encoded.events {
            writable = writable.write(event).await?;
        }
        writable = writable.write(encoded.provider).await?;
        Ok(StagedActivation {
            writable,
            gate: encoded.gate,
            commit,
        })
    }
}

impl StagedActivation<'_> {
    async fn publish(
        self,
    ) -> Result<StoredPairingActivationCandidate, CompanionPairingCandidateFailure> {
        let writable = self.commit.require_fresh(self.writable).await?;
        let writable = writable.write(self.gate).await?;
        self.commit.require_fresh(writable).await?.done().await?;
        Ok(StoredPairingActivationCandidate {
            _candidate: self.commit.admission.candidate,
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::super::tests::{CandidateCommitFixture, CandidateFixture, DeterministicClock};
    use super::super::{
        BrowserActivationClock, NookCompanionPairingCandidateFailure,
        NookCompanionPairingCandidateOutcome, NookCompanionPairingCandidateOutcomeState,
    };
    use super::*;
    use crate::{NookError, manager::companion_pairing::activation::tests::ActivationFixture};
    use rexie::TransactionMode;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    struct BrowserStorageFixture;

    impl BrowserStorageFixture {
        fn candidate() -> Result<CandidateCommitFixture, NookError> {
            let mut fixture = Self::expiring_candidate()?;
            fixture.candidate.approval.request.expires_at =
                serde_json::from_str("9007199254740991")
                    .map_err(|error| NookError::Database(error.to_string()))?;
            Ok(fixture)
        }

        fn expiring_candidate() -> Result<CandidateCommitFixture, NookError> {
            CandidateFixture::new()
                .map_err(|error| NookError::Database(error.to_string()))?
                .into_commit_fixture(Self::epoch("160")?)
                .map_err(|failure| NookError::Database(failure.to_string()))
        }

        fn epoch(
            value: &str,
        ) -> Result<nook_companion_core::CompanionPairingEpochMilliseconds, NookError> {
            ActivationFixture::epoch(value).map_err(|error| NookError::Database(error.to_string()))
        }

        async fn commit(
            fixture: CandidateCommitFixture,
        ) -> Result<StoredPairingActivationCandidate, CompanionPairingCandidateFailure> {
            let clock = BrowserActivationClock;
            PairingActivationCommit {
                admission: PairingActivationStorageAdmission {
                    candidate: fixture.candidate,
                    envelopes: fixture.envelopes,
                    manager: &fixture.manager,
                },
                clock: &clock,
            }
            .commit()
            .await
        }

        async fn activation_keys() -> Result<Vec<String>, NookError> {
            let connection = NookDatabase::open_nook_database().await?;
            let transaction = connection
                .transaction(&[VAULT_STORE], TransactionMode::ReadOnly)
                .map_err(|error| NookError::Database(format!("test transaction: {error:?}")))?;
            let vault = transaction
                .store(VAULT_STORE)
                .map_err(|error| NookError::Database(format!("test store: {error:?}")))?;
            let keys = vault
                .get_all_keys(None, None)
                .await
                .map_err(|error| NookError::Database(format!("test key scan: {error:?}")))?
                .into_iter()
                .map(serde_wasm_bindgen::from_value)
                .collect::<Result<Vec<String>, _>>()
                .map_err(|error| NookError::Database(format!("test key decode: {error}")))?;
            transaction
                .done()
                .await
                .map_err(|error| NookError::Database(format!("test read: {error:?}")))?;
            assert!(
                keys.iter()
                    .all(|key| key.starts_with("companion-pairing-activation:"))
            );
            Ok(keys)
        }

        async fn authoritative_events_exclude_candidates() -> Result<(), NookError> {
            let connection = NookDatabase::open_nook_database().await?;
            let transaction = connection
                .transaction(&["events"], TransactionMode::ReadOnly)
                .map_err(|error| NookError::Database(format!("test transaction: {error:?}")))?;
            let events = transaction
                .store("events")
                .map_err(|error| NookError::Database(format!("test store: {error:?}")))?;
            for key in events
                .get_all_keys(None, None)
                .await
                .map_err(|error| NookError::Database(format!("test key scan: {error:?}")))?
            {
                let key: String = serde_wasm_bindgen::from_value(key)
                    .map_err(|error| NookError::Database(format!("test key decode: {error}")))?;
                assert!(!key.starts_with("companion-pairing-activation:"));
            }
            transaction
                .done()
                .await
                .map_err(|error| NookError::Database(format!("test read: {error:?}")))?;
            Ok(())
        }

        async fn commit_and_replay_remain_inert() -> Result<(), NookError> {
            NookDatabase::clear_vault_db().await?;
            let authoritative_before = ExtensionPairingDatabase::read_all().await?;
            let fixture = Self::candidate()?;
            let expected_writes = fixture.candidate.events.len() + 2;
            let committed = Self::commit(fixture)
                .await
                .map_err(|failure| NookError::Database(failure.to_string()))?;
            let stored = NookCompanionPairingCandidateOutcome::from(Ok(committed));
            assert_eq!(
                stored.state(),
                NookCompanionPairingCandidateOutcomeState::Stored
            );
            assert!(matches!(
                stored.into_failure(),
                Err(NookCompanionPairingCandidateFailure::OutcomeAccess)
            ));
            let keys = Self::activation_keys().await?;
            assert_eq!(keys.len(), expected_writes);
            assert_eq!(
                ExtensionPairingDatabase::read_all().await?,
                authoritative_before
            );
            Self::authoritative_events_exclude_candidates().await?;
            assert!(matches!(
                Self::commit(Self::candidate()?).await,
                Err(CompanionPairingCandidateFailure::Replay)
            ));
            assert_eq!(Self::activation_keys().await?, keys);
            Ok(())
        }

        async fn concurrent_commits_have_one_winner() -> Result<(), NookError> {
            NookDatabase::clear_vault_db().await?;
            let first = Self::commit(Self::candidate()?);
            let second = Self::commit(Self::candidate()?);
            let (first, second) = futures_util::join!(first, second);
            assert!(matches!(
                (first, second),
                (Ok(_), Err(CompanionPairingCandidateFailure::Replay))
                    | (Err(CompanionPairingCandidateFailure::Replay), Ok(_))
            ));
            Ok(())
        }

        async fn late_expiry_aborts_payloads_and_gate() -> Result<(), NookError> {
            let valid = Self::epoch("160")?;
            let expired = Self::epoch("200")?;
            for observations in [vec![valid, expired], vec![valid, valid, expired]] {
                NookDatabase::clear_vault_db().await?;
                let fixture = Self::expiring_candidate()?;
                let result = PairingActivationCommit {
                    admission: PairingActivationStorageAdmission {
                        candidate: fixture.candidate,
                        envelopes: fixture.envelopes,
                        manager: &fixture.manager,
                    },
                    clock: &DeterministicClock::from(observations),
                }
                .commit()
                .await;
                assert!(matches!(
                    result,
                    Err(CompanionPairingCandidateFailure::Expiry)
                ));
                assert!(Self::activation_keys().await?.is_empty());
                Self::authoritative_events_exclude_candidates().await?;
            }
            Ok(())
        }

        async fn observation_failure_aborts_payloads_and_gate() -> Result<(), NookError> {
            for observations in [vec![Self::epoch("160")?], vec![Self::epoch("160")?; 2]] {
                NookDatabase::clear_vault_db().await?;
                let fixture = Self::expiring_candidate()?;
                let result = PairingActivationCommit {
                    admission: PairingActivationStorageAdmission {
                        candidate: fixture.candidate,
                        envelopes: fixture.envelopes,
                        manager: &fixture.manager,
                    },
                    clock: &DeterministicClock::from(observations),
                }
                .commit()
                .await;
                assert!(matches!(
                    result,
                    Err(CompanionPairingCandidateFailure::Integrity)
                ));
                assert!(Self::activation_keys().await?.is_empty());
            }
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    async fn indexed_db_revalidates_manager_before_any_payload_write() -> Result<(), NookError> {
        NookDatabase::clear_vault_db().await?;
        let mut fixture = BrowserStorageFixture::candidate()?;
        fixture.manager.application = nook_core::VaultApplication::Simple;
        assert!(matches!(
            BrowserStorageFixture::commit(fixture).await,
            Err(CompanionPairingCandidateFailure::ManagerBinding)
        ));
        assert!(BrowserStorageFixture::activation_keys().await?.is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn indexed_db_commit_and_replay_remain_inert() -> Result<(), NookError> {
        BrowserStorageFixture::commit_and_replay_remain_inert().await
    }

    #[wasm_bindgen_test]
    async fn indexed_db_concurrent_commits_have_one_winner() -> Result<(), NookError> {
        BrowserStorageFixture::concurrent_commits_have_one_winner().await
    }

    #[wasm_bindgen_test]
    async fn indexed_db_late_expiry_aborts_payloads_and_gate() -> Result<(), NookError> {
        BrowserStorageFixture::late_expiry_aborts_payloads_and_gate().await
    }

    #[wasm_bindgen_test]
    async fn indexed_db_observation_failure_aborts_payloads_and_gate() -> Result<(), NookError> {
        BrowserStorageFixture::observation_failure_aborts_payloads_and_gate().await
    }
}
