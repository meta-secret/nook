#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Effect-time admission and opaque storage of an inert prepared candidate.

use super::NookPreparedCompanionPairingActivation;
use crate::manager::event_log::ExternalEventLogRecord;
use crate::manager::{NookExternalEventLogRecords, NookVaultManager, VaultNameState};
use crate::storage::BrowserStoreFailure;
use js_sys::Date;
use nook_companion_core::{
    CompanionPairingApproval, CompanionPairingEpochMilliseconds, CompanionPairingError,
    ExtensionConnectScope,
};
use nook_core::VaultEvent;
use nook_core::{ActiveVaultScope, ProviderVaultScope};
use nook_core::{
    AppKey, AuthEnvelopes, AuthenticatedRecipient, EventId, EventStorageBytes, ProviderRows,
    StoreId, VaultApplication, VaultType,
};
use std::num::TryFromIntError;
use wasm_bindgen::prelude::wasm_bindgen;

mod storage;
use storage::PairingActivationCommit;

/// Opaque receipt for an inert candidate publication. It conveys no live vault authority.
#[wasm_bindgen]
pub struct NookStoredCompanionPairingActivationCandidate {
    _inner: storage::StoredPairingActivationCandidate,
}

struct PairingActivationEvent {
    event_id: EventId,
    bytes: EventStorageBytes,
}

impl TryFrom<ExternalEventLogRecord> for PairingActivationEvent {
    type Error = CompanionPairingCandidateFailure;

    fn try_from(record: ExternalEventLogRecord) -> Result<Self, Self::Error> {
        record
            .event
            .validate_encrypted_payloads()
            .map_err(Self::Error::InvalidEvent)?;
        Ok(Self {
            event_id: EventId::parse(&record.event_id).map_err(Self::Error::InvalidEvent)?,
            bytes: VaultEvent::serialize_event_storage_yaml(&record.event)
                .map_err(Self::Error::InvalidEvent)?,
        })
    }
}

struct PairingActivationCandidate {
    request_id: String,
    vault_store_id: StoreId,
    approval: CompanionPairingApproval,
    application: VaultApplication,
    events: Vec<PairingActivationEvent>,
    event_heads: Vec<EventId>,
    providers: AuthenticatedRecipient,
    stored_at: CompanionPairingEpochMilliseconds,
}

struct PairingActivationStorageAdmission<'a> {
    candidate: PairingActivationCandidate,
    envelopes: AuthEnvelopes,
    manager: &'a NookVaultManager,
}

