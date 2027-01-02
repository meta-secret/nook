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
    clippy::uninlined_format_args
)]

/// Native descriptors owned by the vault and browser storage model.
pub struct VersionedTypes;

impl VersionedTypes {
    #[must_use]
    pub fn all() -> Vec<nook_app_common::VersionedObject> {
        use nook_app_common::Versioned;
        use vault::vault_format::StoredVaultYaml;
        vec![
            StoredVaultYaml::descriptor(),
            VaultStoreIdentity::descriptor(),
            VaultName::descriptor(),
            DeviceMode::descriptor(),
            VaultType::descriptor(),
            ReplicationType::descriptor(),
            SentinelConfiguration::descriptor(),
            VaultGenerationFormat::descriptor(),
            VaultGenerationStore::descriptor(),
            VaultGenerationValue::descriptor(),
            DeviceAccessProfile::descriptor(),
            PasskeySecret::descriptor(),
            vault_search_catalog::SecretSearchCatalogBucket::descriptor(),
        ]
    }
}

mod auth;
mod crypto;
mod errors;
pub mod format_history;
mod secrets;
pub mod simple_release;
mod sync;
mod vault;

pub(crate) use auth::{device_key_protection, enrollment, multi_device, website_login_save};
pub(crate) use crypto::{vault_crypto, vault_epoch_crypto};
pub use device_access::{
    AppProtectionAppBinding, AppProtectionAppBindingRequest, AuthenticatorGuidEvidence,
    DEVICE_ACCESS_PROFILE_VERSION, DEVICE_ACCESS_PROVIDER_LABEL_MAX_CHARS,
    DeviceAccessCredentialKind, DeviceAccessKeyringObservation, DeviceAccessKeyringState,
    DeviceAccessProfile, DeviceAccessProfileDecodeError, DeviceAccessProfileDecodeResult,
    DeviceAccessProfileTransitionError, DeviceAccessProfileV1, DeviceAccessProfileVersion,
    DeviceAccessProfileVersions, DeviceAccessProtectionKind, DeviceAccessProviderLabelError,
    DeviceCredentialProfile, KeyringAppInventory, KeyringAppInventoryError,
    KeyringAppInventoryErrorKind, KeyringKeyKind, KeyringVaultAppGrant, KeyringVaultAppGrantKind,
    KeyringVaultAppInventoryRequest, KeyringVaultLinks, KeyringVaultLinksRequest,
    PasskeyAccessProfile, PasskeyAuthenticatorAttachment, PasskeyBackupState,
    PasskeyBrowserObservation, PasskeyCreatedAtEvidence, PasskeyCreationCeremony,
    PasskeyKeeperKind, PasskeyLastUsedAtEvidence, PasskeyMetadataUnrecorded,
    PasskeyObservedBrowser, PasskeyObservedPlatform, PasskeyTransport,
    PersistedDeviceIdentityState, UnsupportedDeviceAccessProfileVersion, VerifiedVaultAccess,
};
pub use nook_auth2::MemberLabelState;
pub use nook_auth2::SecretCategory;
pub use nook_auth2::{RecordTypeDeclaration, RecordTypeDeclarationV1};
pub use secrets::secret_fingerprint::import::{
    CoalescedSecretImport, ImportCatalog, ImportCatalogMode, ImportProjection, ImportTarget,
    IncomingSecretImport, LiveSecretIndex, PreparedSecretImport, SecretImportChanges,
    SecretImportError, SecretImportStep,
};
pub use secrets::secret_fingerprint::{IdentityFingerprint, VersionFingerprint};
pub(crate) use secrets::{
    apple_passwords_import, authenticator, authenticator_issuer_hosts, bip39, bitwarden_import,
    chrome_passwords_import, credit_card, dashlane_import, google_authenticator_import,
    import_support, keepassxc_import, keeper_import, lastpass_import, onepassword_import,
    passkey_authenticator, password, personal_data, proton_pass_import, secret_types, secret_view,
    session,
};
pub use sync::cloud_checkpoint::{
    CloudCheckpointCipher, CloudCheckpointError, CloudCheckpointSize,
};
pub use sync::github_blob::GitHubObject;
pub(crate) use sync::{
    authorized_accounts, drive_vault_folder, key_in_use_addition, passkey_keyring_addition,
    provider_keyring_choice, provider_keyring_details, provider_keyring_join, provider_keyring_log,
    provider_keyring_recovery, provider_vault_access, provider_vault_join, provider_vault_listing,
    s3_protocol, sync_provider_credentials, sync_provider_store, validation, vault_access_check,
    vault_sync, vault_sync_state, vault_sync_store,
};
pub use vault::domain_numbers::*;
pub use vault::passkey_detail_read::{
    PasskeyDetailRead, PasskeyDetailReadError, PasskeyDetailReadErrorKind, ResolvedPasskeyDetails,
};
pub use vault::secret_history::{
    SecretHistory, SecretHistoryDevice, SecretHistoryError, SecretHistoryErrorKind,
    SecretHistoryLocalSigner, SecretHistoryOrigin, SecretHistoryRequest, SecretOriginDevice,
    SecretRevision,
};
pub use vault::vault_generation::{
    SimpleVaultSchema, VaultGenerationFormat, VaultGenerationFormatV1,
    VaultGenerationFormatVersions, VaultGenerationImage, VaultGenerationLineage,
    VaultGenerationMigrationError, VaultGenerationOpen, VaultGenerationRecordError,
    VaultGenerationRetention, VaultGenerationStore, VaultGenerationStoreV1,
    VaultGenerationStoreVersions, VaultGenerationValue, VaultGenerationValueV1,
    VaultGenerationValueVersions, VaultMigrationPlan, VerifiedVaultGeneration,
};
pub(crate) use vault::{
    database, device_access, keyring_health, vault_access_diagnostics, vault_architecture,
    vault_client_policy, vault_connect, vault_event_session, vault_format, vault_ids,
    vault_runtime_policy, vault_search_catalog, vault_sentinel_genesis, vault_sentinel_onboarding,
    vault_sentinel_unlock, vault_session, vault_session_cache, vault_wire,
};

