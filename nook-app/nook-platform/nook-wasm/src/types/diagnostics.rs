#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::NookError;
use crate::{TypedBoundaryError, TypedOutput};
use js_sys::JsString;
use nook_core::DiagnosticEpoch;
use tsify::Ts;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

/// How far a keyring is protected against loss.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookKeyringHealthStage {
    LocalOnly,
    CopyKept,
    MultiDevice,
}

impl From<nook_core::KeyringHealthStage> for NookKeyringHealthStage {
    fn from(stage: nook_core::KeyringHealthStage) -> Self {
        match stage {
            nook_core::KeyringHealthStage::LocalOnly => Self::LocalOnly,
            nook_core::KeyringHealthStage::CopyKept => Self::CopyKept,
            nook_core::KeyringHealthStage::MultiDevice => Self::MultiDevice,
        }
    }
}

/// The one step that protects the keyring most right now.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookKeyringNextStep {
    AddSyncProvider,
    AddCloudProvider,
    AddDevice,
    InstallExtension,
    ConnectExtension,
    Done,
}

/// How firmly the next step is asked for outside keyring management.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookKeyringNudge {
    Quiet,
    Suggest,
    Urge,
}

impl From<nook_core::KeyringNudge> for NookKeyringNudge {
    fn from(nudge: nook_core::KeyringNudge) -> Self {
        match nudge {
            nook_core::KeyringNudge::Quiet => Self::Quiet,
            nook_core::KeyringNudge::Suggest => Self::Suggest,
            nook_core::KeyringNudge::Urge => Self::Urge,
        }
    }
}

/// One checklist task: the two protections, then the browser extension.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookKeyringProtectionTask {
    CopyOutsideBrowser,
    SecondDevice,
    BrowserExtension,
}

/// Whether the app offers the browser extension here, and whether this
/// browser has it installed.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookBrowserExtensionInstallation {
    NotOffered,
    NotInstalled,
    Installed,
}

impl From<NookBrowserExtensionInstallation> for nook_core::BrowserExtensionInstallation {
    fn from(installation: NookBrowserExtensionInstallation) -> Self {
        match installation {
            NookBrowserExtensionInstallation::NotOffered => Self::NotOffered,
            NookBrowserExtensionInstallation::NotInstalled => Self::NotInstalled,
            NookBrowserExtensionInstallation::Installed => Self::Installed,
        }
    }
}

/// Whether a browser extension on this device has joined the keyring, as
/// the keyring snapshot reports it.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookBrowserExtensionMembership {
    Joined,
    NotJoined,
}

impl From<NookBrowserExtensionMembership> for nook_core::BrowserExtensionMembership {
    fn from(membership: NookBrowserExtensionMembership) -> Self {
        match membership {
            NookBrowserExtensionMembership::Joined => Self::Joined,
            NookBrowserExtensionMembership::NotJoined => Self::NotJoined,
        }
    }
}

/// Where one protection task stands.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookKeyringProtectionTaskState {
    Done,
    Open,
    /// Waits for an earlier task.
    Blocked,
}

/// One row of the protection checklist, assessed by `nook-core`.
#[wasm_bindgen]
#[derive(Clone, Copy, derive_more::From)]
pub struct NookKeyringProtectionStep(nook_core::KeyringProtectionStep);

#[wasm_bindgen]
impl NookKeyringProtectionStep {
    #[wasm_bindgen(getter)]
    pub fn task(&self) -> NookKeyringProtectionTask {
        match self.0.task {
            nook_core::KeyringProtectionTask::CopyOutsideBrowser => {
                NookKeyringProtectionTask::CopyOutsideBrowser
            }
            nook_core::KeyringProtectionTask::SecondDevice => {
                NookKeyringProtectionTask::SecondDevice
            }
            nook_core::KeyringProtectionTask::BrowserExtension => {
                NookKeyringProtectionTask::BrowserExtension
            }
        }
    }

    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookKeyringProtectionTaskState {
        match self.0.state {
            nook_core::KeyringProtectionTaskState::Done => NookKeyringProtectionTaskState::Done,
            nook_core::KeyringProtectionTaskState::Open => NookKeyringProtectionTaskState::Open,
            nook_core::KeyringProtectionTaskState::Blocked => {
                NookKeyringProtectionTaskState::Blocked
            }
        }
    }

