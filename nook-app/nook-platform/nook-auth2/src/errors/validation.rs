//! Input validation and prefixed vault identifier errors.

use nook_i18n::keys;
use thiserror::Error;

pub type ValidationResult<T> = Result<T, ValidationError>;

const ERRORS_VALIDATION_UNKNOWN_DEVICE_MODE: &str = "errors.validation.unknown_device_mode";
const ERRORS_VALIDATION_UNKNOWN_VAULT_TYPE: &str = "errors.validation.unknown_vault_type";
const ERRORS_VALIDATION_UNKNOWN_REPLICATION_TYPE: &str =
    "errors.validation.unknown_replication_type";
const ERRORS_VALIDATION_UNSUPPORTED_PROVIDER_REPLICATION: &str =
    "errors.validation.unsupported_provider_replication";
const ERRORS_VALIDATION_SIMPLE_VAULT_HAS_SENTINEL_POLICY: &str =
    "errors.validation.simple_vault_has_sentinel_policy";
const ERRORS_VALIDATION_INVALID_SENTINEL_POLICY: &str = "errors.validation.invalid_sentinel_policy";
const ERRORS_VALIDATION_SECRET_ID_INVALID: &str = "errors.validation.secret_id_invalid";
const ERRORS_VALIDATION_STORE_ID_INVALID: &str = "errors.validation.store_id_invalid";
const ERRORS_VALIDATION_STORE_ID_RESERVED: &str = "errors.validation.store_id_reserved";
const ERRORS_VALIDATION_AUTH_KEY_ID_INVALID: &str = "errors.validation.auth_key_id_invalid";
const ERRORS_VALIDATION_DEVICE_ID_INVALID: &str = "errors.validation.device_id_invalid";
const ERRORS_VALIDATION_SYMMETRIC_KEY_INVALID: &str = "errors.validation.symmetric_key_invalid";
const ERRORS_VALIDATION_IDENTITY_INVITE_ID_INVALID: &str =
    "errors.validation.identity_invite_id_invalid";
const ERRORS_VALIDATION_SECRET_FINGERPRINT_KEY_INVALID: &str =
    "errors.validation.secret_fingerprint_key_invalid";
const ERRORS_VALIDATION_AGE_ARMORED_INVALID: &str = "errors.validation.age_armored_invalid";
const ERRORS_VALIDATION_DEVICE_PUBLIC_KEY_INVALID: &str =
    "errors.validation.device_public_key_invalid";
const ERRORS_VALIDATION_DEVICE_IDENTITY_SECRET_INVALID: &str =
    "errors.validation.device_identity_secret_invalid";
const ERRORS_VALIDATION_SHA256_HEX_INVALID: &str = "errors.validation.sha256_hex_invalid";
const ERRORS_VALIDATION_IDENTITY_VAULT_EVENT_ID_INVALID: &str =
    "errors.validation.identity_vault_event_id_invalid";
const ERRORS_VALIDATION_DEVICE_SIGNING_PUBLIC_KEY_INVALID: &str =
    "errors.validation.device_signing_public_key_invalid";
