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
use schema::{CandidateSchema, EncodedCandidate};

const VAULT_STORE: &str = "vault";

pub(super) struct PairingActivationCommit<'a> {
    pub(super) admission: PairingActivationStorageAdmission<'a>,
    pub(super) clock: &'a dyn ActivationClock,
}

pub(super) struct StoredPairingActivationCandidate {
    pub(super) _candidate: PairingActivationCandidate,
}

struct AdmittedActivation<'a> {
    writable: WritableActivationTransaction,
    events: Vec<(String, String)>,
    provider: (String, String),
    gate: ActivationGateWrite,
    commit: PairingActivationCommit<'a>,
}

struct StagedActivation<'a> {
    writable: WritableActivationTransaction,
    gate: ActivationGateWrite,
    commit: PairingActivationCommit<'a>,
}

struct ActivationGateWrite {
    key: String,
    value: String,
}

enum ActivationGatePresence {
    Uncommitted,
    Committed,
}

struct ActivationGateRead<'a> {
    store: &'a rexie::Store,
    key: &'a str,
}

struct StoredStringWrite<'a> {
    store: &'a rexie::Store,
    key: &'a str,
    value: &'a str,
}

struct StoredStringValue<'a> {
    key: &'a str,
    value: &'a str,
}

struct WritableActivationTransaction {
    transaction: rexie::Transaction,
    store: rexie::Store,
}