    /// The step this row offers: what completes an open task, another sync
    /// provider beside a kept copy while no second device exists, or `Done`.
    #[wasm_bindgen(getter)]
    pub fn action(&self) -> NookKeyringNextStep {
        let Self(step) = self;
        NookKeyringNextStep::from(step.action)
    }
}

impl From<nook_core::KeyringNextStep> for NookKeyringNextStep {
    fn from(step: nook_core::KeyringNextStep) -> Self {
        match step {
            nook_core::KeyringNextStep::AddSyncProvider => Self::AddSyncProvider,
            nook_core::KeyringNextStep::AddCloudProvider => Self::AddCloudProvider,
            nook_core::KeyringNextStep::AddDevice => Self::AddDevice,
            nook_core::KeyringNextStep::InstallExtension => Self::InstallExtension,
            nook_core::KeyringNextStep::ConnectExtension => Self::ConnectExtension,
            nook_core::KeyringNextStep::Done => Self::Done,
        }
    }
}

/// How far the protection checklist has come, counted by `nook-core`.
#[wasm_bindgen]
#[derive(Clone, Copy, derive_more::From)]
pub struct NookKeyringProtectionProgress(nook_core::KeyringProtectionProgress);

#[wasm_bindgen]
impl NookKeyringProtectionProgress {
    /// Checklist rows already done.
    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the finished-step count through a JavaScript Number scalar"
        )
    )]
    pub fn done(&self) -> usize {
        self.0.done().into()
    }

    /// Every checklist row, the finished ones included.
    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the checklist step count through a JavaScript Number scalar"
        )
    )]
    pub fn total(&self) -> usize {
        self.0.total().into()
    }
}

/// Day-2 health of a keyring, assessed by `nook-core`.
#[wasm_bindgen]
#[derive(Clone, Copy, derive_more::From)]
pub struct NookKeyringHealth(nook_core::KeyringHealth);

#[wasm_bindgen]
impl NookKeyringHealth {
    #[wasm_bindgen(getter)]
    pub fn stage(&self) -> NookKeyringHealthStage {
        nook_core::KeyringHealthStage::from(self.0).into()
    }

    #[wasm_bindgen(getter, js_name = nextStep)]
    pub fn next_step(&self) -> NookKeyringNextStep {
        let Self(health) = self;
        NookKeyringNextStep::from(health.next_step())
    }

    /// Both protection tasks in order, then the browser extension where the
    /// app offers it; finished ones included.
    #[wasm_bindgen(getter)]
    pub fn checklist(&self) -> Vec<NookKeyringProtectionStep> {
        self.0
            .checklist()
            .steps()
            .map(NookKeyringProtectionStep::from)
            .collect()
    }

    /// Finished checklist rows out of every row, assessed by `nook-core`.
    #[wasm_bindgen(getter)]
    pub fn progress(&self) -> NookKeyringProtectionProgress {
        let Self(health) = self;
        NookKeyringProtectionProgress::from(health.checklist().progress())
    }

    /// Every protection task is done.
    #[wasm_bindgen(getter, js_name = isProtected)]
    pub fn is_protected(&self) -> bool {
        matches!(
            nook_core::KeyringChecklistState::from(self.0),
            nook_core::KeyringChecklistState::ExtensionPending
                | nook_core::KeyringChecklistState::Complete
        )
    }

    /// Every checklist row is done, the browser extension's included.
    #[wasm_bindgen(getter, js_name = isComplete)]
    pub fn is_complete(&self) -> bool {
        matches!(
            nook_core::KeyringChecklistState::from(self.0),
            nook_core::KeyringChecklistState::Complete
        )
    }

