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
    clippy::doc_markdown,
    clippy::double_must_use,
    clippy::elidable_lifetime_names,
    clippy::items_after_test_module,
    clippy::manual_let_else,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::needless_borrow,
    clippy::needless_lifetimes,
    clippy::needless_pass_by_value,
    clippy::needless_raw_string_hashes,
    clippy::redundant_field_names,
    clippy::result_large_err,
    clippy::return_self_not_must_use,
    clippy::single_match,
    clippy::single_match_else,
    clippy::too_many_lines,
    clippy::uninlined_format_args,
    clippy::wildcard_imports
)]

//! Portable vault authentication and key-access primitives.
//!
//! This crate owns the browser-independent security layer for Nook vaults:
//! device identities, keyrings, passkey-PRF wrapping after the platform ceremony,
//! member authorization rows, and the vault key material
//! those mechanisms resolve. Storage providers and replication stay outside
//! this crate.

mod member_label;
pub use member_label::MemberLabelState;
mod errors;

mod auth;
mod crypto;
mod ids;
mod records;
mod s3_key_prefix;
mod wire;

pub use s3_key_prefix::{S3KeyPrefix, S3KeyPrefixPath, S3KeyPrefixV1, S3KeyPrefixVersions};

pub use auth::device_key_protection::{
    AwaitingPasskeyAssertion, BrowserCredentialId, BrowserPrfInput, BrowserUserHandle,
    ConfirmedDevicePassphrase, CredentialFingerprint, CredentialHint, CredentialLabel,
    CredentialLabelPresence, DeviceCipher, DeviceIdentityProtection, DeviceKeyProtectionSetup,
    DeviceKeyProtectionVersion, DevicePassphraseDisplay, DevicePassphraseEntry,
    DevicePassphraseUnlock, DeviceProtectionMode, GeneratedDevicePassphrase,
    PasskeyAssertionRequest, PasskeyDeviceIdentityMaterial, PasskeyIdentityUnlock, PasskeyKdf,
    PasskeyMemberSigner, PasskeyProtectionInput, PasskeyRecordMetadata, PasskeyRecoveryInput,
    PasskeyRecoveryRequest, PasskeyRegistration, PasskeyRegistrationInput,
    PasskeyRegistrationOutcome, PasskeyRegistrationPrfOutput, UserHandleFingerprint,
    WebAuthnCredentialId, WebAuthnPrfInput, WebAuthnPrfOutput, WebAuthnUserHandle,
    WrappedDeviceIdentity, WrappedDeviceIdentityV2, WrappedDeviceIdentityV3,
    WrappedDeviceIdentityVersions, WrappedDeviceMode,
};
pub use auth::enrollment::{
    CheckedEnrollmentEnvelope, CheckedEnrollmentIssuance, DecryptedEnrollmentPayload,
    EnrollmentCipher, EnrollmentCodeEnvelope, EnrollmentEmail, EnrollmentEntryLabel,
    EnrollmentInvite, EnrollmentInviteVault, EnrollmentIssuance, EnrollmentIssueInput,
    EnrollmentKdf, EnrollmentKeyringTarget, EnrollmentLinkInput, EnrollmentProvider,
    EnrollmentProviderDataRef, EnrollmentProviders, GithubEnrollmentToken, InviteSigningSeed,
    JoinerIdentityKind, OAuthAccountIdentity, OAuthFileEnrollment, PersonalEnrollmentProvider,
    PersonalEnrollmentProviderData, S3EnrollmentConnection, S3EnrollmentKey, S3EnrollmentLocation,
    SharedEnrollmentProvider, SharedEnrollmentProviderData, SharedOAuthPreset, SharedProviderType,
};
pub use auth::keyring::{
    Keyring, KeyringId, KeyringInviteId, KeyringMember, KeyringMemberKeyBinding,
    KeyringMemberSigningUpdate, KeyringRejection, KeyringVaultAppEnvelopes, KeyringVaultBinding,
    KeyringVaultDek, KeyringVaultDekEpoch, KeyringVaultKeyOpening, KeyringVaultKeys,
    MemberDekEnvelope, MemberVaultEnvelopes,
};
pub use auth::keyring_dek_grant::{KeyringVaultGrantComparison, KeyringVaultGrantReconciliation};
pub use auth::keyring_directory::{
    AdoptedKeyringLabel, AppKeyMembership, DirectoryMemberSigningUpdate,
    DirectoryOwnedVaultOpening, FreshKeyringNaming, JoinApplicant, JoinReservations,
    KeyringConnectionKey, KeyringConnectionKeyRequest, KeyringCreation, KeyringDirectory,
    KeyringDirectoryRejection, KeyringDirectoryResolution, KeyringDirectoryV1,
    KeyringDirectoryVaultKeys, KeyringDirectoryVersions, KeyringInvitationBinding,
    KeyringInvitationBindingRequest, KeyringPublicName, KeyringSelection, LocalKeyRetirement,
    LocalKeyringLog, LocalKeyringState, ProvisionalKeyring, PublicKeyringLabel,
    PublicKeyringLabelError, PublicKeyringLabelErrorKind, RecoveryRetirement,
    ReplicatedKeyringAddition, ReplicatedKeyringAdoption, ReplicatedKeyringMembership,
    ReplicatedVaultGrant,
};