pub use apple_passwords_import::{
    ApplePasswordsArchiveError, ApplePasswordsColumn, ApplePasswordsCsvInput,
    ApplePasswordsExportInput, ApplePasswordsImportError, ApplePasswordsImportPlan,
};
pub use authenticator::{
    AuthenticatorEnrollmentError, AuthenticatorEnrollmentErrorKind, AuthenticatorEnrollmentSave,
    AuthenticatorSecret, BackupCodeApplication, BackupCodeAttachMode, BackupCodeInput,
    EnrollmentOtpauthUri, EnrollmentQrPayload, MAX_AUTHENTICATOR_BACKUP_CODE_LEN,
    MAX_AUTHENTICATOR_BACKUP_CODES, NookAuthenticatorEnrollmentCandidate,
    NookAuthenticatorEnrollmentCandidateRequest, NookAuthenticatorEnrollmentCandidateSource,
    NookAuthenticatorEnrollmentCandidates, NookReviewedAuthenticatorLabels,
    NookReviewedAuthenticatorLabelsVerdict, OtpauthPreview, SetupKeyTextClassification,
    TotpAlgorithm, TotpCode, TotpDelivery, TotpDigits, TotpPeriod, TotpRemainingSeconds,
    TotpSecret, TotpUnixSeconds, VisibleSetupKeyText,
};
pub use authenticator_issuer_hosts::{
    AuthenticatorHostResolution, AuthenticatorIssuerHosts, AuthenticatorIssuerHostsError,
    AuthenticatorWebsiteHostRequest,
};
pub use bip39::UnsupportedMnemonicWordCount;
pub use bip39::{
    Bip39MnemonicWordCount, Bip39WordSequence, Bip39WordSequenceExpectedCount,
    Bip39WordSuggestionLimit, Bip39WordSuggestions,
};
pub use bitwarden_import::{
    BitwardenArgonField, BitwardenEncryptedExportError, BitwardenExport, BitwardenExportAccess,
    BitwardenImportError, BitwardenImportPlan, BitwardenKdfRange, UnsupportedBitwardenKdf,
};
pub use chrome_passwords_import::{
    ChromePasswordsColumn, ChromePasswordsCsvInput, ChromePasswordsImportError,
    ChromePasswordsImportPlan,
};
pub use credit_card::{CreditCardFields, CreditCardSecret};
pub use dashlane_import::{
    DashlaneArchiveError, DashlaneColumn, DashlaneExport, DashlaneImportError, DashlaneImportPlan,
};
pub use database::{Database, SecretRemoval};
pub use device_key_protection::{
    AwaitingPasskeyAssertion, ConfirmedDevicePassphrase, DeviceIdentityProtection,
    DeviceKeyProtectionSetup, DeviceKeyProtectionVersion, DevicePassphraseEntry,
    DevicePassphraseUnlock, GeneratedDevicePassphrase, PasskeyAssertionRequest,
    PasskeyDeviceIdentityMaterial, PasskeyDeviceProtectionMode, PasskeyIdentityUnlock,
    PasskeyMemberSigner, PasskeyProtectionInput, PasskeyRecordMetadata, PasskeyRecoveryInput,
    PasskeyRecoveryRequest, PasskeyRegistration, PasskeyRegistrationInput,
    PasskeyRegistrationOutcome, PasskeyRegistrationPrfOutput, WebAuthnCredentialId,
    WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle, WrappedDeviceIdentity,
};
pub use enrollment::{
    CheckedEnrollmentEnvelope, CheckedEnrollmentIssuance, DecryptedEnrollmentPayload, DriveInvite,
    DriveInviteError, DriveInvitePassphrase, DriveInviteRecipient, EnrollmentCodeEnvelope,
    EnrollmentEntryLabel, EnrollmentInvite, EnrollmentInviteVault, EnrollmentIssuance,
    EnrollmentIssueInput, EnrollmentKeyringTarget, EnrollmentLinkInput, EnrollmentProvider,
    EnrollmentProviderDataRef, EnrollmentProviders, GithubEnrollmentToken, InviteSigningSeed,
    OAuthAccountIdentity, OAuthFileEnrollment, PersonalEnrollmentProvider,
    PersonalEnrollmentProviderData, S3EnrollmentConnection, S3EnrollmentKey, S3EnrollmentLocation,
    SharedEnrollmentProvider, SharedEnrollmentProviderData,
};
pub use errors::{
    AgeCryptoError, AgeCryptoErrorKind, AnswerDefect, AppProtectionFailure, BrowserFailure,
    CryptoFailure, DatabaseError, DatabaseErrorKind, DeviceKeyProtectionError,
    DeviceKeyProtectionErrorKind, DeviceKeyProtectionField, DriveRequest,
    EncodedDeviceKeyProtectionField, EngineFailure, EnginePrecondition, EnrollmentError,
    EnrollmentErrorKind, EnrollmentField, EventError, EventErrorKind, EventResult, FailureReport,
    FailureReportRequest, FlowFailure, ForeignErrorClass, ForeignThrow, FormatFailure,
    GitHubRequest, ICloudRequest, InviteContinuation, InviteGrant, InviteJoinFailure,
    InviteJoinStep, InviteRefusal, LocalStoreFailure, MessageKey, MultiDeviceError,
    MultiDeviceErrorKind, NookFailure, PasskeyRefusal, PasswordError, PasswordErrorKind,
    ProtocolViolation, ProtonPassImportRefusal, ProviderAnswer, ProviderAnswerMismatch,
    ProviderFailure, ProviderFailureCause, ProviderJoinStep, ProviderRequest, ProviderSwitchBack,
    ProviderSyncFailure, ProviderSyncOrigin, RecoveryPassphraseErrorKind, Refusal, S3Request,
    SecretPayloadError, SecretPayloadErrorKind, SeedPhraseError, SessionError, SessionErrorKind,
    SignInFailure, StatusMeaning, TokenSource, TransportFailure, UnknownMessageKey,
    ValidationError, ValidationKind, VaultCryptoError, VaultCryptoErrorKind, VaultEpochError,
    VaultEpochErrorKind, VaultError, VaultFailure, VaultFormatError, VaultFormatErrorKind,
    VaultResult, VaultSyncError, VaultSyncErrorKind,
};
pub use errors::{
    DeviceIdentityError, DeviceKeyDecryptionError, DeviceKeyDerivationError, DeviceKeyRandomError,
    EnrollmentRandomError, JsonFailure, JsonInputError, KeyringControlError, ProtectionFieldError,
    SearchCatalogError, SearchCatalogSerializationError, SigningSeedError, SymmetricKeyError,
    VaultHistoryError, VaultRecordError, VaultRecordFailure, VaultRecordValidationError,
    VaultYamlError,
};
pub use errors::{GitHubRepositoryOutcome, ICloudViolation, VaultRecoveryErrorKind};
pub use errors::{PasskeyAction, PasskeyDisposition, PasskeyFailureReport, PasskeyFailureRequest};
pub use google_authenticator_import::{
    GoogleAuthenticatorImportError, GoogleAuthenticatorImportPlan,
    GoogleAuthenticatorMigrationInput, GoogleAuthenticatorMigrationQrCodeCount,
};
pub use import_support::{
    ImportedRecordCount, SecretImportCounts, SecretImportDuplicateCount, SecretImportLogContext,
    SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount,
};
pub use keepassxc_import::{
    KeePassXcColumn, KeePassXcCsvInput, KeePassXcImportError, KeePassXcImportPlan,
};
pub use keeper_import::{KeeperColumn, KeeperCsvInput, KeeperImportError, KeeperImportPlan};
pub use keyring_health::{
    BrowserExtensionInstallation, BrowserExtensionMembership, KeyringChecklistState,
    KeyringExtensionStep, KeyringHealth, KeyringHealthAssessment, KeyringHealthStage,
    KeyringNextStep, KeyringNudge, KeyringProtectionChecklist, KeyringProtectionProgress,
    KeyringProtectionStep, KeyringProtectionStepCount, KeyringProtectionTask,
    KeyringProtectionTaskState,
};
pub use lastpass_import::{
    LastPassColumn, LastPassCsvInput, LastPassHeaderError, LastPassImportError, LastPassImportPlan,
};
pub use nook_auth2::{
    CloudKitWebAuthToken, ContextBoundSentinelUnlock, CredentialGeneration,
    LOCAL_KEY_STORE_VERSION, LocalKeyProtection, LocalKeyStore, LocalKeyStoreEntry,
    LocalKeyStoreEntryRejection, LocalKeyStoreRejection, ProviderSecretText, RemovedLocalKey,
    S3KeyPrefix, S3KeyPrefixPath, SentinelUnlockPolicy, SentinelUnlockQuorum,
    SentinelUnlockReadiness, SentinelUnlockRejection, SentinelUnlockRequest,
    SentinelUnlockResponse, SentinelUnlockSession, SentinelUnlockStatus, SentinelUnlockVersion,
    WrappedAppKeyReplacement,
};
#[cfg(feature = "mock-passkey")]
pub use nook_auth2::{
    MemoryPasskeyAuthenticator, MockPasskeyAssertion, MockPasskeyAssertionRequest,
    MockPasskeyError, MockPasskeyRegistration, MockPasskeyRegistrationRequest, MockPasskeyResult,
    MockPasskeyUserAuthorization, StoredMockPasskey,
};
pub use nook_companion_core::{
    AuthenticationApprovalRequirement, AuthenticationOutcomeDecision,
    AuthenticationOutcomeElapsedMilliseconds, AuthenticationOutcomeObservation,
    AuthenticationOutcomeTimeoutMilliseconds, AuthenticationOutcomeVerdict,
    AuthenticationPageObservation, AuthenticationPageObservations,
    AuthenticationPilotPresentationCapability, AuthenticationSavedLoginCapability,
    AuthenticationWorkflowAction, AuthenticationWorkflowKind, AuthenticationWorkflowMatch,
    AuthenticationWorkflowRuntimeResponse, AuthenticationWorkflowRuntimeResponseDecodeError,
    AuthenticationWorkflowRuntimeResponseWire, AuthenticationWorkflowSnapshot,
    AuthenticationWorkflowSnapshotError, AuthenticationWorkflowSnapshotResponse,
    AuthenticationWorkflowSnapshotResponseDecodeError, AuthenticationWorkflowSnapshotResponseKind,
    AuthenticationWorkflowSnapshotResponseWire, AuthenticationWorkflowStage, BrowserOAuthProvider,
    DEFAULT_OUTCOME_EVIDENCE_TIMEOUT_MS, DEFAULT_SIMPLE_VAULT_URL, LoginContextObservation,
    MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT, MAX_AUTHENTICATION_WORKFLOW_OBSERVATIONS,
    OAuthOriginSupport, OAuthOriginUnsupportedReason, PageInputFieldObservation, PageInputType,
    VaultHostPolicyError, VaultHostPolicyErrorKind, WebsiteLoginMatchAvailability,
    WebsiteLoginMatchAvailabilityKind, WebsiteLoginMatchAvailabilityWire, WebsitePasskeyEvidence,
    WebsitePasskeyProposal,
};
pub use nook_companion_core::{
    AuthenticationFieldCount, AuthenticationPasskeyAccountCount,
    AuthenticationSavedLoginAccountCount, AuthenticationSemanticSubmitControlCount,
    AuthenticationWorkflowCurrentStep, AuthenticationWorkflowObservationIndex,
    AuthenticationWorkflowTotalSteps, ExtensionEventCount, ExtensionSyncProviderCount,
};
pub use nook_i18n::{AppLocale, SupportedAppLocale};
pub use onepassword_import::{
    OnePasswordArchiveError, OnePasswordEntry, OnePasswordExport, OnePasswordImportError,
    OnePasswordImportPlan, UnsupportedOnePasswordExportVersion,
};
pub use passkey_authenticator::{
    CheckedPasskeyAssertion, CheckedPasskeyRegistration,
    PasskeyAssertionRequest as WebsitePasskeyAssertionRequest, PasskeyAssertionResult,
    PasskeyAuthenticatorError, PasskeyCredentialDescriptor, PasskeyOrigin,
    PasskeyRegistrationRequest, PasskeyRegistrationResult, PasskeyRelyingParty,
    PasskeyRequestField, PasskeyUser, PasskeyUserVerification,
};
pub use personal_data::{
    AddressFields, AddressSecret, CalendarDate, CalendarDateError, CalendarMonth,
    DomesticAccountFields, DomesticAccountSecret, IdentityDocumentFields, IdentityDocumentKind,
    IdentityDocumentSecret, InternationalAccountFields, InternationalAccountSecret, PersonFields,
    PersonSecret,
};
pub use proton_pass_import::{
    ProtonPassDecryptor, ProtonPassExportError, ProtonPassImportError, ProtonPassImportInput,
    ProtonPassImportPlan, ProtonPassMessage, ProtonPassMessagePackFailure,
    ProtonPassPasskeyAlgorithm, ProtonPassPasskeyCurve, ProtonPassPasskeyField,
    ProtonPassPasskeyFormatVersion, ProtonPassPasskeyKeyParameter, ProtonPassPasskeyKeyType,
    ProtonPassPasskeyMember, ProtonPassPasskeySkip, ProtonPassPasskeySkipLabel,
    ProtonPassPasskeySkipReason, ProtonPassPasskeySkips, ProtonPassPlaintext,
};
pub use secret_types::{
    ApiKeySecret, FILE_ATTACHMENT_MAX_BYTES, FileAttachmentByteCount, FileAttachmentSecret,
    LoginSecret, PASSKEY_SECRET_VERSION, PasskeyCredentialKey, PasskeyPrivateKeyPkcs8,
    PasskeyPublicKeyCose, PasskeyRecordField, PasskeySecret, PasskeySecretV1, PasskeySecretVersion,
    PasskeySecretVersions, PasskeySignatureCount, SecretRecord, SecretType, SecretValue,
    SecureNoteSecret, SeedPhraseSecret, StoredRecordPayload, StoredSecretRecord,
    UnsupportedPasskeySecretVersion,
};
pub use secret_view::{
    AddressListItem, AddressSecretForm, AddressView, DomesticAccountListItem,
    DomesticAccountSecretForm, DomesticAccountView, IdentityDocumentListItem,
    IdentityDocumentSecretForm, IdentityDocumentView, InternationalAccountListItem,
    InternationalAccountSecretForm, InternationalAccountView, PersonListItem, PersonSecretForm,
    PersonView, PersonalDataView, PersonalFieldGroup, PersonalFieldKind, PersonalFillError,
    PersonalFillProjection, PersonalFillRecordType, PersonalFillValue, PersonalFillValues,
};
pub use secret_view::{
    ApiKeySecretForm, AuthenticatorBackupCodeCount, AuthenticatorGroupKeyRequest,
    AuthenticatorSecretForm, CredentialKind, CreditCardSecretForm, FileAttachmentSecretForm,
    FocusedLoginFillCredential, FocusedLoginFillError, FocusedLoginFillOrigin,
    FocusedLoginFillProjection, ListWebsiteHost, LoginHostMatch, LoginHostMatchRequest,
    LoginSecretForm, LoginWebsiteHost, PasskeyBackupStatus, PasskeyDetails, PasskeyDiscoverability,
    PasskeyKeyAlgorithm, PasskeyPublicKeyFingerprint, SecretFormFields, SecretGroupKey,
    SecretListItem, SecretListItemData, SecureNoteSecretForm, SeedPhraseSecretForm,
    SeedPhraseWordCount, WebsiteHost, WebsiteHostError,
};
pub use secrets::password_manager_import::{
    PasswordManagerExport, PasswordManagerImportError, PasswordManagerImportFailure,
    PasswordManagerImportPlan, PasswordManagerSource,
};
pub use vault_sentinel_onboarding::{
    AcceptedSentinelOnboarding, SentinelOnboardingIssuance, SentinelOnboardingPackage,
    SentinelOnboardingRecipient, SentinelOnboardingVersion, UnsupportedSentinelOnboardingVersion,
};
pub use vault_sync_state::{ManualProviderSync, VaultLastSync, VaultSyncUnixMilliseconds};
pub use website_login_save::{
    WebsiteLoginSaveCandidate, WebsiteLoginSaveDecision, WebsiteLoginSaveRequest,
};