impl PairingActivationStorageAdmission<'_> {
    fn validate_expiry(
        &self,
        observed_at: CompanionPairingEpochMilliseconds,
    ) -> Result<(), CompanionPairingCandidateFailure> {
        self.candidate
            .approval
            .revalidate_at(observed_at)
            .map_err(CompanionPairingCandidateFailure::Expiry)
    }

    fn validate_effect(
        &self,
        observed_at: CompanionPairingEpochMilliseconds,
    ) -> Result<(), CompanionPairingCandidateFailure> {
        let identity = CurrentActivationBinding {
            approval: &self.candidate.approval,
            store_id: &self.candidate.vault_store_id,
            providers: &self.candidate.providers,
            manager: self.manager,
            observed_at,
        }
        .validate()?;
        let secrets_key = identity
            .decrypt_envelope(&self.envelopes.secrets_key)
            .map_err(CompanionPairingCandidateFailure::EventAuthorization)?;
        let members_key = identity
            .decrypt_envelope(&self.envelopes.members_key)
            .map_err(CompanionPairingCandidateFailure::EventAuthorization)?;
        secrets_key
            .require_distinct(&members_key)
            .map_err(CompanionPairingCandidateFailure::DistinctKeys)?;
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
enum CompanionPairingCandidateFailure {
    #[error("pairing approval expired")]
    Expiry(#[source] CompanionPairingError),
    #[error("pairing approval expired")]
    Clock(#[source] serde_json::Error),
    #[error("pairing manager binding rejected")]
    ManagerBinding,
    #[error("pairing manager binding rejected")]
    Approval(#[source] CompanionPairingError),
    #[error("pairing manager binding rejected")]
    Identity(#[source] Box<crate::NookError>),
    #[error("pairing manager binding rejected")]
    InstallationKey(#[source] nook_core::ValidationError),
    #[error("pairing provider binding rejected")]
    ProviderBinding,
    #[error("pairing provider binding rejected")]
    ProviderAuthentication(#[source] nook_core::MultiDeviceError),
    #[error("pairing provider binding rejected")]
    Manifest(#[source] serde_json::Error),
    #[error("pairing event authorization rejected")]
    EventAuthorization(#[source] nook_core::MultiDeviceError),
    #[error("pairing event authorization rejected")]
    DistinctKeys(#[source] nook_core::ValidationError),
    #[error("pairing candidate replay rejected")]
    Replay,
    #[cfg(test)]
    #[error("pairing candidate integrity rejected")]
    Integrity,
    #[error("pairing candidate integrity rejected")]
    InvalidEvent(#[source] nook_core::EventError),
    #[error("pairing candidate integrity rejected")]
    Encode(#[source] serde_json::Error),
    #[error("pairing candidate integrity rejected")]
    Count(#[source] TryFromIntError),
    #[error("pairing candidate integrity rejected")]
    BrowserValue(#[source] BrowserStoreFailure),
    #[error("pairing candidate storage failed")]
    Open(#[source] Box<crate::NookError>),
    #[error("pairing candidate storage failed")]
    Storage(#[source] BrowserStoreFailure),
    #[error("pairing candidate storage failed")]
    Abort {
        #[source]
        abort: BrowserStoreFailure,
        failure: Box<Self>,
    },
}

impl From<CompanionPairingCandidateFailure> for NookCompanionPairingCandidateFailure {
    fn from(failure: CompanionPairingCandidateFailure) -> Self {
        use CompanionPairingCandidateFailure as Cause;
        match failure {
            Cause::Expiry(_) | Cause::Clock(_) => Self::Expiry,
            Cause::ManagerBinding
            | Cause::Approval(_)
            | Cause::Identity(_)
            | Cause::InstallationKey(_) => Self::ManagerBinding,
            Cause::ProviderBinding | Cause::ProviderAuthentication(_) | Cause::Manifest(_) => {
                Self::ProviderBinding
            }
            Cause::Replay => Self::Replay,
            #[cfg(test)]
            Cause::Integrity => Self::Integrity,
            Cause::EventAuthorization(_)
            | Cause::DistinctKeys(_)
            | Cause::InvalidEvent(_)
            | Cause::Encode(_)
            | Cause::Count(_)
            | Cause::BrowserValue(_) => Self::Integrity,
            Cause::Open(_) | Cause::Storage(_) | Cause::Abort { .. } => Self::Storage,
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookCompanionPairingCandidateFailure {
    Expiry,
    ManagerBinding,
    ProviderBinding,
    Replay,
    Integrity,
    Storage,
    OutcomeAccess,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookCompanionPairingCandidateOutcomeState {
    Stored,
    Rejected,
}

enum CompanionPairingCandidateOutcome {
    Stored(Box<NookStoredCompanionPairingActivationCandidate>),
    Rejected(CompanionPairingCandidateFailure),
}

/// Generated typed result for storing an inert candidate.
#[wasm_bindgen]
pub struct NookCompanionPairingCandidateOutcome(CompanionPairingCandidateOutcome);

impl From<Result<storage::StoredPairingActivationCandidate, CompanionPairingCandidateFailure>>
    for NookCompanionPairingCandidateOutcome
{
    fn from(
        result: Result<storage::StoredPairingActivationCandidate, CompanionPairingCandidateFailure>,
    ) -> Self {
        match result {
            Ok(inner) => Self(CompanionPairingCandidateOutcome::Stored(Box::new(
                NookStoredCompanionPairingActivationCandidate { _inner: inner },
            ))),
            Err(failure) => Self(CompanionPairingCandidateOutcome::Rejected(failure)),
        }
    }
}

impl From<&CompanionPairingCandidateOutcome> for NookCompanionPairingCandidateOutcomeState {
    fn from(outcome: &CompanionPairingCandidateOutcome) -> Self {
        match outcome {
            CompanionPairingCandidateOutcome::Stored(_) => Self::Stored,
            CompanionPairingCandidateOutcome::Rejected(_) => Self::Rejected,
        }
    }
}

impl TryFrom<CompanionPairingCandidateOutcome> for NookStoredCompanionPairingActivationCandidate {
    type Error = NookCompanionPairingCandidateFailure;

    fn try_from(outcome: CompanionPairingCandidateOutcome) -> Result<Self, Self::Error> {
        match outcome {
            CompanionPairingCandidateOutcome::Stored(candidate) => Ok(*candidate),
            CompanionPairingCandidateOutcome::Rejected(_) => {
                Err(NookCompanionPairingCandidateFailure::OutcomeAccess)
            }
        }
    }
}

impl TryFrom<CompanionPairingCandidateOutcome> for NookCompanionPairingCandidateFailure {
    type Error = Self;

    fn try_from(outcome: CompanionPairingCandidateOutcome) -> Result<Self, Self::Error> {
        match outcome {
            CompanionPairingCandidateOutcome::Rejected(failure) => Ok(failure.into()),
            CompanionPairingCandidateOutcome::Stored(_) => Err(Self::OutcomeAccess),
        }
    }
}

#[wasm_bindgen]
impl NookCompanionPairingCandidateOutcome {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookCompanionPairingCandidateOutcomeState {
        let Self(outcome) = self;
        outcome.into()
    }

    pub fn into_stored(
        self,
    ) -> Result<NookStoredCompanionPairingActivationCandidate, NookCompanionPairingCandidateFailure>
    {
        let Self(outcome) = self;
        outcome.try_into()
    }

    pub fn into_failure(
        self,
    ) -> Result<NookCompanionPairingCandidateFailure, NookCompanionPairingCandidateFailure> {
        let Self(outcome) = self;
        outcome.try_into()
    }
}

struct ActivationObservation {
    epoch: CompanionPairingEpochMilliseconds,
}

trait ActivationClock {
    fn observe(&self) -> Result<ActivationObservation, CompanionPairingCandidateFailure>;
}

struct BrowserActivationClock;

impl ActivationClock for BrowserActivationClock {
    fn observe(&self) -> Result<ActivationObservation, CompanionPairingCandidateFailure> {
        let epoch = serde_json::from_value(serde_json::json!(Date::now()))
            .map_err(CompanionPairingCandidateFailure::Clock)?;
        Ok(ActivationObservation { epoch })
    }
}

struct CurrentActivationBinding<'a> {
    approval: &'a CompanionPairingApproval,
    store_id: &'a StoreId,
    providers: &'a AuthenticatedRecipient,
    manager: &'a NookVaultManager,
    observed_at: CompanionPairingEpochMilliseconds,
}

impl CurrentActivationBinding<'_> {
    fn validate(&self) -> Result<AppKey, CompanionPairingCandidateFailure> {
        self.approval
            .revalidate_at(self.observed_at)
            .map_err(|error| match error {
                CompanionPairingError::RequestExpired => {
                    CompanionPairingCandidateFailure::Expiry(error)
                }
                CompanionPairingError::InvalidValue
                | CompanionPairingError::RequestMismatch
                | CompanionPairingError::AuthorityUnavailable
                | CompanionPairingError::InstallationMismatch
                | CompanionPairingError::VaultMismatch
                | CompanionPairingError::ScopeMismatch
                | CompanionPairingError::ProviderManifestMismatch
                | CompanionPairingError::ProviderRecipientMismatch => {
                    CompanionPairingCandidateFailure::Approval(error)
                }
            })?;
        let vault_name = match &self.manager.vault.vault_name {
            VaultNameState::Named(name) => name,
            VaultNameState::Unnamed => {
                return Err(CompanionPairingCandidateFailure::ManagerBinding);
            }
        };
        if self.manager.application != VaultApplication::Extension
            || self.manager.vault.architecture.vault_type != VaultType::Simple
            || self.manager.vault.store_id != self.store_id.as_str()
            || self.store_id != &self.approval.vault_store_id
            || vault_name != &self.approval.vault_name
        {
            return Err(CompanionPairingCandidateFailure::ManagerBinding);
        }
        let identity = self
            .manager
            .device_identity()
            .map_err(|source| CompanionPairingCandidateFailure::Identity(Box::new(source)))?;
        let signing = &self.manager.event_log.signing_public_key;
        let installation = &self.approval.request.installation;
        identity
            .public_key()
            .require_matching_wire_key(&installation.encryption_public_key)
            .map_err(CompanionPairingCandidateFailure::InstallationKey)?;
        if identity.app_id().as_str() != installation.app_id
            || matches!(signing, nook_core::DeviceSigningPublicKey::Unavailable)
            || signing.as_str() != installation.signing_public_key
        {
            return Err(CompanionPairingCandidateFailure::ManagerBinding);
        }
        let active: &ActiveVaultScope = self.providers.into();
        let rows = ProviderRows::from(self.providers);
        if !matches!(active, ActiveVaultScope::StoreId(id) if id == self.approval.vault_store_id.as_str())
            || rows.providers.iter().any(|provider| {
                !matches!(&provider.store_id, ProviderVaultScope::StoreId(id) if id == self.approval.vault_store_id.as_str())
            })
            || (!self
                .approval
                .request
                .scopes
                .contains(&ExtensionConnectScope::SyncProviderCredentials)
                && !rows.providers.is_empty())
        {
            return Err(CompanionPairingCandidateFailure::ProviderBinding);
        }
        let digest = self
            .providers
            .reauthenticate_for(&identity)
            .map_err(CompanionPairingCandidateFailure::ProviderAuthentication)?
            .companion_pairing_manifest_digest()
            .map_err(CompanionPairingCandidateFailure::Manifest)?;
        if self.approval.provider_manifest_digest != digest {
            return Err(CompanionPairingCandidateFailure::ProviderBinding);
        }
        Ok(identity)
    }
}

struct CandidatePreparation<'a, 'clock> {
    manager: &'a NookVaultManager,
    clock: &'clock dyn ActivationClock,
}

impl NookPreparedCompanionPairingActivation {
    fn into_candidate<'a>(
        self,
        request: &CandidatePreparation<'a, '_>,
    ) -> Result<PairingActivationStorageAdmission<'a>, CompanionPairingCandidateFailure> {
        let observed = request.clock.observe()?;
        let NookExternalEventLogRecords(records) = self.records;
        let events = records
            .into_iter()
            .map(PairingActivationEvent::try_from)
            .collect::<Result<Vec<_>, CompanionPairingCandidateFailure>>()?;
        let approval = CompanionPairingApproval::from(self.approval.binding);
        let admission = PairingActivationStorageAdmission {
            candidate: PairingActivationCandidate {
                request_id: approval.request.request_id.clone(),
                vault_store_id: self.store_id,
                approval,
                application: request.manager.application,
                events,
                event_heads: self.heads,
                providers: self.approval.providers,
                stored_at: observed.epoch,
            },
            envelopes: self.envelopes,
            manager: request.manager,
        };
        admission.validate_effect(observed.epoch)?;
        Ok(admission)
    }
}

#[wasm_bindgen]
impl NookPreparedCompanionPairingActivation {
    pub async fn commit(self, manager: &NookVaultManager) -> NookCompanionPairingCandidateOutcome {
        let clock = BrowserActivationClock;
        let admission = match self.into_candidate(&CandidatePreparation {
            manager,
            clock: &clock,
        }) {
            Ok(candidate) => candidate,
            Err(failure) => return NookCompanionPairingCandidateOutcome::from(Err(failure)),
        };
        NookCompanionPairingCandidateOutcome::from(
            PairingActivationCommit {
                admission,
                clock: &clock,
            }
            .commit()
            .await,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ActivationFixture;
    use super::*;
    use crate::manager::NookCompanionPairingApprovalAuthority;
    use crate::test_fixtures::WasmFixture;
    use nook_companion_core::{
        CompanionExtensionPairingEndpoint, CompanionPairingApprovalAttempt,
        CompanionPairingProviderManifestDigest,
    };
    use nook_core::{
        ActiveVaultScope, AppKey, AuthProvidersSnapshot, MultiDeviceError, RecipientEnvelopes,
        SymmetricKey, VaultKeys,
    };
    use std::{cell::RefCell, collections::VecDeque};

    pub(super) struct DeterministicClock {
        observations: RefCell<VecDeque<CompanionPairingEpochMilliseconds>>,
    }

    impl From<Vec<CompanionPairingEpochMilliseconds>> for DeterministicClock {
        fn from(values: Vec<CompanionPairingEpochMilliseconds>) -> Self {
            Self {
                observations: RefCell::new(values.into()),
            }
        }
    }

    impl ActivationClock for DeterministicClock {
        fn observe(&self) -> Result<ActivationObservation, CompanionPairingCandidateFailure> {
            self.observations
                .borrow_mut()
                .pop_front()
                .map(|epoch| ActivationObservation { epoch })
                .ok_or(CompanionPairingCandidateFailure::Integrity)
        }
    }

    pub(super) struct CandidateFixture {
        prepared: NookPreparedCompanionPairingActivation,
        manager: NookVaultManager,
    }

    pub(super) struct CandidateCommitFixture {
        pub(super) candidate: PairingActivationCandidate,
        pub(super) envelopes: AuthEnvelopes,
        pub(super) manager: NookVaultManager,
    }

    enum ManagerBindingScenario {
        Application,
        Store,
        VaultName,
        Keyring,
    }

    impl CandidateFixture {
        pub(super) fn new() -> anyhow::Result<Self> {
            let ActivationFixture {
                capability,
                records,
                manager,
                ..
            } = ActivationFixture::new()?;
            let prepared = capability.prepare_with_event_log(records)?;
            Ok(Self { prepared, manager })
        }

        pub(super) fn with_sealed_provider() -> anyhow::Result<Self> {
            let ActivationFixture {
                capability,
                records,
                manager,
                identity,
                ..
            } = ActivationFixture::new()?;
            let mut row = WasmFixture::github_row("github-1", "github_pat_pairing", "nook")?;
            row.store_id = ProviderVaultScope::StoreId(manager.vault.store_id.clone());
            let providers = AuthProvidersSnapshot {
                providers: vec![row],
                active_vault_store_id: ActiveVaultScope::StoreId(manager.vault.store_id.clone()),
            }
            .seal_credentials_for(&identity.public_key())
            .map_err(MultiDeviceError::from)?;
            let providers = AuthProvidersSnapshot::from(providers);
            let mut approval = CompanionPairingApproval::from(capability.binding);
            approval
                .request
                .scopes
                .push(ExtensionConnectScope::SyncProviderCredentials);
            approval.provider_manifest_digest = CompanionPairingProviderManifestDigest::try_from(
                providers.companion_pairing_manifest_digest()?,
            )?;
            let endpoint = CompanionExtensionPairingEndpoint::issue(approval.request.clone())?;
            let capability = NookCompanionPairingApprovalAuthority {
                inner: endpoint.take_authority(),
            }
            .prevalidate_inner(
                &manager,
                CompanionPairingApprovalAttempt {
                    approval,
                    observed_at: ActivationFixture::epoch("150")?,
                },
                providers,
            )?;
            let prepared = capability.prepare_with_event_log(records)?;
            Ok(Self { prepared, manager })
        }

        fn prepare_at(
            self,
            epoch: CompanionPairingEpochMilliseconds,
        ) -> Result<PairingActivationCandidate, CompanionPairingCandidateFailure> {
            self.prepared
                .into_candidate(&CandidatePreparation {
                    manager: &self.manager,
                    clock: &DeterministicClock::from(vec![epoch]),
                })
                .map(|admission| admission.candidate)
        }

        pub(super) fn into_commit_fixture(
            self,
            epoch: CompanionPairingEpochMilliseconds,
        ) -> Result<CandidateCommitFixture, CompanionPairingCandidateFailure> {
            let PairingActivationStorageAdmission {
                candidate,
                envelopes,
                manager: _,
            } = self.prepared.into_candidate(&CandidatePreparation {
                manager: &self.manager,
                clock: &DeterministicClock::from(vec![epoch]),
            })?;
            Ok(CandidateCommitFixture {
                candidate,
                envelopes,
                manager: self.manager,
            })
        }

        pub(super) fn candidate() -> anyhow::Result<PairingActivationCandidate> {
            Ok(Self::new()?.prepare_at(ActivationFixture::epoch("160")?)?)
        }

        fn assert_manager_mutation_rejected() -> anyhow::Result<()> {
            for scenario in [
                ManagerBindingScenario::Application,
                ManagerBindingScenario::Store,
                ManagerBindingScenario::VaultName,
                ManagerBindingScenario::Keyring,
            ] {
                let mut fixture = Self::new()?;
                match scenario {
                    ManagerBindingScenario::Application => {
                        fixture.manager.application = VaultApplication::Simple;
                    }
                    ManagerBindingScenario::Store => {
                        fixture.manager.vault.store_id = "store_testtoken12".to_owned();
                    }
                    ManagerBindingScenario::VaultName => {
                        fixture.manager.vault.vault_name = VaultNameState::Unnamed;
                    }
                    ManagerBindingScenario::Keyring => {
                        fixture.manager.device.identity_private_key =
                            AppKey::generate().secret_string().into_inner().into();
                    }
                }
                assert!(matches!(
                    fixture.prepare_at(ActivationFixture::epoch("160")?),
                    Err(CompanionPairingCandidateFailure::ManagerBinding
                        | CompanionPairingCandidateFailure::InstallationKey(_))
                ));
            }
            Ok(())
        }

        fn assert_real_candidate() -> anyhow::Result<()> {
            let candidate = Self::candidate()?;
            assert_eq!(candidate.events.len(), 1);
            assert_eq!(candidate.event_heads.len(), 1);
            assert_eq!(
                candidate.vault_store_id,
                StoreId::parse("store_testtoken11")?
            );
            let snapshot = ProviderRows::from(&candidate.providers);
            assert!(snapshot.providers.is_empty());
            Ok(())
        }
    }

    #[test]
    fn real_manager_prepares_inert_storage_candidate() -> anyhow::Result<()> {
        CandidateFixture::assert_real_candidate()
    }

    struct CandidateOutcomeFixture;

    impl CandidateOutcomeFixture {
        fn assert_public_failure_projection() {
            for (failure, public) in [
                (
                    CompanionPairingCandidateFailure::Expiry(CompanionPairingError::RequestExpired),
                    NookCompanionPairingCandidateFailure::Expiry,
                ),
                (
                    CompanionPairingCandidateFailure::ManagerBinding,
                    NookCompanionPairingCandidateFailure::ManagerBinding,
                ),
                (
                    CompanionPairingCandidateFailure::ProviderBinding,
                    NookCompanionPairingCandidateFailure::ProviderBinding,
                ),
                (
                    CompanionPairingCandidateFailure::EventAuthorization(
                        nook_core::MultiDeviceError::AuthEnvelopeMissingKeys,
                    ),
                    NookCompanionPairingCandidateFailure::Integrity,
                ),
                (
                    CompanionPairingCandidateFailure::Replay,
                    NookCompanionPairingCandidateFailure::Replay,
                ),
                (
                    CompanionPairingCandidateFailure::Integrity,
                    NookCompanionPairingCandidateFailure::Integrity,
                ),
                (
                    CompanionPairingCandidateFailure::Open(Box::new(crate::NookError::IndexedDb(
                        "fixture".into(),
                    ))),
                    NookCompanionPairingCandidateFailure::Storage,
                ),
            ] {
                assert_eq!(NookCompanionPairingCandidateFailure::from(failure), public);
            }
        }

        fn assert_wrong_access_rejected() {
            let rejected = NookCompanionPairingCandidateOutcome::from(Err(
                CompanionPairingCandidateFailure::Replay,
            ));
            assert_eq!(
                rejected.state(),
                NookCompanionPairingCandidateOutcomeState::Rejected
            );
            assert!(matches!(
                rejected.into_stored(),
                Err(NookCompanionPairingCandidateFailure::OutcomeAccess)
            ));
        }
    }

    #[test]
    fn internal_failures_have_stable_public_categories() {
        CandidateOutcomeFixture::assert_public_failure_projection();
    }

    #[test]
    fn outcome_accessors_reject_the_wrong_state_without_panicking() {
        CandidateOutcomeFixture::assert_wrong_access_rejected();
    }

    #[test]
    fn effect_time_expiry_is_typed() -> anyhow::Result<()> {
        assert!(matches!(
            CandidateFixture::new()?.prepare_at(ActivationFixture::epoch("200")?),
            Err(CompanionPairingCandidateFailure::Expiry(
                CompanionPairingError::RequestExpired
            ))
        ));
        Ok(())
    }

    #[test]
    fn current_manager_bindings_are_revalidated() -> anyhow::Result<()> {
        CandidateFixture::assert_manager_mutation_rejected()
    }

    #[test]
    fn effect_time_provider_scope_is_revalidated() -> anyhow::Result<()> {
        let mut fixture = CandidateFixture::new()?;
        let original = fixture
            .prepared
            .approval
            .providers
            .reauthenticate_for(&fixture.manager.device_identity()?)?;
        let mut changed = original.clone();
        changed.active_vault_store_id = ActiveVaultScope::StoreId("store_testtoken12".to_owned());
        fixture.prepared.approval.providers = RecipientEnvelopes::try_from(changed)?
            .authenticate_for(&fixture.manager.device_identity()?)?;
        assert!(matches!(
            fixture.prepare_at(ActivationFixture::epoch("160")?),
            Err(CompanionPairingCandidateFailure::ProviderBinding)
        ));
        Ok(())
    }

    #[test]
    fn event_dek_envelopes_must_open_for_current_keyring() -> anyhow::Result<()> {
        let fixture = CandidateFixture::new()?;
        let manager = &fixture.manager;
        let mut prepared = fixture.prepared;
        let other = AppKey::generate();
        prepared.envelopes.secrets_key = VaultKeys::generate()?
            .secrets_key
            .seal_for(&other.public_key())?;
        assert!(matches!(
            prepared.into_candidate(&CandidatePreparation {
                manager,
                clock: &DeterministicClock::from(vec![ActivationFixture::epoch("160")?]),
            }),
            Err(CompanionPairingCandidateFailure::EventAuthorization(_))
        ));
        let mut fixture = CandidateFixture::new()?;
        let identity = fixture.manager.device_identity()?;
        let recipient = identity.public_key();
        fixture.prepared.envelopes.secrets_key =
            SymmetricKey::try_from("ab".repeat(32))?.seal_for(&recipient)?;
        fixture.prepared.envelopes.members_key =
            SymmetricKey::try_from("AB".repeat(32))?.seal_for(&recipient)?;
        assert!(matches!(
            fixture.prepare_at(ActivationFixture::epoch("160")?),
            Err(CompanionPairingCandidateFailure::DistinctKeys(_))
        ));
        Ok(())
    }

    #[test]
    fn candidate_clock_must_produce_an_observation() -> anyhow::Result<()> {
        let fixture = CandidateFixture::new()?;
        let manager = &fixture.manager;
        let prepared = fixture.prepared;
        assert!(matches!(
            prepared.into_candidate(&CandidatePreparation {
                manager,
                clock: &DeterministicClock::from(Vec::new()),
            }),
            Err(CompanionPairingCandidateFailure::Integrity)
        ));
        Ok(())
    }
}