impl WritableActivationTransaction {
    async fn write(
        self,
        value: StoredStringValue<'_>,
    ) -> Result<Self, CompanionPairingCandidateFailure> {
        let write = StoredStringWrite {
            store: &self.store,
            key: value.key,
            value: value.value,
        };
        match write.put().await {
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
        let key =
            serde_wasm_bindgen::to_value(self.key).map_err(|_| CandidateSchema::integrity())?;
        match self
            .store
            .get(key)
            .await
            .map_err(|_| CompanionPairingCandidateFailure::Storage)?
        {
            None => Ok(ActivationGatePresence::Uncommitted),
            Some(value) => {
                let _: String = serde_wasm_bindgen::from_value(value)
                    .map_err(|_| CandidateSchema::integrity())?;
                Ok(ActivationGatePresence::Committed)
            }
        }
    }
}

impl StoredStringWrite<'_> {
    async fn put(self) -> Result<(), CompanionPairingCandidateFailure> {
        let key =
            serde_wasm_bindgen::to_value(self.key).map_err(|_| CandidateSchema::integrity())?;
        let value =
            serde_wasm_bindgen::to_value(self.value).map_err(|_| CandidateSchema::integrity())?;
        self.store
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
        let gate_json =
            serde_json::to_string(&encoded.gate).map_err(|_| CandidateSchema::integrity())?;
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
            key: &encoded.gate_key,
        };
        match gate.observe().await? {
            ActivationGatePresence::Committed => Err(CompanionPairingCandidateFailure::Replay),
            ActivationGatePresence::Uncommitted => {
                self.admission
                    .validate_effect(self.clock.observe()?.epoch)?;
                Ok(AdmittedActivation {
                    writable: WritableActivationTransaction { transaction, store },
                    events: encoded.events,
                    provider: (encoded.gate.provider_payload_key, encoded.providers),
                    gate: ActivationGateWrite {
                        key: encoded.gate_key,
                        value: gate_json,
                    },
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
            events,
            provider,
            gate,
            commit,
        } = self;
        for (key, value) in &events {
            writable = writable.write(StoredStringValue { key, value }).await?;
        }
        writable = writable
            .write(StoredStringValue {
                key: &provider.0,
                value: &provider.1,
            })
            .await?;
        Ok(StagedActivation {
            writable,
            gate,
            commit,
        })
    }
}

impl StagedActivation<'_> {
    async fn publish(
        self,
    ) -> Result<StoredPairingActivationCandidate, CompanionPairingCandidateFailure> {
        let writable = self.commit.require_fresh(self.writable).await?;
        let writable = writable
            .write(StoredStringValue {
                key: &self.gate.key,
                value: &self.gate.value,
            })
            .await?;
        self.commit.require_fresh(writable).await?.done().await?;
        Ok(StoredPairingActivationCandidate {
            _candidate: self.commit.admission.candidate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{CandidateFixture, DeterministicClock};
    use super::*;
    use crate::manager::companion_pairing::activation::tests::ActivationFixture;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct MemoryActivationStore {
        vault: BTreeMap<String, String>,
    }

    struct InterruptedCommit<'a> {
        encoded: &'a EncodedCandidate<'a>,
        writes_before_failure: usize,
    }

    impl MemoryActivationStore {
        fn commit(
            &mut self,
            encoded: EncodedCandidate<'_>,
        ) -> Result<(), CompanionPairingCandidateFailure> {
            if self.vault.contains_key(&encoded.gate_key) {
                return Err(CompanionPairingCandidateFailure::Replay);
            }
            let mut transaction = self.vault.clone();
            for (key, value) in encoded.events {
                transaction.insert(key, value);
            }
            transaction.insert(encoded.gate.provider_payload_key.clone(), encoded.providers);
            transaction.insert(
                encoded.gate_key,
                serde_json::to_string(&encoded.gate).map_err(|_| CandidateSchema::integrity())?,
            );
            self.vault = transaction;
            Ok(())
        }

        fn interrupted_commit(
            &mut self,
            request: &InterruptedCommit<'_>,
        ) -> Result<(), CompanionPairingCandidateFailure> {
            let mut transaction = self.vault.clone();
            let gate_json = serde_json::to_string(&request.encoded.gate)
                .map_err(|_| CandidateSchema::integrity())?;
            let mut writes: Vec<(&String, &String)> = request
                .encoded
                .events
                .iter()
                .map(|(key, value)| (key, value))
                .collect();
            writes.extend([
                (
                    &request.encoded.gate.provider_payload_key,
                    &request.encoded.providers,
                ),
                (&request.encoded.gate_key, &gate_json),
            ]);
            for (index, (key, value)) in writes.into_iter().enumerate() {
                if index == request.writes_before_failure {
                    return Err(CompanionPairingCandidateFailure::Storage);
                }
                transaction.insert(key.clone(), value.clone());
            }
            self.vault = transaction;
            Ok(())
        }

        fn commit_with_clock(
            &mut self,
            request: PairingActivationCommit<'_>,
        ) -> Result<(), CompanionPairingCandidateFailure> {
            let PairingActivationCommit { admission, clock } = request;
            admission.validate_effect(clock.observe()?.epoch)?;
            let encoded = EncodedCandidate::try_from(&admission.candidate)?;
            let mut transaction = Self {
                vault: self.vault.clone(),
            };
            admission.validate_expiry(clock.observe()?.epoch)?;
            transaction.commit(encoded)?;
            admission.validate_expiry(clock.observe()?.epoch)?;
            *self = transaction;
            Ok(())
        }
    }

    struct MemoryStorageScenarios;

    impl MemoryStorageScenarios {
        fn commit_publishes_only_activation_keys() -> anyhow::Result<()> {
            let candidate = CandidateFixture::candidate()
                .map_err(|failure| anyhow::anyhow!(failure.to_string()))?;
            let mut store = MemoryActivationStore::default();
            store.commit(EncodedCandidate::try_from(&candidate)?)?;
            assert!(
                store
                    .vault
                    .keys()
                    .all(|key| key.starts_with("companion-pairing-activation:"))
            );
            Ok(())
        }

        fn commit_rejects_replay() -> anyhow::Result<()> {
            let mut store = MemoryActivationStore::default();
            store.commit(EncodedCandidate::try_from(&CandidateFixture::candidate()?)?)?;
            assert!(matches!(
                store.commit(EncodedCandidate::try_from(&CandidateFixture::candidate()?)?),
                Err(CompanionPairingCandidateFailure::Replay)
            ));
            Ok(())
        }

        fn every_interrupted_write_rolls_back() -> anyhow::Result<()> {
            let candidate = CandidateFixture::candidate()?;
            let encoded = EncodedCandidate::try_from(&candidate)?;
            for writes_before_failure in 0..(encoded.events.len() + 2) {
                let mut store = MemoryActivationStore::default();
                assert!(matches!(
                    store.interrupted_commit(&InterruptedCommit {
                        encoded: &encoded,
                        writes_before_failure,
                    }),
                    Err(CompanionPairingCandidateFailure::Storage)
                ));
                assert!(store.vault.is_empty());
            }
            Ok(())
        }

        fn late_expiry_and_manager_mutation_discard_transaction() -> anyhow::Result<()> {
            let mut store = MemoryActivationStore::default();
            for observations in [
                vec![ActivationFixture::epoch("160")?],
                vec![ActivationFixture::epoch("160")?; 2],
            ] {
                let fixture = CandidateFixture::new()?
                    .into_commit_fixture(ActivationFixture::epoch("160")?)?;
                assert!(matches!(
                    store.commit_with_clock(PairingActivationCommit {
                        admission: PairingActivationStorageAdmission {
                            candidate: fixture.candidate,
                            envelopes: fixture.envelopes,
                            manager: &fixture.manager,
                        },
                        clock: &DeterministicClock::from(observations),
                    }),
                    Err(CompanionPairingCandidateFailure::Integrity)
                ));
                assert!(store.vault.is_empty());
            }
            for observations in [
                vec![
                    ActivationFixture::epoch("160")?,
                    ActivationFixture::epoch("200")?,
                ],
                vec![
                    ActivationFixture::epoch("160")?,
                    ActivationFixture::epoch("160")?,
                    ActivationFixture::epoch("200")?,
                ],
            ] {
                let fixture = CandidateFixture::new()?
                    .into_commit_fixture(ActivationFixture::epoch("160")?)?;
                assert!(matches!(
                    store.commit_with_clock(PairingActivationCommit {
                        admission: PairingActivationStorageAdmission {
                            candidate: fixture.candidate,
                            envelopes: fixture.envelopes,
                            manager: &fixture.manager,
                        },
                        clock: &DeterministicClock::from(observations),
                    }),
                    Err(CompanionPairingCandidateFailure::Expiry)
                ));
                assert!(store.vault.is_empty());
            }
            let mut fixture =
                CandidateFixture::new()?.into_commit_fixture(ActivationFixture::epoch("160")?)?;
            fixture.manager.application = nook_core::VaultApplication::Simple;
            assert!(matches!(
                store.commit_with_clock(PairingActivationCommit {
                    admission: PairingActivationStorageAdmission {
                        candidate: fixture.candidate,
                        envelopes: fixture.envelopes,
                        manager: &fixture.manager,
                    },
                    clock: &DeterministicClock::from(vec![ActivationFixture::epoch("160")?]),
                }),
                Err(CompanionPairingCandidateFailure::ManagerBinding)
            ));
            assert!(store.vault.is_empty());
            Ok(())
        }
    }

    #[test]
    fn memory_commit_publishes_only_activation_keys() -> anyhow::Result<()> {
        MemoryStorageScenarios::commit_publishes_only_activation_keys()
    }

    #[test]
    fn memory_commit_rejects_replay() -> anyhow::Result<()> {
        MemoryStorageScenarios::commit_rejects_replay()
    }

    #[test]
    fn every_interrupted_memory_write_rolls_back() -> anyhow::Result<()> {
        MemoryStorageScenarios::every_interrupted_write_rolls_back()
    }

    #[test]
    fn late_expiry_and_manager_mutation_discard_memory_transaction() -> anyhow::Result<()> {
        MemoryStorageScenarios::late_expiry_and_manager_mutation_discard_transaction()
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::super::tests::{CandidateCommitFixture, CandidateFixture, DeterministicClock};
    use super::super::{
        BrowserActivationClock, NookCompanionPairingCandidateFailure,
        NookCompanionPairingCandidateOutcome,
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
            Ok(keys
                .into_iter()
                .filter(|key| key.starts_with("companion-pairing-activation:"))
                .collect())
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
            let committed = Self::commit(fixture)
                .await
                .map_err(|failure| NookError::Database(failure.to_string()))?;
            let stored = NookCompanionPairingCandidateOutcome::from(Ok(committed));
            assert!(matches!(
                stored.into_failure(),
                Err(NookCompanionPairingCandidateFailure::OutcomeAccess)
            ));
            assert!(!Self::activation_keys().await?.is_empty());
            assert_eq!(
                ExtensionPairingDatabase::read_all().await?,
                authoritative_before
            );
            Self::authoritative_events_exclude_candidates().await?;
            assert!(matches!(
                Self::commit(Self::candidate()?).await,
                Err(CompanionPairingCandidateFailure::Replay)
            ));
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
            NookDatabase::clear_vault_db().await?;
            let fixture = Self::expiring_candidate()?;
            let clock = DeterministicClock::from(vec![
                Self::epoch("160")?,
                Self::epoch("160")?,
                Self::epoch("200")?,
            ]);
            assert!(matches!(
                PairingActivationCommit {
                    admission: PairingActivationStorageAdmission {
                        candidate: fixture.candidate,
                        envelopes: fixture.envelopes,
                        manager: &fixture.manager,
                    },
                    clock: &clock,
                }
                .commit()
                .await,
                Err(CompanionPairingCandidateFailure::Expiry)
            ));
            assert!(Self::activation_keys().await?.is_empty());
            Self::authoritative_events_exclude_candidates().await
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