pub use nook_auth2::{
    CheckedSentinelGenesisDelivery, CheckedSentinelGenesisResponse,
    EnrollmentKeyDerivationIterations, KeyringControlEpoch, MockPasskeyCredentialCount,
    PasswordCharacterCount, PasswordWorkFactor, ReadySentinelGenesis,
    SentinelGenesisDeliveryRecipient, SentinelGenesisIssued, SentinelGenesisLinkInput,
    SentinelGenesisParticipant, SentinelGenesisParticipantResponse, SentinelGenesisPolicy,
    SentinelGenesisPublicKeyAnnouncement, SentinelGenesisReadiness, SentinelGenesisRejection,
    SentinelGenesisRequest, SentinelGenesisResponder, SentinelGenesisSession,
    SentinelGenesisShareDelivery, SentinelGenesisVersion, SentinelParticipantCount,
    SentinelRecordCount, SentinelShareCount, SentinelShareIndex, SentinelThreshold,
};

pub use auth::keyring_control::{
    KeyringNameStatus, KeyringVaultEpochAction, KeyringVaultEpochStatus, ReplicatedKeyringStanding,
    ReplicatedMembershipProjection, ReplicatedMembershipRequest, VaultDeletionPlan,
    VaultDeletionRequest, VaultHolderRotation, VaultRevocationDue, VaultRevokedHolders,
};
pub use auth::keyring_control_snapshot::{
    KeyringControlSnapshot, KeyringControlSnapshotRequest, KeyringControlStanding,
    KeyringDeviceView, KeyringJoinRequestView, KeyringMemberApprovalView, KeyringMemberView,
    KeyringMountProvider, KeyringMountView, KeyringRecoveryPassphraseView, KeyringVaultView,
};
pub use auth::keyring_join::{
    KeyringJoinAnswer, KeyringJoinCompletion, KeyringJoinCompletionPlan, KeyringJoinKey,
    KeyringJoinProgress, KeyringMemberAdd,
};
pub use auth::keyring_vault_pairing::{KeyringVaultPairingPlan, KeyringVaultPairingRequest};
pub use auth::keyring_words::KeyringWords;

