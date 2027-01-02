//! Typed browser and WASM adapter for the Nook Rust core.
//! Browser lifecycle glue stays behind typed exports while domain policy remains in core.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_raw_numeric_api_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]
#![allow(
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::uninlined_format_args,
    clippy::must_use_candidate,
    clippy::new_without_default,
    clippy::collapsible_str_replace,
    clippy::assigning_clones,
    clippy::fn_params_excessive_bools,
    clippy::unnecessary_wraps,
    clippy::items_after_statements
)]

use nook_companion_core::ExtensionConnectScope;
/// Compiled descriptors owned by the browser's persistent control records.
pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<nook_app_common::VersionedObject> {
        use nook_app_common::Versioned;
        use storage::generation::GenerationState;
        use storage::github_events::GitHubCheckpoint;
        use storage::keyring::{
            LocalKeyringRecovery, PendingKeyringReconciliation, PendingSimpleGenesis,
        };
        vec![
            GenerationState::descriptor(),
            GitHubCheckpoint::descriptor(),
            PendingSimpleGenesis::descriptor(),
            PendingKeyringReconciliation::descriptor(),
            LocalKeyringRecovery::descriptor(),
        ]
    }
}

mod application;
mod conversion;
mod device_access;
mod error;
mod failure_projection;
pub use failure_projection::*;
mod extension_consent;
mod keyring;
mod logger;
mod manager;
mod passkey_browser;
mod storage;
mod sync_io;
/// Rows and connections the nook-wasm tests share. Every credential here is a
/// test-only placeholder.
#[cfg(test)]
mod test_fixtures {
    #[cfg(feature = "browser-wasm-tests")]
    use nook_core::AuthProvidersSnapshot;

    use crate::{NookError, NookRejection, TypedBoundaryError};
    use nook_core::NookFailure;
    use nook_core::{
        GithubProvider, ProviderSecretText, ProviderVaultScope, S3Connection, S3ConnectionDraft,
        StorageConnection, StorageProvider, StoredGithubRepository, StoredProvider,
        ValidationError,
    };