    #[wasm_bindgen(getter)]
    pub fn nudge(&self) -> NookKeyringNudge {
        nook_core::KeyringNudge::from(self.0).into()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultAccessReport {
    device_id: String,
    auth_id: String,
    key_status: nook_core::VaultKeyAccessDiagnosticStatus,
    key_explanation: String,
    current_epoch: nook_core::DiagnosticEpoch,
    auth_key_ids: Vec<String>,
    epoch_history: Vec<NookVaultEpochHistoryDiagnostic>,
    secrets: Vec<NookVaultSecretAccessDiagnostic>,
    events: Vec<NookVaultEventAccessDiagnostic>,
    warnings: Vec<String>,
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookDiagnosticEpochState {
    Unknown,
    Known,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultEpochHistoryDiagnostic {
    epoch_id: String,
    started_by: String,
    reason: nook_core::EpochRotationReason,
}

#[wasm_bindgen]
impl NookVaultEpochHistoryDiagnostic {
    #[wasm_bindgen(getter, js_name = epochId)]
    pub fn epoch_id(&self) -> String {
        self.epoch_id.clone()
    }

    #[wasm_bindgen(getter, js_name = startedBy)]
    pub fn started_by(&self) -> String {
        self.started_by.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn reason(&self) -> String {
        use nook_core::EpochRotationReason;
        match self.reason {
            EpochRotationReason::Genesis => "genesis".to_owned(),
            EpochRotationReason::DeviceRevoked => "device-revoked".to_owned(),
            EpochRotationReason::AccessGrant => "access-grant".to_owned(),
            EpochRotationReason::ConcurrentVaultMutation => "concurrent-vault-mutation".to_owned(),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultSecretAccessDiagnostic {
    secret_id: String,
    secret_type: nook_core::SecretType,
    status: nook_core::VaultRecordDecryptabilityStatus,
    epoch_status: nook_core::VaultEpochDiagnosticStatus,
    epoch: nook_core::DiagnosticEpoch,
    explanation: String,
}

#[wasm_bindgen]
impl NookVaultSecretAccessDiagnostic {
    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> String {
        self.secret_id.clone()
    }

    #[wasm_bindgen(getter, js_name = secretType)]
    pub fn secret_type(&self) -> nook_core::SecretType {
        self.secret_type
    }

    #[wasm_bindgen(getter)]
    pub fn status(
        &self,
    ) -> Result<Ts<nook_core::VaultRecordDecryptabilityStatus>, crate::NookRejection> {
        Ok(self.status.encode()?)
    }

    #[wasm_bindgen(getter, js_name = epochStatus)]
    pub fn epoch_status(
        &self,
    ) -> Result<Ts<nook_core::VaultEpochDiagnosticStatus>, crate::NookRejection> {
        Ok(self.epoch_status.encode()?)
    }

    #[wasm_bindgen(getter, js_name = epochId)]
    pub fn epoch_id(&self) -> Result<JsString, crate::NookRejection> {
        Ok(DiagnosticEpochId::try_from(&self.epoch)?
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = epochState)]
    pub fn epoch_state(&self) -> NookDiagnosticEpochState {
        NookDiagnosticEpochState::from(&self.epoch)
    }

    #[wasm_bindgen(getter)]
    pub fn explanation(&self) -> String {
        self.explanation.clone()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultEventAccessDiagnostic {
    event_id: String,
    key_epoch: String,
    epoch_status: nook_core::VaultEpochDiagnosticStatus,
    encrypted_payloads: u32,
    explanation: String,
}

#[wasm_bindgen]
impl NookVaultEventAccessDiagnostic {
    #[wasm_bindgen(getter, js_name = eventId)]
    pub fn event_id(&self) -> String {
        self.event_id.clone()
    }

    #[wasm_bindgen(getter, js_name = keyEpoch)]
    pub fn key_epoch(&self) -> String {
        self.key_epoch.clone()
    }

    #[wasm_bindgen(getter, js_name = epochStatus)]
    pub fn epoch_status(
        &self,
    ) -> Result<Ts<nook_core::VaultEpochDiagnosticStatus>, crate::NookRejection> {
        Ok(self.epoch_status.encode()?)
    }

    #[wasm_bindgen(getter, js_name = encryptedPayloads)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the encrypted-payload count as a JavaScript Number scalar"
        )
    )]
    pub fn encrypted_payloads(&self) -> u32 {
        self.encrypted_payloads
    }

    #[wasm_bindgen(getter)]
    pub fn explanation(&self) -> String {
        self.explanation.clone()
    }
}

impl From<nook_core::VaultEpochHistoryDiagnostic> for NookVaultEpochHistoryDiagnostic {
    fn from(entry: nook_core::VaultEpochHistoryDiagnostic) -> Self {
        Self {
            epoch_id: entry.epoch_id,
            started_by: entry.started_by,
            reason: entry.reason,
        }
    }
}

impl From<nook_core::VaultSecretAccessDiagnostic> for NookVaultSecretAccessDiagnostic {
    fn from(entry: nook_core::VaultSecretAccessDiagnostic) -> Self {
        Self {
            secret_id: entry.secret_id.to_string(),
            secret_type: entry.secret_type,
            status: entry.status,
            epoch_status: entry.epoch_status,
            epoch: entry.epoch,
            explanation: entry.explanation,
        }
    }
}

impl From<nook_core::VaultEventPayloadAccessDiagnostic> for NookVaultEventAccessDiagnostic {
    fn from(entry: nook_core::VaultEventPayloadAccessDiagnostic) -> Self {
        Self {
            event_id: entry.event_id,
            key_epoch: entry.key_epoch,
            epoch_status: entry.epoch_status,
            encrypted_payloads: u32::try_from(usize::from(entry.encrypted_payloads))
                .unwrap_or(u32::MAX),
            explanation: entry.explanation,
        }
    }
}

impl From<nook_core::VaultAccessDiagnosticsReport> for NookVaultAccessReport {
    fn from(report: nook_core::VaultAccessDiagnosticsReport) -> Self {
        Self {
            device_id: report.key_access.device_id.to_string(),
            auth_id: report.key_access.auth_id.to_string(),
            key_status: report.key_access.status,
            key_explanation: report.key_access.explanation,
            current_epoch: report.current_epoch,
            auth_key_ids: report
                .auth_key_ids
                .into_iter()
                .map(|auth_id| auth_id.to_string())
                .collect(),
            epoch_history: report
                .epoch_history
                .into_iter()
                .map(NookVaultEpochHistoryDiagnostic::from)
                .collect(),
            secrets: report
                .secrets
                .into_iter()
                .map(NookVaultSecretAccessDiagnostic::from)
                .collect(),
            events: report
                .events
                .into_iter()
                .map(NookVaultEventAccessDiagnostic::from)
                .collect(),
            warnings: report.warnings,
        }
    }
}

#[wasm_bindgen]
impl NookVaultAccessReport {
    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> String {
        self.device_id.clone()
    }

    #[wasm_bindgen(getter, js_name = authId)]
    pub fn auth_id(&self) -> String {
        self.auth_id.clone()
    }

    #[wasm_bindgen(getter, js_name = keyStatus)]
    pub fn key_status(
        &self,
    ) -> Result<Ts<nook_core::VaultKeyAccessDiagnosticStatus>, crate::NookRejection> {
        Ok(self.key_status.encode()?)
    }

    #[wasm_bindgen(getter, js_name = keyExplanation)]
    pub fn key_explanation(&self) -> String {
        self.key_explanation.clone()
    }

    #[wasm_bindgen(getter, js_name = currentEpoch)]
    pub fn current_epoch(&self) -> Result<JsString, crate::NookRejection> {
        Ok(DiagnosticEpochId::try_from(&self.current_epoch)?
            .encode()?
            .js_value()
            .dyn_into()
            .map_err(|_| TypedBoundaryError::Output)?)
    }

    #[wasm_bindgen(getter, js_name = currentEpochState)]
    pub fn current_epoch_state(&self) -> NookDiagnosticEpochState {
        NookDiagnosticEpochState::from(&self.current_epoch)
    }

    #[wasm_bindgen(getter, js_name = authKeyIds)]
    pub fn auth_key_ids(&self) -> Vec<String> {
        self.auth_key_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = epochHistory)]
    pub fn epoch_history(&self) -> Vec<NookVaultEpochHistoryDiagnostic> {
        self.epoch_history.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn secrets(&self) -> Vec<NookVaultSecretAccessDiagnostic> {
        self.secrets.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> Vec<NookVaultEventAccessDiagnostic> {
        self.events.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }
}

impl From<&DiagnosticEpoch> for NookDiagnosticEpochState {
    fn from(epoch: &DiagnosticEpoch) -> Self {
        match epoch {
            DiagnosticEpoch::Unknown => NookDiagnosticEpochState::Unknown,
            DiagnosticEpoch::Known(_) => NookDiagnosticEpochState::Known,
        }
    }
}

#[derive(serde::Serialize, tsify::Tsify)]
#[serde(transparent)]
#[tsify(type = "string")]
struct DiagnosticEpochId<'a> {
    value: &'a str,
}

impl<'a> TryFrom<&'a DiagnosticEpoch> for DiagnosticEpochId<'a> {
    type Error = NookError;

    fn try_from(epoch: &'a DiagnosticEpoch) -> Result<Self, Self::Error> {
        match epoch {
            DiagnosticEpoch::Unknown => Err(NookError::invariant("diagnostic epoch is unknown")),
            DiagnosticEpoch::Known(value) => Ok(Self { value }),
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    /// Health assessed by nook-core from provider, app and item counts.
    fn assessed(counts: [usize; 4]) -> NookKeyringHealth {
        let [copies, joinable, apps, items] = counts;
        NookKeyringHealth::from(nook_core::KeyringHealth::assess(
            nook_core::KeyringHealthAssessment {
                copy_provider_count: copies.into(),
                device_join_provider_count: joinable.into(),
                device_count: apps.into(),
                stored_item_count: items.into(),
                extension_installation: nook_core::BrowserExtensionInstallation::NotOffered,
                extension_membership: nook_core::BrowserExtensionMembership::NotJoined,
            },
        ))
    }

    #[wasm_bindgen_test]
    fn keyring_health_exposes_its_protection_checklist() {
        let local_copy = assessed([1, 0, 1, 10]);
        assert!(!local_copy.is_protected());
        let local_steps = local_copy.checklist();
        let [copy, device] = local_steps.as_slice() else {
            panic!("the checklist lists both protections");
        };
        assert_eq!(copy.task(), NookKeyringProtectionTask::CopyOutsideBrowser);
        assert_eq!(copy.state(), NookKeyringProtectionTaskState::Done);
        assert_eq!(copy.action(), NookKeyringNextStep::Done);
        assert_eq!(device.task(), NookKeyringProtectionTask::SecondDevice);
        assert_eq!(device.state(), NookKeyringProtectionTaskState::Open);
        assert_eq!(device.action(), NookKeyringNextStep::AddCloudProvider);

        let new_keyring = assessed([0, 0, 1, 0]);
        let new_steps = new_keyring.checklist();
        let [_, blocked] = new_steps.as_slice() else {
            panic!("the checklist lists both protections");
        };
        assert_eq!(blocked.state(), NookKeyringProtectionTaskState::Blocked);
        assert_eq!(blocked.action(), NookKeyringNextStep::AddSyncProvider);

        let cloud_copy = assessed([1, 1, 1, 3]);
        let cloud_steps = cloud_copy.checklist();
        let [kept, _] = cloud_steps.as_slice() else {
            panic!("the checklist lists both protections");
        };
        assert_eq!(kept.state(), NookKeyringProtectionTaskState::Done);
        assert_eq!(kept.action(), NookKeyringNextStep::AddSyncProvider);

        assert_eq!(new_keyring.progress().done(), 0);
        assert_eq!(new_keyring.progress().total(), 2);
        assert_eq!(cloud_copy.progress().done(), 1);

        let protected = assessed([1, 1, 2, 3]);
        assert!(protected.is_protected());
        assert_eq!(protected.progress().done(), 2);
        assert_eq!(protected.progress().total(), 2);
        assert!(
            protected
                .checklist()
                .iter()
                .all(|step| step.state() == NookKeyringProtectionTaskState::Done)
        );
    }

    #[wasm_bindgen_test]
    fn diagnostic_projection_getters_cover_known_and_unknown_epochs()
    -> Result<(), crate::NookRejection> {
        let health = assessed([1, 0, 1, 10]);
        assert_eq!(health.stage(), NookKeyringHealthStage::CopyKept);
        assert_eq!(health.next_step(), NookKeyringNextStep::AddCloudProvider);
        assert_eq!(health.nudge(), NookKeyringNudge::Suggest);
        assert_eq!(assessed([0, 0, 1, 10]).nudge(), NookKeyringNudge::Urge);

        let history = NookVaultEpochHistoryDiagnostic {
            epoch_id: "epoch-1".into(),
            started_by: "device-1".into(),
            reason: nook_core::EpochRotationReason::AccessGrant,
        };
        assert_eq!(history.epoch_id(), "epoch-1");
        assert_eq!(history.started_by(), "device-1");
        assert_eq!(history.reason(), "access-grant");

        let secret_unknown = NookVaultSecretAccessDiagnostic {
            secret_id: "secret-1".into(),
            secret_type: nook_core::SecretType::Login,
            status: nook_core::VaultRecordDecryptabilityStatus::UnknownEpoch,
            epoch_status: nook_core::VaultEpochDiagnosticStatus::UnknownEpoch,
            epoch: DiagnosticEpoch::Unknown,
            explanation: "missing epoch".into(),
        };
        assert_eq!(secret_unknown.secret_id(), "secret-1");
        assert_eq!(secret_unknown.secret_type(), nook_core::SecretType::Login);
        assert_eq!(secret_unknown.status()?.js_value(), "unknown_epoch");
        assert_eq!(secret_unknown.epoch_status()?.js_value(), "unknown_epoch");
        assert_eq!(
            secret_unknown.epoch_state(),
            NookDiagnosticEpochState::Unknown
        );
        assert!(secret_unknown.epoch_id().is_err());
        assert_eq!(secret_unknown.explanation(), "missing epoch");

        let secret_known = NookVaultSecretAccessDiagnostic {
            epoch: DiagnosticEpoch::Known("epoch-2".into()),
            ..secret_unknown
        };
        assert_eq!(secret_known.epoch_state(), NookDiagnosticEpochState::Known);
        assert_eq!(secret_known.epoch_id()?, "epoch-2");

        let event = NookVaultEventAccessDiagnostic {
            event_id: "event-1".into(),
            key_epoch: "epoch-2".into(),
            epoch_status: nook_core::VaultEpochDiagnosticStatus::CurrentEpoch,
            encrypted_payloads: 3,
            explanation: "available".into(),
        };
        assert_eq!(event.event_id(), "event-1");
        assert_eq!(event.key_epoch(), "epoch-2");
        assert_eq!(event.epoch_status()?.js_value(), "current_epoch");
        assert_eq!(event.encrypted_payloads(), 3);
        assert_eq!(event.explanation(), "available");

        let report = NookVaultAccessReport {
            device_id: "device-1".into(),
            auth_id: "auth-1".into(),
            key_status: nook_core::VaultKeyAccessDiagnosticStatus::EnrolledDecryptable,
            key_explanation: "authorized".into(),
            current_epoch: DiagnosticEpoch::Known("epoch-2".into()),
            auth_key_ids: vec!["auth-1".into()],
            epoch_history: vec![history],
            secrets: vec![secret_known],
            events: vec![event],
            warnings: vec!["warning".into()],
        };
        assert_eq!(report.device_id(), "device-1");
        assert_eq!(report.auth_id(), "auth-1");
        assert_eq!(report.key_status()?.js_value(), "enrolled_decryptable");
        assert_eq!(report.key_explanation(), "authorized");
        assert_eq!(report.current_epoch()?, "epoch-2");
        assert_eq!(
            report.current_epoch_state(),
            NookDiagnosticEpochState::Known
        );
        assert_eq!(report.auth_key_ids(), vec!["auth-1"]);
        assert_eq!(report.epoch_history().len(), 1);
        assert_eq!(report.secrets().len(), 1);
        assert_eq!(report.events().len(), 1);
        assert_eq!(report.warnings(), vec!["warning"]);
        let unknown = NookVaultAccessReport {
            current_epoch: DiagnosticEpoch::Unknown,
            ..report
        };
        assert_eq!(
            unknown.current_epoch_state(),
            NookDiagnosticEpochState::Unknown
        );
        assert!(unknown.current_epoch().is_err());
        Ok(())
    }
}