pub use auth::recovery_passphrase::{
    ConfirmedRecoveryPassphrase, InterruptedRecovery, PendingRecoveryPassphrase, RecoveredKeyring,
    RecoveredKeyringLabel, RecoveredKeyringName, RecoveryConfirmation, RecoveryPassphraseRecording,
    RecoveryPassphraseStart, RecoveryPassphraseUse, RecoveryPassphraseWrite,
};
pub use auth::vault_meta_actions::{
    DeviceAuthorization, EventGraphAuthorizationProjection, EventGraphDeviceAccess,
    EventGraphDeviceAccessRequest, MemberRecordProjection, SentinelMemberRecordProjection,
    SentinelMemberRecordProjectionRequest, VaultMetaGraphProjection, VaultMetaOperationApplier,
    VaultMetaOperationRequest, VaultReconciliation, VaultReconciliationCommit,
    VaultReconciliationRequest, VerifiedVaultReconciliation,
};
pub use multi_device::SimpleKeyringGenesisOperationsInput;
pub use nook_auth2::{
    AdoptedKeyringLabel, AppId, AppKey, AppKeyMembership, DirectoryMemberSigningUpdate,
    DirectoryOwnedVaultOpening, FreshKeyringNaming, Keyring, KeyringConnectionKey,
    KeyringConnectionKeyRequest, KeyringCreation, KeyringDirectory, KeyringDirectoryRejection,
    KeyringDirectoryResolution, KeyringDirectoryVaultKeys, KeyringId, KeyringInvitationBinding,
    KeyringInvitationBindingRequest, KeyringInviteId, KeyringMember, KeyringMemberSigningUpdate,
    KeyringPublicName, KeyringRejection, KeyringSelection, KeyringVaultBinding, KeyringVaultDek,
    KeyringVaultDekEpoch, KeyringVaultEventId, KeyringVaultKeyOpening, KeyringVaultKeys,
    LocalKeyRetirement, LocalKeyringLog, MemberDekEnvelope, PublicKeyringLabel, RecoveryRetirement,
    ReplicatedKeyringAddition, ReplicatedKeyringAdoption, ReplicatedKeyringMembership,
    ReplicatedVaultGrant, SentinelShareEnvelope, VaultMember,
};