pub use auth::local_key_store::{
    KeyringSigningSeed, LOCAL_KEY_STORE_VERSION, LocalKeyProtection, LocalKeyProtectionRequest,
    LocalKeyStore, LocalKeyStoreEntryRejection, LocalKeyStoreEntryV2 as LocalKeyStoreEntry,
    LocalKeyStoreRejection, LocalKeyStoreV2, LocalKeyStoreVersions, RemovedLocalKey,
    WrappedAppKeyReplacement,
};
#[cfg(any(test, feature = "mock-passkey"))]
pub use auth::mock_passkey::{
    MemoryPasskeyAuthenticator, MockPasskeyAssertion, MockPasskeyAssertionRequest,
    MockPasskeyError, MockPasskeyRegistration, MockPasskeyRegistrationRequest, MockPasskeyResult,
    MockPasskeyUserAuthorization, StoredMockPasskey,
};
pub use auth::{
    EnrollmentKeyDerivationIterations, KeyringControlEpoch, MockPasskeyCredentialCount,
    PasswordCharacterCount, PasswordWorkFactor, SentinelParticipantCount, SentinelRecordCount,
    SentinelShareCount, SentinelShareIndex, SentinelThreshold, SupportedSentinelQuorum,
    UnsupportedSentinelQuorum,
};
pub use nook_authenticator_domain::{AuthenticatorDomainError, PasskeyDeviceProtectionMode};
pub mod multi_device_api {
    pub use crate::auth::multi_device::{
        AppKey, AuthEnvelopes, AuthRecordIssuance, ConnectAccessStatus, DeviceJoinStatus,
        ExtensionJoinApproval, JoinRequest, JoinRequestApproval, JoinRequestDenial,
        JoinRequestIssuance, JoinedVault, MEMBER_RECORD_PREFIX, MemberEntry, OpenedSentinelShare,
        SENTINEL_SHARE_RECORD_PREFIX, SentinelKeyReconstruction, SentinelParticipantEntry,
        SentinelShareEnvelope, SentinelShareOpening, SentinelShareVersion, VaultKeys, VaultMember,
        VaultMetaRecord, VaultMetaRecordV2, VaultMetaRecordVersions, VaultMetaState,
        VaultRecordView,
    };
}
pub use auth::recovery_passphrase::{
    RecoveryPassphraseError, RecoveryPassphraseErrorKind, RecoveryPhrase, RecoverySealedSecret,
    RecoverySecret, RecoveryStrength, RecoveryStrengthV1, RecoveryStrengthVersions, RecoveryWord,
    RecoveryWordCount, RecoveryWordDraw, RecoveryWordPosition, RecoveryWordSample,
    RecoveryWordSuggestions, RecoveryWordTyping, TypedRecoveryWords, UnknownRecoveryWord,
};
pub use auth::sentinel_genesis::{
    CheckedSentinelGenesisDelivery, CheckedSentinelGenesisResponse, ReadySentinelGenesis,
    SentinelAnnouncementKind, SentinelGenesisDeliveryRecipient, SentinelGenesisIssued,
    SentinelGenesisLinkInput, SentinelGenesisParticipant, SentinelGenesisParticipantResponse,
    SentinelGenesisPolicy, SentinelGenesisPublicKeyAnnouncement, SentinelGenesisReadiness,
    SentinelGenesisRejection, SentinelGenesisRequest, SentinelGenesisResponder,
    SentinelGenesisSession, SentinelGenesisShareDelivery, SentinelGenesisVersion,
};
pub use auth::sentinel_unlock::{
    CheckedSentinelUnlockRequest, ContextBoundSentinelUnlock, SentinelUnlockPolicy,
    SentinelUnlockQuorum, SentinelUnlockReadiness, SentinelUnlockRejection, SentinelUnlockRequest,
    SentinelUnlockResponse, SentinelUnlockSession, SentinelUnlockStatus, SentinelUnlockVersion,
};
pub use crypto::vault_crypto::VaultCrypto;
pub use errors::ProtectionFieldError as Base64Failure;
pub use errors::{
    AgeCryptoError, AgeCryptoErrorKind, AgeEncryptionSetupError, AgeHeaderError, AgeReadError,
    AuthenticatorIssuerHostsError, AuthenticatorSecretError, AuthenticatorUriError,
    CalendarDateError, CompressedPayloadError, CreditCardExpirationError, DeviceIdentityError,
    DeviceIdentityFailure, DeviceKeyDecryptionError, DeviceKeyDerivationError,
    DeviceKeyProtectionError, DeviceKeyProtectionErrorKind, DeviceKeyProtectionField,
    DeviceKeyProtectionResult, DeviceKeyRandomError, DirectoryEncodingError,
    EncodedDeviceKeyProtectionField, EnrollmentCodeError, EnrollmentDecryptionError,
    EnrollmentError, EnrollmentErrorKind, EnrollmentField, EnrollmentParameterError,
    EnrollmentRandomError, EnrollmentResult, JsonFailure, JsonInputError, MultiDeviceError,
    MultiDeviceErrorKind, MultiDeviceResult, PasswordError, PasswordErrorKind, PasswordResult,
    PayloadWriteError, ProtectionFieldError, RecoverySealError, SentinelHexError,
    SentinelPayloadError, SentinelShareError, SentinelSignatureError, SentinelThresholdError,
    SharedGrantError, SigningSeedError, SymmetricKeyError, UnsupportedProtocolVersion,
    ValidationError, ValidationKind, ValidationResult, VaultCryptoError, VaultCryptoErrorKind,
    VaultCryptoResult, VaultDecryptionSetupError,
};
pub use ids::{
    AUTH_KEY_ID_PREFIX, AppId, AuthKeyId, AuthRecordKey, CompactToken, SECRET_ID_PREFIX,
    STORE_ID_PREFIX, SecretId, SecretLabelMatch, SecretMutationId, StoreId, UserSecretId,
};
pub use multi_device_api::*;
pub type RecordTypeDeclaration = nook_app_common::Current<RecordTypeDeclarationVersions>;
pub use records::{
    RecordTypeDeclarationV1, RecordTypeDeclarationV2, RecordTypeDeclarationVersions,
    SecretCategory, SecretType, SecretTypeV1, SecretTypeVersions, StoredRecordPayload,
    StoredSecretRecord, UnknownSecretType,
};
pub use wire::{
    AgeArmoredCiphertext, ArmoredRecordSize, BlankKeyringName, CloudKitWebAuthToken,
    CredentialGeneration, DecryptedPlaintext, DeviceIdentitySecret, DevicePublicKey,
    DeviceSigningPublicKey, DeviceSigningPublicKeyV1, DeviceSigningPublicKeyVersions,
    DriveEnrollmentHint, EpochRecoverySeal, GithubPat, GithubPatMask, IsoTimestamp,
    KeyringVaultEventId, MemberLabel, MemberSealedName, OpaqueCiphertext, PasskeyObservedPlatform,
    ProjectedVaultName, ProviderDisplayName, ProviderPrincipal, ProviderSecretText,
    ProviderTargetKey, SealableKeyringName, Sha256Hex, SigningSeedHex, SymmetricKey,
    UnreadableCreatorPlatform,
};

pub use auth::keyring_genesis::KeyringVaultGenesisRecordsRequest;

pub use auth::multi_device::{
    BuildMembersRecordsRequest, DecryptMemberEntryRequest, EncryptMemberEntryRequest,
    GenesisMembersRecordsRequest, MemberFromIdentityRequest, RenameVaultMemberRequest,
    ReplaceMemberRecordsRequest, ResolveMemberRosterRequest, RevokeVaultMemberRequest,
};

pub use auth::multi_device::{AssessConnectAccessRequest, PendingJoinForDeviceRequest};

pub use auth::multi_device::RosterAddMemberRequest;

pub use auth::multi_device::{
    CreateSentinelRootShareRecordsForRecipientsRequest, CreateSentinelRootShareRecordsRequest,
};

mod versioned_types;
pub use versioned_types::VersionedTypes;
