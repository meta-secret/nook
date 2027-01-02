//! Portable auth-companion heuristics and vault host/OAuth origin policy.
//!
//! Kept free of vault crypto and sync so a tiny companion WASM package can link
//! this crate without the full `nook-core` graph.

#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![allow(
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::uninlined_format_args
)]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_raw_numeric_api_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]

mod account_picker_authorization;
mod authentication_outcome_response;
mod authentication_workflow;
mod authentication_workflow_response;
mod authenticator_backup_attach_response;
mod authenticator_code_response;
mod authenticator_enrollment_response;
mod authenticator_options_response;
mod authenticator_picker_open_response;
mod authenticator_preview_response;
mod backup_code_candidates;
mod browser_tab_target;
mod companion_pairing;
pub mod credential_fill;
pub mod personal_field_classification;
pub use personal_field_classification::{
    ClassifiedPersonalField, PersonalFieldClassification, PersonalFieldEvidence,
    PersonalFieldGroup, PersonalFieldKind, PersonalFillField, PersonalFillOpportunity,
    PersonalFillPlan, PersonalFillScope, PersonalFillUnavailability,
};
mod autocomplete_detail;
pub use autocomplete_detail::AutocompleteDetail;
mod domain_numbers;
mod extension_consent;
mod extension_pairing_state;
mod extension_persistence;
mod extension_session_protocol;
mod extension_session_status_response;
mod extension_vault_event;
mod generated_password_response;
mod login_save;
mod oauth_origin_policy;
mod outcome_evidence;
pub use login_save::*;
mod page_field_classification;
pub use page_field_classification::browser::{
    BrowserPageInput, IdleAuthenticationTextDependencies, IndexedPageInputClassification,
    PageInputClassification, PageInputContext, PageInputFieldRequest, PageInputLabel,
    PageInputsClassification, PageInputsObservation,
};
mod simple_vault_target;
mod site_secret_listing;
mod vault_host_policy;
mod website_login_options_response;
mod website_login_save_offer_response;
mod website_passkey_account_list;
mod website_passkey_proposal;

pub use nook_auth2::StoreId;

pub use site_secret_listing::{
    SitePageNeed, SiteSecretAccount, SiteSecretAction, SiteSecretActionLabels, SiteSecretEmptyHint,
    SiteSecretItem, SiteSecretItemId, SiteSecretKeyring, SiteSecretKeyringDevice,
    SiteSecretKeyringName, SiteSecretKind, SiteSecretListing, SiteSecretListingRequest,
    SiteSecretListingSummary, SiteSecretMatches, SiteSecretMessageKey, SiteSecretRow,
    SiteSecretSavedHost, SiteSecretSection, SiteSecretSectionContent, SiteSecretTitle,
    SiteSecretVault, SiteSecretVaultLabel, SiteSecretVaultName, SiteSecretVaults,
};