pub use auth::creation_evidence::{
    CreatorDevice, CreatorDeviceRequest, KeyringCreationEvidence, VaultRegistrationEvidence,
};
pub use multi_device::{
    AuthEnvelopes, AuthRecordIssuance, ConnectAccessStatus, ExtensionJoinApproval, JoinRequest,
    JoinRequestApproval, JoinRequestDenial, JoinRequestIssuance, JoinedVault, MEMBER_RECORD_PREFIX,
    MemberEntry, OpenedSentinelShare, SENTINEL_SHARE_RECORD_PREFIX, SentinelKeyReconstruction,
    SentinelParticipantEntry, SentinelShareOpening, SentinelShareVersion, VaultKeys,
    VaultMetaRecord, VaultMetaState, VaultRecordView,
};
pub use nook_event_log::{
    CreationOrigin, CreationRpId, EventCopyComparison, KeyringProvenance, ObservedRpId,
};

pub use nook_event_log::{
    AppendEventInput, Base64EventDocument, CanonicalEventBodyBytes, CheckedRemoteEvent,
    ConcurrentEpochRotations, Ed25519Signature, EncryptedSecretPayload, EpochCheckpoint,
    EpochMetadataState, EpochRecord, EpochRecoveryDocuments, EpochRotationReason, EpochTransition,
    EpochVaultName, EventCount, EventFileName, EventGraph, EventGraphInsert, EventGraphInsertion,
    EventGraphRejection, EventGraphVaultArchitecture, EventId, EventInsertStatus, EventLookup,
    EventPendingReason, EventQuarantineReason, EventStorageBytes, EventStorageDocument,
    EventStorageText, GenesisImportPayload, GenesisImportRequest, GitBlobChecksum, GitObjectId,
    InvalidGitObjectId, KeyEpoch, LocalEventAppend, LocalEventAppendOutcome, LocalEventBytes,
    LocalEventStore, LocalEventStoreRejection, LocalEventWrite, LocalOutboxRemoval,
    LocalOutboxRemovalResult, LocalOutboxRemoved, LocalOutboxWrite, LocalRemoteUnion,
    LocalRemoteUnionOutcome, MultipartEvent, NativeHistory, NativePublication, ObservedHeads,
    ProjectedSecret, ProjectedSecretLifecycle, ProjectedSecretOrigin, ProjectedVaultName,
    ProjectionEpoch, RemoteEventBatch, RemoteEventLogClassification, RemoteEventWrites,
    RemoteStoreIdentity, SecretFingerprint, SecretReplacementConflict, SecurityConflict,
    SentinelShareIssuedPayload, SigningIdentity, VaultEvent, VaultEventBody,
    VaultEventSchemaVersion, VaultEventV2, VaultOperation, VaultProjection,
};
pub use nook_event_log::{
    CloudInventory, CloudInventoryCheckpoint, CloudInventorySave, CloudInventoryUpdate,
    ManifestAddition, ManifestChange, ManifestDocument, ManifestHead, ManifestPlacement,
    ManifestPublisher,
};
pub use nook_event_log::{
    CloudKitLocation, EventFile, EventLogFolder, EventPath, ExactKeyringSegment,
    KeyringSegmentError, NamespaceError, StoreSegmentError,
};
pub use nook_event_log::{
    EventLogLocation, EventLogNamespaceKind, KEYRING_LOG_DIR, KeyringApprovalRequest,
    KeyringControlInsertion, KeyringControlLog, KeyringControlMember, KeyringControlOperation,
    KeyringControlRejection, KeyringControlState, KeyringControlVault, KeyringEvent,
    KeyringEventBody, KeyringEventInsertStatus, KeyringEventSchemaVersion, KeyringEventSigning,
    KeyringGenesisRequest, KeyringInvite, KeyringInviteIssue, KeyringInviteJoin,
    KeyringJoinRequest, KeyringMemberAddition, KeyringMemberApprover, KeyringMemberKeys,
    KeyringMemberKind, KeyringMountTarget, KeyringNaming, KeyringProviderMount,
    KeyringRecoveryAddition, KeyringRecoveryApproval, KeyringRecoveryMember, KeyringVaultDekGrant,
    KeyringVaultDekLookup, KeyringVaultEpochDeks, KeyringVaultRegistration, MemberDevice,
    MemberSealedName, MemberVaultDek, OpenedVaultDek, PROVIDER_ROOT_DIR, PlacedNamespace,
    ProviderMountId, S3MountTarget, VaultAuthorizedRoster, VaultPlacement, VaultRosterMember,
};
pub use password::{
    GeneratedPassword, MAX_PASSWORD_LENGTH, MIN_PASSWORD_LENGTH, PasswordCharacterSet,
    PasswordGeneration, PasswordGenerationOptions, PasswordStrengthLevel,
};