const ERRORS_VALIDATION_ISO_TIMESTAMP_INVALID: &str = "errors.validation.iso_timestamp_invalid";
const ERRORS_VALIDATION_SIGNING_SEED_INVALID: &str = "errors.validation.signing_seed_invalid";
const ERRORS_VALIDATION_LOCAL_FOLDER_HANDLE_INVALID: &str =
    "errors.validation.local_folder_handle_invalid";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("{}:{mode}", keys::ErrorsKey::ValidationUnknownStorageMode)]
    UnknownStorageMode { mode: String },

    #[error("{}:{mode}", ERRORS_VALIDATION_UNKNOWN_DEVICE_MODE)]
    UnknownDeviceMode { mode: String },

    #[error("{}:{vault_type}", ERRORS_VALIDATION_UNKNOWN_VAULT_TYPE)]
    UnknownVaultType { vault_type: String },

    #[error("{}:{application}", keys::ErrorsKey::ValidationUnknownVaultApplication)]
    UnknownVaultApplication { application: String },

    #[error(
        "{}:{application}:{vault_type}",
        keys::ErrorsKey::ValidationVaultApplicationTypeMismatch
    )]
    VaultApplicationTypeMismatch {
        application: String,
        vault_type: String,
    },

    #[error("{}", keys::ErrorsKey::ValidationSentinelExtensionForbidden)]
    SentinelExtensionForbidden,

    #[error(
        "{}:{application}",
        keys::ErrorsKey::ValidationExtensionApprovalApplicationForbidden
    )]
    ExtensionApprovalApplicationForbidden { application: String },

    #[error("{}:{replication_type}", ERRORS_VALIDATION_UNKNOWN_REPLICATION_TYPE)]
    UnknownReplicationType { replication_type: String },

    /// The provider is a kind label: `github`, `google-drive`, `s3`, and so on.
    #[error(
        "{}:{provider}:{replication_type}",
        ERRORS_VALIDATION_UNSUPPORTED_PROVIDER_REPLICATION
    )]
    UnsupportedProviderReplication {
        provider: String,
        replication_type: String,
    },

    #[error("{}", ERRORS_VALIDATION_SIMPLE_VAULT_HAS_SENTINEL_POLICY)]
    SimpleVaultHasSentinelPolicy,

    #[error("{}", ERRORS_VALIDATION_INVALID_SENTINEL_POLICY)]
    InvalidSentinelPolicy,

    #[error("{}", keys::ErrorsKey::ValidationSentinelVaultHasFullKeyEnvelopes)]
    SentinelVaultHasFullKeyEnvelopes,

    #[error("{}", keys::ErrorsKey::ValidationSimpleVaultHasSentinelShares)]
    SimpleVaultHasSentinelShares,

    #[error("{}", keys::ErrorsKey::ValidationInvalidSentinelShareSet)]
    InvalidSentinelShareSet,

    #[error("{}", keys::ErrorsKey::ValidationGithubPatEmpty)]
    GithubPatEmpty,

    #[error("{}", keys::ErrorsKey::ValidationGithubRepoLength)]
    GithubRepoLength,

    #[error("{}", keys::ErrorsKey::ValidationGithubRepoInvalid)]
    GithubRepoInvalid,

    #[error("{}", keys::ErrorsKey::ValidationGithubRepoChars)]
    GithubRepoChars,

    #[error("{}", keys::ErrorsKey::ValidationOauthAccessTokenEmpty)]
    OauthAccessTokenEmpty,

    #[error("{}", keys::ErrorsKey::ValidationSharedJoinerIdentityRequired)]
    SharedJoinerIdentityRequired,

    #[error("{}", keys::ErrorsKey::ValidationSharedJoinerIdentityInvalid)]
    SharedJoinerIdentityInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSharedStorageTargetRequired)]
    SharedStorageTargetRequired,

    #[error("{}", keys::ErrorsKey::ValidationSharedStorageTargetInvalid)]
    SharedStorageTargetInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthorizedAccountMissing)]
    AuthorizedAccountMissing,

    #[error("{}", keys::ErrorsKey::ValidationAuthorizedAccountReadOnly)]
    AuthorizedAccountReadOnly,

    #[error("{}", keys::ErrorsKey::ValidationAuthorizedAccountExists)]
    AuthorizedAccountExists,

    #[error("{}", keys::ErrorsKey::ValidationAuthorizedAccountOwner)]
    AuthorizedAccountOwner,

    /// Several My Drive folders carry the vault-folder name; Nook does not guess.
    #[error("{}", keys::ErrorsKey::ValidationGoogleDriveVaultFolderAmbiguous)]
    GoogleDriveVaultFolderAmbiguous,

    #[error("{}", keys::ErrorsKey::ValidationJoinerAccountMismatch)]
    JoinerAccountMismatch,

    #[error("{}", keys::ErrorsKey::ValidationS3EndpointRequired)]
    S3EndpointRequired,

    /// Not an `http://` or `https://` origin: a scheme, a host, and a port.
    #[error("{}", keys::ErrorsKey::ValidationS3EndpointInvalid)]
    S3EndpointInvalid,

    /// Plain `http://` to a host other than `localhost`, `127.0.0.1`, or `[::1]`.
    #[error("{}", keys::ErrorsKey::ValidationS3EndpointInsecure)]
    S3EndpointInsecure,

    #[error("{}", keys::ErrorsKey::ValidationS3RegionRequired)]
    S3RegionRequired,

    /// Whitespace or a control character.
    #[error("{}", keys::ErrorsKey::ValidationS3RegionInvalid)]
    S3RegionInvalid,

    #[error("{}", keys::ErrorsKey::ValidationS3BucketRequired)]
    S3BucketRequired,

    /// A `/`, whitespace, or a control character.
    #[error("{}", keys::ErrorsKey::ValidationS3BucketInvalid)]
    S3BucketInvalid,

    /// An empty, `.`, or `..` segment, or a control character.
    #[error("{}", keys::ErrorsKey::ValidationS3KeyPrefixInvalid)]
    S3KeyPrefixInvalid,

    #[error("{}", keys::ErrorsKey::ValidationS3AccessKeyIdRequired)]
    S3AccessKeyIdRequired,

    /// A key the provider saves already, as its own or as a spare.
    #[error("{}", keys::ErrorsKey::ValidationS3AccessKeyIdDuplicate)]
    S3AccessKeyIdDuplicate,

    /// An invite names a spare key the provider no longer saves.
    #[error("{}", keys::ErrorsKey::ValidationS3AccessKeyNotSaved)]
    S3AccessKeyNotSaved,

    /// Whitespace or a control character.
    #[error("{}", keys::ErrorsKey::ValidationS3AccessKeyIdInvalid)]
    S3AccessKeyIdInvalid,

    /// Carries no part of the rejected secret.
    #[error("{}", keys::ErrorsKey::ValidationS3SecretAccessKeyRequired)]
    S3SecretAccessKeyRequired,

    /// An S3 provider or invite has no usable connection.
    #[error("{}", keys::ErrorsKey::ValidationS3StorageTargetInvalid)]
    S3StorageTargetInvalid,

    /// A provider credential is blank. Carries no part of the rejected text.
    #[error("{}", keys::ErrorsKey::ValidationProviderSecretRequired)]
    ProviderSecretRequired,

    /// A personal invite would carry a credential still sealed at rest.
    #[error("{}", keys::ErrorsKey::ValidationProviderCredentialSealed)]
    ProviderCredentialSealed,

    /// An invite's key or token is of a kind its provider does not use.
    #[error("{}", keys::ErrorsKey::ValidationEnrollmentCredentialMismatch)]
    EnrollmentCredentialMismatch,

    /// A stored local-folder row names no folder handle: damaged data.
    #[error("{}", ERRORS_VALIDATION_LOCAL_FOLDER_HANDLE_INVALID)]
    LocalFolderHandleInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretDataRequired)]
    SecretDataRequired,

    #[error("{}", keys::ErrorsKey::ValidationSecretIdRequired)]
    SecretIdRequired,

    #[error("{}", ERRORS_VALIDATION_SECRET_ID_INVALID)]
    SecretIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretIdReserved)]
    SecretIdReserved,

    #[error("{}", ERRORS_VALIDATION_STORE_ID_INVALID)]
    StoreIdInvalid,

    #[error("{}", ERRORS_VALIDATION_STORE_ID_RESERVED)]
    StoreIdReserved,

    #[error("{}", ERRORS_VALIDATION_AUTH_KEY_ID_INVALID)]
    AuthKeyIdInvalid,

    #[error("{}", ERRORS_VALIDATION_DEVICE_ID_INVALID)]
    DeviceIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationBip39Empty)]
    Bip39Empty,

    #[error("{}", keys::ErrorsKey::ValidationBip39Invalid)]
    Bip39Invalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorIssuerRequired)]
    AuthenticatorIssuerRequired,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorSecretInvalid)]
    AuthenticatorSecretInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorIssuerCatalogInvalid)]
    AuthenticatorIssuerCatalogInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorDigitsInvalid)]
    AuthenticatorDigitsInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorPeriodInvalid)]
    AuthenticatorPeriodInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorUriInvalid)]
    AuthenticatorUriInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorBackupCodesInvalid)]
    AuthenticatorBackupCodesInvalid,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardTitleRequired)]
    CreditCardTitleRequired,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardNumberInvalid)]
    CreditCardNumberInvalid,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardExpirationInvalid)]
    CreditCardExpirationInvalid,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardCvvInvalid)]
    CreditCardCvvInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonalDataTextInvalid)]
    PersonalDataTextInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonNameRequired)]
    PersonNameRequired,

    #[error("{}", keys::ErrorsKey::ValidationPersonBirthDateInvalid)]
    PersonBirthDateInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonEmailInvalid)]
    PersonEmailInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonPhoneInvalid)]
    PersonPhoneInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAddressLine1Required)]
    AddressLine1Required,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentNumberRequired)]
    IdentityDocumentNumberRequired,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentDateInvalid)]
    IdentityDocumentDateInvalid,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentSsnInvalid)]
    IdentityDocumentSsnInvalid,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentExpiryBeforeIssue)]
    IdentityDocumentExpiryBeforeIssue,

    #[error("{}", keys::ErrorsKey::ValidationInternationalAccountIbanRequired)]
    InternationalAccountIbanRequired,

    #[error("{}", keys::ErrorsKey::ValidationInternationalAccountIbanInvalid)]
    InternationalAccountIbanInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSwiftBicInvalid)]
    SwiftBicInvalid,

    #[error("{}", keys::ErrorsKey::ValidationDomesticAccountNumberRequired)]
    DomesticAccountNumberRequired,

    #[error("{}", keys::ErrorsKey::ValidationDomesticAccountNumberInvalid)]
    DomesticAccountNumberInvalid,

    #[error("{}", keys::ErrorsKey::ValidationRoutingNumberRequired)]
    RoutingNumberRequired,

    #[error("{}", keys::ErrorsKey::ValidationRoutingNumberInvalid)]
    RoutingNumberInvalid,

    #[error("{}", ERRORS_VALIDATION_SYMMETRIC_KEY_INVALID)]
    SymmetricKeyInvalid,

    #[error("{}", ERRORS_VALIDATION_IDENTITY_INVITE_ID_INVALID)]
    IdentityInviteIdInvalid,

    #[error("{}", ERRORS_VALIDATION_SECRET_FINGERPRINT_KEY_INVALID)]
    SecretFingerprintKeyInvalid,

    #[error("{}", ERRORS_VALIDATION_AGE_ARMORED_INVALID)]
    AgeArmoredInvalid,

    #[error("{}", ERRORS_VALIDATION_DEVICE_PUBLIC_KEY_INVALID)]
    DevicePublicKeyInvalid,

    #[error("{}", ERRORS_VALIDATION_DEVICE_IDENTITY_SECRET_INVALID)]
    DeviceIdentitySecretInvalid,

    #[error("{}", ERRORS_VALIDATION_SHA256_HEX_INVALID)]
    Sha256HexInvalid,

    #[error("{}", ERRORS_VALIDATION_IDENTITY_VAULT_EVENT_ID_INVALID)]
    IdentityVaultEventIdInvalid,

    #[error("{}", ERRORS_VALIDATION_DEVICE_SIGNING_PUBLIC_KEY_INVALID)]
    DeviceSigningPublicKeyInvalid,

    #[error("{}", ERRORS_VALIDATION_ISO_TIMESTAMP_INVALID)]
    IsoTimestampInvalid,

    #[error("{}", ERRORS_VALIDATION_SIGNING_SEED_INVALID)]
    SigningSeedInvalid,
}