pub use account_picker_authorization::{
    AccountPickerAuthorizationLifecycle, AccountPickerAuthorizationTransition, CleanupEvidence,
    CleanupTransitionError, CleanupTransitionOutcome,
};
pub use authentication_outcome_response::{
    AuthenticationOutcomeResponse, AuthenticationOutcomeResponseDecodeError,
    AuthenticationOutcomeResponseKind, AuthenticationOutcomeResponseWire,
};
pub use authentication_workflow::{
    AuthenticationAdvanceControlEvidence, AuthenticationApprovalRequirement,
    AuthenticationAuthenticatorObservationFacts, AuthenticationAuthenticatorSetupBatch,
    AuthenticationAuthenticatorSetupBatchError, AuthenticationAuthenticatorSetupCopy,
    AuthenticationAuthenticatorSetupCopyError, AuthenticationAuthenticatorSetupEvidence,
    AuthenticationAuthenticatorSetupObservation, AuthenticationBackupCodesObservation,
    AuthenticationCeremonyContextObservation, AuthenticationCeremonyObservationFacts,
    AuthenticationCredentialSubmissionFacts, AuthenticationCredentialSubmissionObservation,
    AuthenticationDetailedAdvanceControlObservation,
    AuthenticationDetailedPasskeyControlCandidateObservation,
    AuthenticationDetailedPasskeyControlObservation, AuthenticationDisclosureControlDecision,
    AuthenticationDisclosureObservationSchemaVersion, AuthenticationEnrollmentEvidence,
    AuthenticationFieldObservationFacts, AuthenticationFormObservationPriority,
    AuthenticationImplicitSubmitActuationObservation, AuthenticationManualCheckpoint,
    AuthenticationObservationBindingError, AuthenticationObservationBindingToken,
    AuthenticationOneTimeCodeProgressionEvidence, AuthenticationPageObservation,
    AuthenticationPageObservationFacts, AuthenticationPageObservationFactsBatch,
    AuthenticationPageObservations, AuthenticationPasskeyAccountAvailability,
    AuthenticationPasskeyControlObservation, AuthenticationPasskeyEvidence,
    AuthenticationPilotPresentationCapability, AuthenticationQrMediaObservation,
    AuthenticationSavedLoginCapability, AuthenticationWorkflowAction, AuthenticationWorkflowKind,
    AuthenticationWorkflowMatch, AuthenticationWorkflowSnapshot,
    AuthenticationWorkflowSnapshotError, AuthenticationWorkflowStage,
    AuthenticationWorkflowTagError, CurrentAuthenticationDisclosureControlRequest,
    InvalidAuthenticationFormPriority, InvalidWorkflowProgress,
    MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT, MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS,
    VersionedAuthenticationDisclosureControlObservation,
};
pub use authentication_workflow_response::{
    AuthenticationWorkflowRoutingResponse, AuthenticationWorkflowRoutingResponseWire,
    AuthenticationWorkflowRuntimeResponse, AuthenticationWorkflowRuntimeResponseDecodeError,
    AuthenticationWorkflowRuntimeResponseWire, AuthenticationWorkflowSelectedFacts,
    AuthenticationWorkflowSelectedFactsWire, AuthenticationWorkflowSnapshotResponse,
    AuthenticationWorkflowSnapshotResponseDecodeError, AuthenticationWorkflowSnapshotResponseKind,
    AuthenticationWorkflowSnapshotResponseWire, AuthenticationWorkflowSnapshotWire,
    WebsiteLoginMatchAvailability, WebsiteLoginMatchAvailabilityKind,
    WebsiteLoginMatchAvailabilityWire, WebsiteLoginMatchCountWire, WidgetLoginDescription,
    WidgetLoginMatches,
};
pub use authenticator_backup_attach_response::{
    AuthenticatorBackupAttachResponse, AuthenticatorBackupAttachResponseDecodeError,
    AuthenticatorBackupAttachResponseKind, AuthenticatorBackupAttachResponseWire,
};
pub use authenticator_code_response::{
    AuthenticatorCodeExpiryEpochMilliseconds, AuthenticatorCodeResponse,
    AuthenticatorCodeResponseDecodeError, AuthenticatorCodeResponseKind,
    AuthenticatorCodeResponseWire,
};
pub use authenticator_enrollment_response::{
    AuthenticatorEnrollmentConfirmResponse, AuthenticatorEnrollmentConfirmResponseKind,
    AuthenticatorEnrollmentConfirmResponseWire, AuthenticatorEnrollmentResponseDecodeError,
    AuthenticatorEnrollmentStageResponse, AuthenticatorEnrollmentStageResponseKind,
    AuthenticatorEnrollmentStageResponseWire,
};
pub use authenticator_options_response::{
    AuthenticatorOptionsResponse, AuthenticatorOptionsResponseDecodeError,
    AuthenticatorOptionsResponseKind, AuthenticatorOptionsResponseWire, WebsiteAuthenticatorOption,
};
pub use authenticator_picker_open_response::{
    AuthenticatorPickerOpenResponse, AuthenticatorPickerOpenResponseDecodeError,
    AuthenticatorPickerOpenResponseKind, AuthenticatorPickerOpenResponseWire,
};
pub use authenticator_preview_response::{
    AuthenticatorEnrollmentPreview, AuthenticatorPreviewResponse,
    AuthenticatorPreviewResponseDecodeError, AuthenticatorPreviewResponseKind,
    AuthenticatorPreviewResponseWire,
};
pub use browser_tab_target::{
    BrowserTabTarget, BrowserTabUrl, BrowserTabUrlObservation, WebTabDisplayHost, WebTabOrigin,
    WebTabTarget,
};
pub use companion_pairing::{
    AdmittedCompanionPairingApproval, AuthorizedCompanionPairingApproval,
    AuthorizedCompanionWebsitePairing, CompanionExtensionPairingEndpoint, CompanionPairingApproval,
    CompanionPairingApprovalAttempt, CompanionPairingDigestError,
    CompanionPairingEpochMilliseconds, CompanionPairingError, CompanionPairingErrorKind,
    CompanionPairingFailure, CompanionPairingInstallation, CompanionPairingIssue,
    CompanionPairingProviderManifestDigest, CompanionPairingRequest,
    CompanionPairingRequestObservation, CompanionPairingWebsiteAuthorization,
    CompanionPairingWebsiteAuthorizationOutcome, CompanionWebsitePairingEndpoint,
    ConsumedCompanionPairingAuthority,
};
pub use domain_numbers::{
    AuthenticationFieldCount, AuthenticationOutcomeElapsedMilliseconds,
    AuthenticationOutcomeTimeoutMilliseconds, AuthenticationPasskeyAccountCount,
    AuthenticationSavedLoginAccountCount, AuthenticationSemanticSubmitControlCount,
    AuthenticationWorkflowCurrentStep, AuthenticationWorkflowObservationIndex,
    AuthenticationWorkflowTotalSteps, CompanionEpochMilliseconds, ExtensionEventCount,
    ExtensionSyncProviderCount, InvalidCompanionEpochMilliseconds,
};
pub use extension_consent::{
    ExtensionConsentApprovalAvailability, ExtensionConsentEvent, ExtensionConsentObservation,
    ExtensionConsentPhase, ExtensionConsentTransitionFailure, ExtensionConsentTransitionOutcome,
    ExtensionConsentTransitionRequest, ExtensionConsentVaultReadiness,
};
pub use extension_pairing_state::{
    ActiveExtensionVault, AuthorizedExtensionGrant, CreateExtensionPairingStateInput,
    EXTENSION_GRANT_KEY_PREFIX, EXTENSION_KEYRING_KEY_PREFIX, EXTENSION_SETUP_KEY,
    ExtensionActiveVaultScope, ExtensionConnectScope, ExtensionDefaultVaultSelectionInput,
    ExtensionEventLogProjection, ExtensionGrantAuthority, ExtensionGrantAuthorityRequest,
    ExtensionPairingApprovalEpochMilliseconds, ExtensionPairingEntry,
    ExtensionPairingGrantApproval, ExtensionPairingGrantRemovalInput, ExtensionPairingRecord,
    ExtensionPairingState, ExtensionPairingStateError, ExtensionPairingVaultType,
    ExtensionReadySetup, ExtensionReadySetupStatus, ExtensionSetupAfterRemoval,
    ExtensionVaultConnection, GrantAuthorityResponseError, GrantAuthorityResponseJson,
    ImportedExtensionEventLog, ImportedExtensionEventLogReceipt, PairingDirectory,
    PairingRecordDecodeError, PairingStorageJson, RefreshExtensionPairingGrantInput,
    SelectedExtensionPairingGrant, StoredExtensionKeyring, StoredExtensionPairingGrant,
    UnknownExtensionConnectScope, UnknownExtensionPairingVaultType,
};
pub use extension_persistence::{
    ExtensionPersistenceArea, ExtensionPersistenceDatabaseState, ExtensionPersistenceObservation,
    ExtensionPersistenceStoreState, InvalidExtensionPersistenceArea,
};
pub use extension_session_protocol::{
    DevicePassphraseDisplayError, DevicePassphraseSetupResponse, ExtensionEventLogRecord,
    ExtensionSessionRequest, ExtensionSessionRequestValidation, ExtensionSessionRequestWire,
    ExtensionVaultEventLogFailure, ExtensionVaultEventLogGrantDecision,
    ExtensionVaultEventLogGrantDecodeRequest, ExtensionVaultEventLogRequest,
    ExtensionVaultEventLogRequestMessage, ExtensionVaultEventLogResponse,
    ExtensionVaultEventLogResponseAdmission, ExtensionVaultEventLogResponseDecodeRequest,
    ExtensionVaultEventLogResponseError, LoginPickerOpenResponse,
    LoginPickerOpenResponseDecodeError, LoginPickerOpenResponseWire, SessionSecretText,
    SubmittedLoginSaveTarget, SubmittedWebsiteLoginSaveRequest,
};
pub use extension_session_status_response::{
    ExtensionSessionDeviceProtectionStatusWire, ExtensionSessionDeviceResponse,
    ExtensionSessionDeviceWire, ExtensionSessionOperationError,
    ExtensionSessionOperationResponseWire, ExtensionSessionStatus,
    ExtensionSessionStatusAvailability, ExtensionSessionStatusResponseWire,
    InvalidSessionDeviceProtectionStatus,
};
pub use extension_vault_event::ExtensionVaultEventPayload;
pub use generated_password_response::{
    GeneratedPasswordResponse, GeneratedPasswordResponseDecodeError, GeneratedPasswordResponseKind,
    GeneratedPasswordResponseWire,
};
pub use oauth_origin_policy::{
    BrowserOAuthLocation, BrowserOAuthLocationEvidence, BrowserOAuthProvider, OAuthOriginSupport,
    OAuthOriginUnsupportedReason,
};
pub use outcome_evidence::{
    AuthenticationOutcomeClassification, AuthenticationOutcomeDecision, AuthenticationOutcomeError,
    AuthenticationOutcomeObservation, AuthenticationOutcomeVerdict,
    DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS,
};
pub use page_field_classification::{
    AuthenticationAdvanceControlDecision, AuthenticationAdvanceControlObservation,
    AuthenticationUsernameEvidence, PageControlActionability, PageControlOwnership,
    PageControlSemantics, PageControlSubmissionDestinationSource, PageControlSubmissionMethod,
};
pub use page_field_classification::{
    CanonicalControlDestination, ControlDestinationEvidence, InvalidControlDestination,
    LoginContextObservation, MAX_AUTHENTICATION_CONTROL_TEXT_BYTES,
    MAX_AUTHENTICATION_DESTINATION_TEXT_BYTES, OneTimeCodeEntryEvidence, OneTimeCodeEntrySignals,
    PageInputCharacterLimit, PageInputFieldObservation, PageInputMaxLength, PageInputMode,
    PageInputPattern, PageInputType, PageSecondFactorRoute,
};
pub use simple_vault_target::{
    ExtensionIdentityDisplayQualifier, ExtensionIdentityScope, ExtensionIdentitySeedQualifier,
    ExtensionMetadataFileName, ExtensionPackageDistribution, ExtensionPackageHost,
    KnownSimpleVault, ProductionSimpleVaultTargetError, SimpleVaultBaseUrl, SimpleVaultHost,
    SimpleVaultTarget, SimpleVaultTargetError, SimpleVaultTargetInput,
};
pub use vault_host_policy::{
    DEFAULT_SIMPLE_VAULT_URL, VaultHostPolicyError, VaultHostPolicyErrorKind, VaultSchemeError,
};
pub use website_login_options_response::{
    WebsiteLoginAccountOption, WebsiteLoginOptions, WebsiteLoginOptionsDecodeError,
    WebsiteLoginOptionsWireValue,
};
pub use website_login_save_offer_response::{
    WebsiteLoginSaveActionResponse, WebsiteLoginSaveOfferResponse,
    WebsiteLoginSaveOfferResponseDecodeError, WebsiteLoginSavePendingResponse,
};
pub use website_passkey_account_list::{
    WebsitePasskeyAccount, WebsitePasskeyAccountList, WebsitePasskeyAccountListKind,
    WebsitePasskeyAccountListWire,
};
pub use website_passkey_proposal::{WebsitePasskeyEvidence, WebsitePasskeyProposal};