pub use authorized_accounts::{
    AuthorizedAccount, AuthorizedAccountAddition, AuthorizedAccountEmail, AuthorizedAccountList,
    AuthorizedAccountRemoval, AuthorizedAccountRole, AuthorizedAccountStatus,
    DriveFolderPermissions, DrivePermissionObservation, DrivePermissionRole, DrivePermissionType,
    DrivePermissionUrlError, ICloudAcceptanceStatus, ICloudParticipantObservation,
    ICloudParticipantPermission, ICloudParticipantType, ICloudShareObservation, JoinerAccountCheck,
};
pub use drive_vault_folder::{
    DRIVE_FOLDER_MIME_TYPE, DriveMimeType, DriveVaultFolderLookup, DriveVaultFolderObservation,
    DriveVaultFolderSelection,
};
pub use key_in_use_addition::{
    KeyInUseAddition, KeyInUseApprover, KeyInUseMembership, ProviderKeyringKeyInUse,
};
pub use passkey_keyring_addition::{
    AddedKeyringSelection, PasskeyKeyringAdded, PasskeyKeyringAddition,
};
pub use provider_keyring_choice::{
    KeyringDecision, KeyringPasskeyCheck, KeyringSession, KeyringSetup, KeyringStanding,
    ProviderKeyringChoice, ProviderKeyringChoices,
};
pub use provider_keyring_details::{
    ProviderKeyringCreation, ProviderKeyringDetails, ProviderKeyringDevice, ProviderKeyringDevices,
    ProviderKeyringVault, ProviderListedKeyring, ProviderSiteHint, ProviderVaultRegistrar,
    ProviderVaultRegistration,
};
pub use provider_keyring_join::{
    AppliedKeyringWrite, KeyringJoinRequestPlan, KeyringJoinRequestWrite, PendingKeyringJoin,
    ProviderKeyringJoinRequest,
};
pub use provider_keyring_log::{
    ApplicantReservation, ListedKeyringLog, ListingAppKey, ListingKeyring, ListingLocalKeyring,
    ProviderKeyringJoin, ProviderKeyringLog, ProviderKeyringLogEvents, ProviderLogCount,
};
pub use provider_keyring_recovery::KeyringRecoveryOffer;
pub use provider_vault_access::{
    BrowserKeyringVault, BrowserVaultKeys, InspectedVaults, MissingVaultInspection,
    ProviderVaultAccess, ProviderVaultEvents, ProviderVaultInspection, ProviderVaultKeyholding,
    ProviderVaultStanding,
};
pub use provider_vault_join::ProviderVaultAccessRequest;
pub use provider_vault_listing::{
    BrowserNames, FilingKeyring, KnownKeyringName, KnownVaultName, NOOK_PROVIDER_ROOT_NAME,
    ProviderEventCount, ProviderInstant, ProviderKeyringDiscovery, ProviderVaultListing,
    ProviderVaultListingRequest, ProviderVaultName, ProviderVaultObservation, ProviderVaultSummary,
    ProviderVaultTime,
};
pub use s3_protocol::{
    S3ConditionalPlacementRead, S3EventAddress, S3ExistingEvent, S3HeadBody, S3HeadMarker,
    S3HeadNamespace, S3HeadPayload, S3HeadScope, S3HttpRequest, S3KeyringFolder, S3ListObjects,
    S3ListPage, S3ListedEvent, S3ListedKey, S3ListedNamespace, S3ListingContinuation,
    S3ManifestPage, S3ManifestPages, S3ObjectDeletion, S3ObjectListing, S3ObjectRead,
    S3ObjectUpload, S3ObjectWrite, S3Placement, S3PlacementAnswer, S3PlacementClaim,
    S3PlacementDelete, S3PlacementRemoval, S3PreviousSegment, S3PublisherHeads, S3RequestFailure,
    S3RequestSigner, S3Response, S3Segment, S3SegmentEntry, S3SegmentSize, S3SegmentWrite,
    S3SigningError, S3SigningFailure, S3VerifiedPlacementDelete,
};
pub use secrets::SecretRecordFilter;
pub use session::{
    AdmittedSecretAddition, BackupCodeReview, BackupSourceSelection, EncryptedSecretSession,
    FingerprintedSecretAddition, FingerprintedSecretReplacement, PlaintextSecretSession,
    PreparedEncryptedSecretReplacement, ReplaceSecretInput, ReplacementProjection,
    ReviewedAuthenticatorPayload, ReviewedBackupAttachment, SecretAdditionInput,
    SecretReplacementContent, SecretReplacementInput, SelectedAuthenticator,
};
pub(crate) use sync_provider_credentials::ProviderCredentialEncoding;
pub use sync_provider_credentials::{
    AGE_ARMOR_MARKER, AdmittedProviderRow, AuthenticatedRecipient, OpenedCredentials,
    ProviderCredentialAdmissionError, ProviderCredentialRejection, RecipientEnvelopes,
};
pub use sync_provider_store::{
    ActiveProviderCredentialsRequest, ActiveProviderLoginSetup, ActiveVaultProviderRows,
    ActiveVaultScope, AppProviderShare, AuthProvidersSnapshot, DeviceJoinReach,
    DraftStorageConnection, DuplicateCandidatePolicy, DuplicateProviderHandling,
    DuplicateProviderSelection, DuplicateSyncProvider, EnrollmentAudience,
    EnrollmentCredentialChoice, GithubDraft, GithubDraftForm, GithubDraftToken, GithubProvider,
    GoogleDriveAccess, GoogleDriveAuthorization, GoogleDriveAuthorizationCheck,
    GoogleDriveAuthorizationFreshness, GoogleDriveDraft, GoogleDriveFolder,
    GoogleDriveFolderBinding, GoogleDriveProvider, GoogleDriveSignIn, GoogleDriveSignInRequest,
    GuidedInviteSnapshot, ICloudAccess, ICloudDraft, ICloudProvider, ICloudShare,
    ICloudShareBinding, ICloudSignIn, ICloudSignInRequest, KeyringMountCapability,
    KeyringVaultReach, LocalFolderDraft, LocalFolderHandleId, LocalFolderName, LocalFolderProvider,
    LocalProviderRowChange, LocalProviderRowOutcome, LocalProviderRowRequest,
    LocalProviderSelection, ManagerStoreScopeRef, OAuthFileDraft, OAuthFileProvider,
    ProviderCredentialReadiness, ProviderDraft, ProviderDraftGap, ProviderDraftMismatch,
    ProviderEnrollmentRequest, ProviderEventFlushTarget, ProviderId, ProviderLabelLabels,
    ProviderReplicationTarget, ProviderRowNotFound, ProviderRows, ProviderSaveOutcome,
    ProviderSaveRequest, ProviderSaveSetup, ProviderSelection, ProviderSelectionPolicy,
    ProviderSelectionRequest, ProviderSetup, ProviderSignInUpdate, ProviderStorageDetailLabels,
    ProviderSyncCheckpoint, ProviderSyncMetadata, ProviderSyncRevision, ProviderSyncRevisionRef,
    ProviderSyncTimestamp, ProviderSyncedVaultVersion, ProviderVaultPlacement, ProviderVaultScope,
    RemoteEventFlushProviderRequest, S3Draft, S3SpareKeyAddition, S3SpareKeyRemoval,
    S3SpareKeyRequest, SharedEnrollmentAudience, SharedGrantProviderSelection,
    StagedStorageConnection, StorageConnection, StorageProvider, StoredGithubRepository,
    StoredProvider,
};
pub use validation::{
    DEFAULT_GITHUB_REPO_NAME, DriveEventParent, GithubPat, GithubPatMask, GithubRepoName,
    GoogleDriveFolderId, ICloudShareRole, ICloudShareTargetId, ICloudSharedTarget, OAuthFilePreset,
    OauthAccessToken, ProviderKind, ProviderSetupHeading, ProviderSetupNameRequest,
    ProviderTargetKey, ProviderValidationError, S3AccessKey, S3Connection, S3ConnectionDraft,
    S3DraftField, S3DraftFieldError, S3DraftValidation, S3EndpointService, S3KeyDraft,
    S3KnownService, S3Location, S3ServiceGuide, StorageMode,
};
pub use vault::passkey_device_hint::PasskeyDeviceHint;
pub use vault_access_check::{
    CheckedCredential, CheckedVaultEvents, CredentialCheckReport, GrantedVaultEvents,
    GrantedVaultNameRead, KeyringCheck, KeyringCheckOutcome, PasskeyAccessCheck, VaultCheck,
    VaultCheckOutcome,
};
pub use vault_access_diagnostics::{
    DiagnosticEpoch, ProjectionDiagnosticInput, VaultAccessDiagnosticRequest,
    VaultAccessDiagnosticsReport, VaultEncryptedPayloadCount, VaultEpochDiagnosticStatus,
    VaultEpochHistoryDiagnostic, VaultEventPayloadAccessDiagnostic, VaultKeyAccessDiagnostic,
    VaultKeyAccessDiagnosticStatus, VaultRecordDecryptabilityStatus, VaultSecretAccessDiagnostic,
};
pub use vault_architecture::{
    DeviceMode, DeviceModeV2, DeviceModeVersions, OnboardingType, ProviderJoinerIdentity,
    ProviderReplicationCapability, ReplicationSupport, ReplicationType, ReplicationTypeV2,
    ReplicationTypeVersions, SentinelConfiguration, SentinelConfigurationV1,
    SentinelConfigurationVersions, SentinelPolicy, SharedJoinerIdentityKind, SharedReplication,
    UnknownVaultConnectIntent, VaultApplication, VaultArchitecture, VaultConnectIntent, VaultType,
    VaultTypeV2, VaultTypeVersions,
};
pub use vault_client_policy::{
    ActiveVaultStore, DeviceIdentityInitializationMode, DeviceProtectionStatus,
    InvalidDeviceProtectionStatus, JoinEnrollmentState, ProviderSyncFailureHandling,
    ProviderSyncFreshness, ProviderSyncVisibility, SentinelVaultUnlockState,
    UnauthenticatedSyncDecision, VaultAccessObservation, VaultClientPolicy,
    VaultConnectGateDecision, VaultConnectProbeDecision, VaultEditDecision, VaultEditMessage,
    VaultEditTranslation, VaultStorageSyncDecision, VaultSwitchDecision,
    VaultSyncTimerStartDecision, VaultSyncTimerTickDecision,
};
pub use vault_connect::{
    LoadedVault, UnlockedVault, UnlockedVaultMaterial, VaultAccessStatus, VaultContent,
    VaultContentMetadata,
};
pub use vault_crypto::{VaultCrypto, VaultSessionCrypto};
pub(crate) use vault_epoch_crypto::{EpochCheckpointContents, VaultMetaRecordRewrap};
pub use vault_epoch_crypto::{
    RotatedVaultSecrets, SecretEpochReencryption, SignedRotationEvents, VaultKeyRotation,
    VaultNameEpochReencryption,
};
pub use vault_event_session::{
    EventPublicationDestination, VaultEpochRotated, VaultEventAppend, VaultEventAppended,
    VaultEventSession, VaultEventSessionRejection, VaultHydratedProjection, VaultOutboxFlush,
    VaultOutboxFlushed, VaultProjectionObservation, VaultProjectionRefresh,
    VaultSecurityEpochRotationInput, VaultSessionProjection,
};
pub use vault_format::{
    ProjectionMigration, VaultFormat, VaultFormatDocument, VaultLabelUpdate, VaultName,
    VaultNameRef, VaultNameV1, VaultNameVersions, VaultRecordSet, VaultStoreIdentity,
    VaultStoreIdentityRef, VaultStoreIdentityV1, VaultStoreIdentityVersions, VaultVersionWrite,
};
pub use vault_ids::{
    AUTH_KEY_ID_PREFIX, AuthKeyId, CompactToken, SECRET_ID_PREFIX, STORE_ID_PREFIX, SecretId,
    StoreId,
};
pub use vault_runtime_policy::{
    ClientRunMode, DEFAULT_VAULT_IDLE_TIMEOUT_MS, DEFAULT_VAULT_IDLE_WARNING_MS,
    DEFAULT_VAULT_SYNC_INTERVAL_MS, MIN_VAULT_IDLE_TIMEOUT_MS, MIN_VAULT_SYNC_INTERVAL_MS,
    RuntimeConfigValue, UnknownClientRunMode, VaultRuntimePolicy,
};
pub use vault_search_catalog::{
    EncodedSearchCatalogHint, EncryptedSearchCatalogBucket, ImportedSearchCatalogRow,
    ImportedSearchCatalogRowSource, ImportedSearchCatalogRows, LoginAccountMetadata,
    LoginAccountUsername, LoginAccountWebsiteUrl, PublishedSearchCatalogHintRequest,
    SECRET_SEARCH_CATALOG_BUCKET_COUNT, SearchCatalogBucketPayload, SearchCatalogHintAdmitRequest,
    SearchCatalogHintContext, SearchCatalogHintSignRequest, SecretSearchCatalog,
    SecretSearchCatalogChangeCount, SecretSearchCatalogReconcile, SignedSearchCatalogHint,
    SiteSecretOrigin,
};
pub use vault_sentinel_genesis::{
    SentinelDeliveryNotPending, SentinelGenesisOutput, SentinelGenesisPhase,
    StartSentinelGenesisArgs,
};
pub use vault_sentinel_unlock::SentinelUnlockSigning;
pub use vault_session::{
    DEFAULT_SECRET_PAGE_SIZE, MAX_SECRET_PAGE_SIZE, SecretPage, SecretTypeFilter,
    VaultSecretSession, VaultUserRecordBatch,
};
pub use vault_session_cache::{BoundProjectionCache, ProjectionCacheScope, VaultProjectionCache};
pub use vault_sync::{
    CommonContentHash, LocalVaultBlob, ProviderCheckpointText, RemoteVaultBlob,
    StoredCheckpointText, VaultContentHash, VaultSyncAction, VaultSyncBlob, VaultSyncComparison,
    VaultSyncSnapshot,
};
pub use vault_sync_store::{
    AdoptRemote, CompletedVaultFanOut, ExistingVaultStore, GuardedVaultWrite, LocalVaultStore,
    MemoryVaultStore, PreparedVaultSync, ProviderSyncAction, PushLocal, RejectedVaultFanOut,
    RejectedVaultSync, RejectedVaultWrite, RemoteVaultStore, RevisionGuardedWrite, RevisionTag,
    StoreRevision, SyncConflict, Unchanged, VaultSync, VaultSyncFanOut, VaultSyncPair,
    WrittenVaultStore,
};
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "serialization boundary: re-exports the validated digest type owned by nook-auth2"
    )
)]
pub use vault_wire::{
    AgeArmoredCiphertext, DecryptedPlaintext, DeviceIdentitySecret, DevicePublicKey,
    DeviceSigningPublicKey, IsoTimestamp, MemberLabel, OpaqueCiphertext, SecretPayloadYaml,
    Sha256Hex, SigningSeedHex, StoredVaultBlob, StoredVaultYaml, SymmetricKey,
};

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod test_support {
    use crate::{
        AppKey, GenesisMembersRecordsRequest, StoreId, StoredVaultYaml, VaultKeys, VaultMember,
        VaultNameRef, VaultRecordSet, VaultResult, VaultStoreIdentityRef, VaultSyncBlob,
        VaultSyncSnapshot, VaultVersion, VaultVersionWrite,
    };

    /// Real named projections distinguish independent edits without secret rows.
    #[derive(Clone, Copy)]
    pub(crate) enum SampleVault {
        Local,
        Remote,
        OtherStore,
    }

    impl SampleVault {
        pub(crate) const STORE: VaultStoreIdentityRef<'static> =
            VaultStoreIdentityRef::Assigned("store_AAAAAAAAAAA");

        pub(crate) fn snapshot(self, version: VaultVersion) -> VaultResult<VaultSyncSnapshot> {
            let store = match self {
                Self::Local | Self::Remote => Self::STORE,
                Self::OtherStore => VaultStoreIdentityRef::Assigned("store_BBBBBBBBBBB"),
            };
            let name = match self {
                Self::Local => VaultNameRef::Named("Local"),
                Self::Remote | Self::OtherStore => VaultNameRef::Named("Remote"),
            };
            let yaml = VaultRecordSet::serialize_yaml_with_name(
                &[],
                store,
                name,
                VaultVersionWrite::Version(version),
            )?;
            Ok(VaultSyncBlob::try_from(yaml)?.into())
        }
    }

    pub(crate) fn simple_genesis_projection() -> VaultResult<(VaultKeys, AppKey, StoredVaultYaml)> {
        let keys = crate::VaultKeys::generate()?;
        let identity = AppKey::generate();
        let mut records = vec![identity.auth_record(&keys.secrets_key, &keys.members_key)?];
        records.extend(VaultMember::genesis_members_records(
            GenesisMembersRecordsRequest {
                identity: &identity,
                members_key: &keys.members_key,
                enrolled_at: "2026-06-28T00:00:00Z",
            },
        )?);
        let store_id = StoreId::generate()?;
        let yaml = VaultRecordSet::serialize_yaml_with_store(
            &records,
            VaultStoreIdentityRef::Assigned(store_id.as_str()),
            VaultVersionWrite::Initial,
        )?;
        Ok((keys, identity, yaml))
    }
}