    /// A Rust cause can cross into anyhow directly. A JS rejection may
    /// include credentials, so keep only the decoded public failure.
    #[derive(Debug, thiserror::Error)]
    pub(crate) enum FixtureFailure {
        #[error("{0}")]
        Rust(#[from] NookError),
        #[error("{0}")]
        Boundary(#[from] TypedBoundaryError),
        #[error("browser rejection: {0:?}")]
        Rejection(NookFailure),
    }

    impl From<NookRejection> for FixtureFailure {
        fn from(error: NookRejection) -> Self {
            Self::Rejection(NookFailure::from(&error))
        }
    }

    /// The one owner of the fixtures the nook-wasm tests share.
    pub(crate) struct WasmFixture;

    impl WasmFixture {
        /// Propagate a failed browser fixture operation to the test runner.
        pub(crate) fn js<T, E>(result: Result<T, E>) -> anyhow::Result<T>
        where
            FixtureFailure: From<E>,
        {
            Ok(result.map_err(FixtureFailure::from)?)
        }

        /// The secret access key of the S3 test connection.
        pub(crate) const S3_SECRET: &'static str = "TEST-ONLY-device-a-secret-not-real";

        /// A GitHub connection with a test-only token.
        pub(crate) fn github_connection(
            token: &str,
            repo: &str,
        ) -> Result<StorageConnection, ValidationError> {
            Ok(StorageConnection::Github {
                token: ProviderSecretText::try_from(token.to_owned())?,
                repo: repo.to_owned(),
            })
        }

        /// A never-synced GitHub row with a test-only token.
        pub(crate) fn github_row(
            id: &str,
            token: &str,
            repository: &str,
        ) -> Result<StorageProvider, ValidationError> {
            Ok(StorageProvider::never_synced(
                id.to_owned(),
                ProviderVaultScope::Unscoped,
                "2026-01-01T00:00:00Z".to_owned(),
                StoredProvider::Github(GithubProvider {
                    repository: StoredGithubRepository::Repository(repository.to_owned()),
                    token: ProviderSecretText::try_from(token.to_owned())?,
                }),
            ))
        }

        /// The token of a snapshot whose first row is a GitHub row.
        #[cfg(feature = "browser-wasm-tests")]
        pub(crate) fn first_github_token(
            snapshot: &AuthProvidersSnapshot,
        ) -> Result<&ProviderSecretText, NookError> {
            let [row, ..] = snapshot.providers.as_slice() else {
                return Err(NookError::Database(
                    "the snapshot should hold a row".to_owned(),
                ));
            };
            let StoredProvider::Github(github) = &row.provider else {
                return Err(NookError::Database(
                    "the first row should be a GitHub row".to_owned(),
                ));
            };
            Ok(&github.token)
        }

        /// The S3 setup form the tests fill in for the local development server.
        pub(crate) fn s3_draft() -> S3ConnectionDraft {
            S3ConnectionDraft {
                endpoint: "http://127.0.0.1:8333".to_owned(),
                region: "us-east-1".to_owned(),
                bucket: "nook-dev".to_owned(),
                key_prefix: "e2e".to_owned(),
                access_key_id: "device-a".to_owned(),
                secret_access_key: Self::S3_SECRET.to_owned(),
            }
        }

        /// The validated S3 connection the tests reach the local development
        /// server with.
        pub(crate) fn s3_connection() -> Result<S3Connection, nook_core::ProviderValidationError> {
            S3Connection::try_from(Self::s3_draft())
        }
    }
}
mod types;

pub use device_access::*;
pub use error::{InviteJoinError, NookError, ProviderSyncError, SwitchBack};
pub use extension_consent::*;
pub use keyring::{
    NookKeyringDirectorySelectionKind, NookKeyringDirectorySnapshot,
    NookKeyringDirectorySnapshotRequest, NookKeyringSetupState, NookKeyringSnapshot,
    NookKeyringSnapshotKind, NookKeyringSnapshotLoad, load_keyring_directory_snapshot,
    load_keyring_snapshot, select_keyring,
};
pub use logger::{NookLogEntries, log_count, log_dump_page};
pub use manager::{
    NookCompanionPairingApprovalAuthority, NookCompanionPairingCandidateFailure,
    NookCompanionPairingCandidateOutcome, NookCompanionPairingCandidateOutcomeState,
    NookCompanionPairingExtensionEndpoint, NookDevicePassphraseEntry, NookDevicePassphraseSetup,
    NookEventLogRecords, NookEventLogStorageRecord, NookExtensionEventLogImportStatus,
    NookExternalEventLogRecords, NookPendingFirstDevice, NookPreparedCompanionPairingActivation,
    NookPrevalidatedCompanionPairingApproval, NookSentinelStoredDeliveriesRequest,
    NookStoredCompanionPairingActivationCandidate, NookVaultManager, NookVaultNameState,
    NookVaultStatusBatch, NookVaultStatusMessage, NookVaultStatusReceiver,
};
use nook_i18n::{CatalogMessage, keys};
pub use storage::indexed_db::DeviceProtectionDeviceModeState;
pub use storage::local_folder::NookLocalFolderConfig;
pub use types::{
    NookAuthenticationOutcomeObservation, NookAuthenticationOutcomeVerdict,
    NookAuthenticationPageObservation, NookAuthenticationPageObservations,
    NookAuthenticationWorkflowMatch, NookAuthenticationWorkflowMatchState,
    NookAuthenticationWorkflowSnapshot, NookBrowserExtensionInstallation,
    NookBrowserExtensionMembership, NookBrowserLocale, NookClientRunMode, NookClientRunModeUtil,
    NookDecryptedEnrollmentPayload, NookDiagnosticEpochState, NookEnrollmentIssueInput,
    NookEnrollmentProvider, NookGoogleDriveFolder, NookImportResult, NookJoinRequest,
    NookKeyringHealth, NookKeyringHealthStage, NookKeyringNextStep, NookKeyringNudge,
    NookKeyringProtectionProgress, NookKeyringProtectionStep, NookKeyringProtectionTask,
    NookKeyringProtectionTaskState, NookLoginAccount, NookLoginFillCredential,
    NookManualProviderSync, NookManualProviderSyncState, NookOtpauthPreview, NookPasskeyAccount,
    NookPasskeyAssertion, NookPasskeyDetails, NookPasskeyNameState, NookPasskeyRegistration,
    NookPasskeySetup, NookPasskeySkip, NookPasskeyUnlockOptions, NookProviderReplicationCapability,
    NookReplacementCandidate, NookReplacementConflict, NookRuntimeConfig, NookSecretFormFields,
    NookSecretHistory, NookSecretOriginDeviceState, NookSecretPage, NookSecretRevisionState,
    NookSecurityConflict, NookSentinelGenesisDelivery, NookSentinelGenesisFinalizeResult,
    NookSentinelGenesisParticipantStatus, NookSentinelGenesisStatus,
    NookSentinelStoredDeliverySummary, NookSentinelUnlockSessionStatus, NookStorageConnection,
    NookStoreId, NookStoreIdPresence, NookStoreIdPresenceState, NookTotpCode,
    NookVaultAccessReport, NookVaultArchitecture, NookVaultClientPolicy,
    NookVaultEpochHistoryDiagnostic, NookVaultEventAccessDiagnostic, NookVaultLastSync,
    NookVaultLastSyncState, NookVaultMember, NookVaultSecretAccessDiagnostic, NookVaultSyncResult,
    NookWebsiteLoginSaveDecision, NookWebsiteLoginSavePlan,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_vault_access_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, crate::NookRejection> {
    let result = { ExtensionConnectScope::VaultAccess };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_password_filling_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, crate::NookRejection> {
    let result = { ExtensionConnectScope::PasswordFilling };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_passkey_management_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, crate::NookRejection> {
    let result = { ExtensionConnectScope::PasskeyManagement };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extension_sync_provider_credentials_scope()
-> Result<tsify::Ts<nook_companion_core::ExtensionConnectScope>, crate::NookRejection> {
    let result = { ExtensionConnectScope::SyncProviderCredentials };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_extension_connect_scope(value: &str) -> bool {
    ExtensionConnectScope::try_from(value).is_ok()
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn companion_pairing_provider_manifest_digest(
    snapshot: &tsify::Ts<nook_core::AuthProvidersSnapshot>,
) -> Result<String, crate::NookRejection> {
    let snapshot = snapshot.decode()?;

    Ok(snapshot
        .companion_pairing_manifest_digest()
        .map_err(NookError::from)?
        .as_str()
        .to_owned())
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn sentinel_genesis_phase_translation_key(
    phase: nook_core::SentinelGenesisPhase,
) -> Result<tsify::Ts<CatalogMessage>, crate::NookRejection> {
    Ok(CatalogMessage::from(keys::LoginKey::from(phase)).encode()?)
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::{SentinelGenesisPhase, StoreId};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn typed_vault_keyring_exports_are_available_at_the_crate_boundary()
    -> Result<(), crate::NookRejection> {
        let store_id = NookStoreId::try_from(&StoreId::before_genesis_placeholder())?;
        assert_eq!(
            crate::TypedInput::decode(&store_id.value())?,
            StoreId::before_genesis_placeholder()
        );
        assert_eq!(
            NookStoreIdPresence::try_from("")
                .map_err(NookError::from)?
                .state(),
            NookStoreIdPresenceState::Absent,
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn extension_scopes_and_sentinel_translation_are_typed() -> Result<(), crate::NookRejection> {
        assert_eq!(
            extension_vault_access_scope()?.to_rust()?,
            ExtensionConnectScope::VaultAccess
        );
        assert_eq!(
            extension_password_filling_scope()?.to_rust()?,
            ExtensionConnectScope::PasswordFilling
        );
        assert_eq!(
            extension_passkey_management_scope()?.to_rust()?,
            ExtensionConnectScope::PasskeyManagement
        );
        assert_eq!(
            extension_sync_provider_credentials_scope()?.to_rust()?,
            ExtensionConnectScope::SyncProviderCredentials
        );
        for value in [
            "vault-access",
            "password-filling",
            "passkey-management",
            "sync-provider-credentials",
        ] {
            assert!(is_extension_connect_scope(value));
        }
        assert!(!is_extension_connect_scope("unknown"));
        let phase = SentinelGenesisPhase::Inactive;
        assert_eq!(
            sentinel_genesis_phase_translation_key(phase)?.decode()?,
            CatalogMessage::from(keys::LoginKey::SentinelGenesisPhaseInactive)
        );
        Ok(())
    }
}

mod public_api;
mod secret_api;
mod vault_api;
mod vault_api_local;

pub use public_api::*;
pub use secret_api::*;
pub use vault_api::*;
pub use vault_api_local::*;

pub(crate) use storage::NookDatabase;

pub(crate) use storage::indexed_db::{SecretSearchBucketKeyRequest, VaultSnapshotLookup};

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) use storage::indexed_db::SaveVaultBlobRequest;
#[cfg(test)]
pub(crate) use storage::indexed_db::SaveWrappedDeviceIdentityRequest;
pub(crate) use storage::indexed_db::{
    IdbPutStringRequest, ImportVaultBlobRequest, SaveSecretSearchCatalogBucketsRequest,
    SetLocalVaultLabelRequest,
};

pub(crate) use storage::indexed_db::{IndexedDbUpdate, StoredStringRecord};

pub(crate) use conversion::BrowserTimestamp;
pub use types::TypedBoundaryError;
pub(crate) use types::{TypedInput, TypedOutput};

pub(crate) use conversion::LoadedVaultUnlockRequest;

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) use storage::event_db::EventDbRemoveEventFixture;
pub(crate) use storage::event_db::{
    EventDbQueueOutboxEntry, EventDbRemoveOutboxEntry, EventDbSaveEventBytes, EventDbSaveHeads,
    EventDbSaveKeyEpoch,
};

pub(crate) use storage::keyring::{
    KeyringDbEnsureLocalKeyringForAppKey, KeyringDbEnsureLocalKeyringInDirectory,
    KeyringDbGenerateVaultDekForKeyring, KeyringDbLocalKeyEntryForAppIdFromStore,
    KeyringDbSetKeyringMemberSigningPublicKey, KeyringDbWriteKeyringDirectory,
};
#[cfg(test)]
pub(crate) use storage::keyring::{
    KeyringDbSaveNewProtectedLocalKeyring, KeyringDbSaveProtectedLocalKeyring,
};

pub(crate) use storage::keyring::{
    LocalKeyStoreDbLoadForStore, LocalKeyStoreDbValidateDirectoryBinding, LocalKeyStoreDbWrite,
};

pub(crate) use storage::indexed_db::{
    SentinelDbLoadSentinelGenesisShareDelivery, SentinelDbSaveSentinelGenesisShareDelivery,
};

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) use storage::auth_providers::ProviderDbWriteSnapshotAt;
pub(crate) use storage::auth_providers::{
    AuthProviderDatabase, ProviderDbReadRawSnapshotFromStore,
};

pub use passkey_browser::{BrowserCredentialCreationOptions, BrowserCredentialRequestOptions};
pub(crate) use passkey_browser::{
    BrowserPasskeyClient, BrowserPasskeyCreationOptions, BrowserPasskeyGetOptionalArray,
    BrowserPasskeyGetOptionalObject, BrowserPasskeyGetRequiredObject, BrowserPasskeyObservation,
    BrowserPasskeyPasskeyLabelWithDeviceId, BrowserPasskeyRequestOptions,
    BrowserPasskeySignalCurrentUserDetails,
};

pub(crate) use storage::github::GitHubStorageClient;

pub(crate) use storage::drive::DriveStorageClient;

pub(crate) use storage::extension_state::{
    ExtensionPairingDatabase, ExtensionPairingReconciliation,
};

pub(crate) use logger::LoggerState;

pub use application::ConfiguredVaultApplication;

pub(crate) use storage::session::VaultSessionLock;

pub(crate) use device_access::{
    BrowserDeviceAccessSnapshotForSessionWithProtected, BrowserDeviceVaultAccessForKeyring,
};