pub use page_field_classification::AuthenticationContainerIdentity;
pub use page_field_classification::AuthenticationControlText;

pub use page_field_classification::{
    AuthenticationRouteEvidence, AutocompleteTokenQuery, CredentialUpdateRouteEvidence,
    OneTimeCodeRouteEvidence,
};

pub use page_field_classification::PasskeyControlMarking;

pub use authentication_workflow::{
    AuthenticationBackupCodesEvidence, AuthenticationEnrollmentObservation,
};

pub use backup_code_candidates::{
    AuthenticationBackupCodeExtraction, AuthenticationBackupCodeExtractionRequest,
    AuthenticationBackupCodeText, AuthenticationBackupCodeTextError, BackupCodeCandidates,
    BackupCodePageText,
};

pub use vault_host_policy::{
    SentinelVaultMatch, VaultAppBaseSelection, VaultHostObservation, VaultHostPolicy,
};

pub use authentication_workflow::{
    AuthenticationRecoveryCopyEvidence, AuthenticationRecoveryCopyRequest,
    AuthenticationWorkflowSnapshotTransport, AuthenticationWorkflowTransportAdmission,
    AuthenticationWorkflowTransportPayload, AuthenticationWorkflowTransportType,
};

mod passkey_session_material;
pub use passkey_session_material::*;