pub use nook_auth2::{
    AssessConnectAccessRequest, BuildMembersRecordsRequest, DecryptMemberEntryRequest,
    EncryptMemberEntryRequest, GenesisMembersRecordsRequest, KeyringVaultGenesisRecordsRequest,
    MemberFromIdentityRequest, PendingJoinForDeviceRequest, RenameVaultMemberRequest,
    ReplaceMemberRecordsRequest, ResolveMemberRosterRequest, RevokeVaultMemberRequest,
};

pub use nook_auth2::RosterAddMemberRequest;

pub use nook_auth2::{
    CreateSentinelRootShareRecordsForRecipientsRequest, CreateSentinelRootShareRecordsRequest,
};

pub use nook_i18n::{
    LookupTranslationRequest, TranslateFromCatalogRequest, TranslateRequest,
    TranslateWithReplacementsRequest, TranslationCatalog, TranslationLookup,
};

pub use nook_companion_core::AuthenticationControlText;

pub use nook_companion_core::{
    AuthenticationRouteEvidence, AutocompleteTokenQuery, CredentialUpdateRouteEvidence,
    OneTimeCodeRouteEvidence,
};

pub use nook_companion_core::PasskeyControlMarking;

pub use nook_companion_core::{
    AuthenticationBackupCodesEvidence, AuthenticationEnrollmentObservation,
};

pub use nook_companion_core::BackupCodePageText;

pub use nook_companion_core::{VaultHostObservation, VaultHostPolicy};

pub use vault_client_policy::{
    JoinConnectEnrollment, JoinConnectRequest, JoinConnectSource, UnknownJoinEnrollmentState,
};

pub use sync_provider_store::{AuthProviderPersistenceMode, AuthProviderPersistenceRequest};

pub use sync_provider_store::{
    SharedGrantProviderOutcome, SharedGrantProviderRequest, SharedStorageTargetSelection,
};

pub use nook_companion_core::BackupCodeCandidatePresence;

pub use vault_client_policy::{
    AddProviderPromptState, DeviceProtectionReadiness, EditBlockMessageRequest,
    EditBlockReasonRequest, EditsBlockedRequest, LocalVaultPresence, ManualSyncHasTargetRequest,
    ProviderSetupState, RemoteVaultCredentialPresence, ShouldAutoConnectAfterApprovalRequest,
    ShouldAutoUnlockRequest, ShouldShowLoginVaultPickerRequest, ShouldSyncFromProvidersRequest,
    SyncActivityVisibleRequest, UnauthenticatedSyncDecisionRequest, VaultAuthenticationState,
    VaultConnectProbeDecisionRequest, VaultFanOutSyncState, VaultIdleExpiration,
    VaultInviteActivity, VaultJoinApprovalWait, VaultProviderSyncState, VaultSaveActivity,
    VaultSecretCreationPermission, VaultSelectionState, VaultSessionLockIntent,
    VaultStorageSyncDecisionRequest, VaultSwitchTargetRequest, VaultSyncActivity, VaultSyncChange,
    VaultSyncIntent, VaultSyncTimerStartDecisionRequest, VaultSyncTimerTickDecisionRequest,
    VaultVerificationState,
};

pub use device_access::DeviceSessionLockState;
pub use vault_connect::VaultGenesisIntent;
pub use vault_runtime_policy::RuntimeTestCapabilityExposure;

pub use vault_architecture::{
    SentinelPolicyDraft, SentinelPolicyDraftAdmission, SentinelPolicyDraftEvaluation,
};

pub use nook_companion_core::ImportedExtensionEventLog;

pub use nook_auth2::{
    RecoveryPassphraseError, RecoveryStrength, RecoveryWordCount, RecoveryWordPosition,
    RecoveryWordTyping, TypedRecoveryWords,
};