mod recovery_code_language;
pub use recovery_code_language::BackupCodeCandidatePresence;

pub use page_field_classification::PageLoginContext;

mod authentication_navigation_path;
pub use authentication_navigation_path::{
    AuthenticationNavigationPath, AuthenticationNavigationPathObservation,
    AuthenticationNavigationPathProjection, AuthenticationNavigationPathRequest,
    AuthenticationOutcomePathname, AuthenticationOutcomePathnameError,
};
pub use authentication_workflow::{
    AuthenticationDisplayProgress, AuthenticationLoginChecklistActivity,
    AuthenticationLoginChecklistMessageKey, AuthenticationLoginChecklistObservation,
    AuthenticationLoginChecklistOutcomePolling, AuthenticationLoginChecklistPresentation,
    AuthenticationLoginChecklistProjection, AuthenticationLoginChecklistResult,
    AuthenticationLoginChecklistRow, AuthenticationLoginChecklistRowState,
    AuthenticationLoginChecklistState, AuthenticationLoginChecklistStatus,
    AuthenticationLoginChecklistStep, AuthenticationWorkflowActivity,
    AuthenticationWorkflowProgress, AuthenticatorEnrollmentProgress,
    PasswordWorkflowActivityEvidence, PasswordWorkflowActivityPresentation,
};
pub use authentication_workflow_response::SavedLoginActionPresentationRequest;
pub use extension_pairing_state::ImportedExtensionEventLogError;
pub use page_field_classification::AuthenticationControlTransportability;

mod authenticator_session_response;
pub use authenticator_session_response::*;

pub use authentication_workflow::{
    ApprovedAuthenticationWorkflowDecision, ApprovedAuthenticationWorkflowRevalidation,
};
