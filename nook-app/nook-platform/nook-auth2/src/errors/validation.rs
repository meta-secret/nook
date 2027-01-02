//! Input validation and prefixed vault identifier errors.

use hmac::digest::InvalidLength;
use nook_authenticator_domain::AuthenticatorDomainError;
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use std::{num::ParseIntError, ptr, str::Utf8Error};
use strum::EnumDiscriminants;
use thiserror::Error;
use tsify::Tsify;

pub type ValidationResult<T> = Result<T, ValidationError>;

/// A rejected signing seed carries neither the input nor its invalid character.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SigningSeedError {
    #[error("Invalid signing seed length.")]
    InvalidLength,

    #[error("Invalid signing seed encoding.")]
    InvalidEncoding,
}

/// The reason a key failed validation, without the key material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SymmetricKeyError {
    #[error("Invalid symmetric key encoding.")]
    Encoding,

    #[error("Symmetric keys must be distinct.")]
    Reused,

    #[error("Failed to generate a symmetric key.")]
    Random(#[source] getrandom::Error),

    #[error("Invalid HMAC key length.")]
    Hmac(#[source] InvalidLength),

    #[error("Invalid invite signing seed.")]
    InviteSeed(#[source] SigningSeedError),
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum AuthenticatorSecretError {
    #[error("Invalid authenticator secret.")]
    Invalid,
    #[error("Invalid authenticator key length.")]
    Hmac(#[source] InvalidLength),
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum AuthenticatorUriError {
    #[error("Invalid otpauth URI syntax.")]
    Syntax,
    #[error("{0}")]
    Algorithm(#[from] AuthenticatorDomainError),
    #[error("{0}")]
    Number(#[from] ParseIntError),
    #[error("{0}")]
    Text(#[from] Utf8Error),
}

#[derive(Debug, Clone, Copy, Error)]
pub enum AuthenticatorIssuerHostsError {
    #[error("Bundled authenticator issuer catalog is invalid.")]
    InvalidBundledCatalog(#[source] &'static serde_json::Error),
}

impl PartialEq for AuthenticatorIssuerHostsError {
    fn eq(&self, other: &Self) -> bool {
        let Self::InvalidBundledCatalog(left) = self;
        let Self::InvalidBundledCatalog(right) = other;
        ptr::eq(*left, *right)
    }
}
impl Eq for AuthenticatorIssuerHostsError {}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum CreditCardExpirationError {
    #[error("Invalid credit card expiration.")]
    Invalid,
    #[error("Invalid credit card expiration number.")]
    Number(#[source] ParseIntError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("Expected a real calendar date written as YYYY-MM-DD.")]
pub struct CalendarDateError;

/// Why an input was rejected. [`ValidationKind`] names the same reason
/// without the rejected text, so it can cross the WASM boundary and be logged.
#[derive(Debug, Error, PartialEq, Eq, EnumDiscriminants)]
#[strum_discriminants(name(ValidationKind))]
#[strum_discriminants(derive(Serialize, Deserialize, Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why an input was rejected, without the rejected text.")]
pub enum ValidationError {
    #[error("{}", keys::ErrorsKey::ValidationUnknownStorageMode)]
    UnknownStorageMode,

    #[error("{}", keys::ErrorsKey::ValidationUnknownDeviceMode)]
    UnknownDeviceMode,

    #[error("{}", keys::ErrorsKey::ValidationUnknownVaultType)]
    UnknownVaultType,

    #[error("{}", keys::ErrorsKey::ValidationUnknownVaultApplication)]
    UnknownVaultApplication(#[source] strum::ParseError),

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

    #[error("{}", keys::ErrorsKey::ValidationUnknownReplicationType)]
    UnknownReplicationType,

    /// The provider is a kind label: `github`, `google-drive`, `s3`, and so on.
    #[error(
        "{}:{provider}:{replication_type}",
        keys::ErrorsKey::ValidationUnsupportedProviderReplication
    )]
    UnsupportedProviderReplication {
        provider: String,
        replication_type: String,
    },

    #[error("{}", keys::ErrorsKey::ValidationSimpleVaultHasSentinelPolicy)]
    SimpleVaultHasSentinelPolicy,

    #[error("{}", keys::ErrorsKey::ValidationInvalidSentinelPolicy)]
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
    #[error("{}", keys::ErrorsKey::ValidationLocalFolderHandleInvalid)]
    LocalFolderHandleInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretDataRequired)]
    SecretDataRequired,

    #[error("{}", keys::ErrorsKey::ValidationSecretIdRequired)]
    SecretIdRequired,

    #[error("{}", keys::ErrorsKey::ValidationSecretIdInvalid)]
    SecretIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretIdReserved)]
    SecretIdReserved,

    #[error("{}", keys::ErrorsKey::ValidationStoreIdInvalid)]
    StoreIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationStoreIdReserved)]
    StoreIdReserved,

    #[error("{}", keys::ErrorsKey::ValidationAuthKeyIdInvalid)]
    AuthKeyIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationDeviceIdInvalid)]
    DeviceIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationBip39Empty)]
    Bip39Empty,

    #[error("{}", keys::ErrorsKey::ValidationBip39Invalid)]
    Bip39Invalid,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorIssuerRequired)]
    AuthenticatorIssuerRequired,

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorSecretInvalid)]
    AuthenticatorSecretInvalid(#[from] AuthenticatorSecretError),

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorIssuerCatalogInvalid)]
    AuthenticatorIssuerCatalogInvalid(#[from] AuthenticatorIssuerHostsError),

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorDigitsInvalid)]
    AuthenticatorDigitsInvalid(#[source] AuthenticatorDomainError),

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorPeriodInvalid)]
    AuthenticatorPeriodInvalid(#[source] AuthenticatorDomainError),

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorUriInvalid)]
    AuthenticatorUriInvalid(#[from] AuthenticatorUriError),

    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorBackupCodesInvalid)]
    AuthenticatorBackupCodesInvalid,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardTitleRequired)]
    CreditCardTitleRequired,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardNumberInvalid)]
    CreditCardNumberInvalid,

    #[error("{}", keys::ErrorsKey::ValidationCreditCardExpirationInvalid)]
    CreditCardExpirationInvalid(#[from] CreditCardExpirationError),

    #[error("{}", keys::ErrorsKey::ValidationCreditCardCvvInvalid)]
    CreditCardCvvInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonalDataTextInvalid)]
    PersonalDataTextInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonNameRequired)]
    PersonNameRequired,

    #[error("{}", keys::ErrorsKey::ValidationPersonBirthDateInvalid)]
    PersonBirthDateInvalid(#[source] CalendarDateError),

    #[error("{}", keys::ErrorsKey::ValidationPersonEmailInvalid)]
    PersonEmailInvalid,

    #[error("{}", keys::ErrorsKey::ValidationPersonPhoneInvalid)]
    PersonPhoneInvalid,

    #[error("{}", keys::ErrorsKey::ValidationAddressLine1Required)]
    AddressLine1Required,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentNumberRequired)]
    IdentityDocumentNumberRequired,

    #[error("{}", keys::ErrorsKey::ValidationIdentityDocumentDateInvalid)]
    IdentityDocumentDateInvalid(#[source] CalendarDateError),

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

    #[error("{}", keys::ErrorsKey::ValidationSymmetricKeyInvalid)]
    SymmetricKeyInvalid(#[from] SymmetricKeyError),

    #[error("{}", keys::ErrorsKey::ValidationIdentityInviteIdInvalid)]
    #[strum_discriminants(serde(rename = "identityInviteIdInvalid"))]
    KeyringInviteIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretFingerprintKeyInvalid)]
    SecretFingerprintKeyInvalid(#[source] SymmetricKeyError),

    #[error("{}", keys::ErrorsKey::ValidationAgeArmoredInvalid)]
    AgeArmoredInvalid,

    #[error("{}", keys::ErrorsKey::ValidationDevicePublicKeyInvalid)]
    DevicePublicKeyInvalid,

    #[error("{}", keys::ErrorsKey::ValidationDeviceIdentitySecretInvalid)]
    DeviceIdentitySecretInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSha256HexInvalid)]
    Sha256HexInvalid,

    #[error("{}", keys::ErrorsKey::ValidationIdentityVaultEventIdInvalid)]
    #[strum_discriminants(serde(rename = "identityVaultEventIdInvalid"))]
    KeyringVaultEventIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationDeviceSigningPublicKeyInvalid)]
    DeviceSigningPublicKeyInvalid,

    #[error("{}", keys::ErrorsKey::ValidationIsoTimestampInvalid)]
    IsoTimestampInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSigningSeedInvalid)]
    SigningSeedInvalid(#[from] SigningSeedError),
}

impl ValidationError {
    /// Invite seeds use the symmetric-key diagnostic for the same seed failure.
    pub(crate) fn for_invite_seed(self) -> Self {
        match self {
            Self::SigningSeedInvalid(cause) => SymmetricKeyError::InviteSeed(cause).into(),
            other => other,
        }
    }
}

impl From<&ValidationError> for keys::ErrorsKey {
    fn from(error: &ValidationError) -> Self {
        ValidationKind::from(error).into()
    }
}

impl From<ValidationKind> for keys::ErrorsKey {
    /// The catalog message that names what to fix.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per validation reason keeps the table exhaustive"
    )]
    fn from(kind: ValidationKind) -> Self {
        match kind {
            ValidationKind::UnknownStorageMode => Self::ValidationUnknownStorageMode,
            ValidationKind::UnknownDeviceMode => Self::ValidationUnknownDeviceMode,
            ValidationKind::UnknownVaultType => Self::ValidationUnknownVaultType,
            ValidationKind::UnknownVaultApplication => Self::ValidationUnknownVaultApplication,
            ValidationKind::VaultApplicationTypeMismatch => {
                Self::ValidationVaultApplicationTypeMismatch
            }
            ValidationKind::SentinelExtensionForbidden => {
                Self::ValidationSentinelExtensionForbidden
            }
            ValidationKind::ExtensionApprovalApplicationForbidden => {
                Self::ValidationExtensionApprovalApplicationForbidden
            }
            ValidationKind::UnknownReplicationType => Self::ValidationUnknownReplicationType,
            ValidationKind::UnsupportedProviderReplication => {
                Self::ValidationUnsupportedProviderReplication
            }
            ValidationKind::SimpleVaultHasSentinelPolicy => {
                Self::ValidationSimpleVaultHasSentinelPolicy
            }
            ValidationKind::InvalidSentinelPolicy => Self::ValidationInvalidSentinelPolicy,
            ValidationKind::SentinelVaultHasFullKeyEnvelopes => {
                Self::ValidationSentinelVaultHasFullKeyEnvelopes
            }
            ValidationKind::SimpleVaultHasSentinelShares => {
                Self::ValidationSimpleVaultHasSentinelShares
            }
            ValidationKind::InvalidSentinelShareSet => Self::ValidationInvalidSentinelShareSet,
            ValidationKind::GithubPatEmpty => Self::ValidationGithubPatEmpty,
            ValidationKind::GithubRepoLength => Self::ValidationGithubRepoLength,
            ValidationKind::GithubRepoInvalid => Self::ValidationGithubRepoInvalid,
            ValidationKind::GithubRepoChars => Self::ValidationGithubRepoChars,
            ValidationKind::OauthAccessTokenEmpty => Self::ValidationOauthAccessTokenEmpty,
            ValidationKind::SharedJoinerIdentityRequired => {
                Self::ValidationSharedJoinerIdentityRequired
            }
            ValidationKind::SharedJoinerIdentityInvalid => {
                Self::ValidationSharedJoinerIdentityInvalid
            }
            ValidationKind::SharedStorageTargetRequired => {
                Self::ValidationSharedStorageTargetRequired
            }
            ValidationKind::SharedStorageTargetInvalid => {
                Self::ValidationSharedStorageTargetInvalid
            }
            ValidationKind::AuthorizedAccountMissing => Self::ValidationAuthorizedAccountMissing,
            ValidationKind::AuthorizedAccountReadOnly => Self::ValidationAuthorizedAccountReadOnly,
            ValidationKind::AuthorizedAccountExists => Self::ValidationAuthorizedAccountExists,
            ValidationKind::AuthorizedAccountOwner => Self::ValidationAuthorizedAccountOwner,
            ValidationKind::GoogleDriveVaultFolderAmbiguous => {
                Self::ValidationGoogleDriveVaultFolderAmbiguous
            }
            ValidationKind::JoinerAccountMismatch => Self::ValidationJoinerAccountMismatch,
            ValidationKind::S3EndpointRequired => Self::ValidationS3EndpointRequired,
            ValidationKind::S3EndpointInvalid => Self::ValidationS3EndpointInvalid,
            ValidationKind::S3EndpointInsecure => Self::ValidationS3EndpointInsecure,
            ValidationKind::S3RegionRequired => Self::ValidationS3RegionRequired,
            ValidationKind::S3RegionInvalid => Self::ValidationS3RegionInvalid,
            ValidationKind::S3BucketRequired => Self::ValidationS3BucketRequired,
            ValidationKind::S3BucketInvalid => Self::ValidationS3BucketInvalid,
            ValidationKind::S3KeyPrefixInvalid => Self::ValidationS3KeyPrefixInvalid,
            ValidationKind::S3AccessKeyIdRequired => Self::ValidationS3AccessKeyIdRequired,
            ValidationKind::S3AccessKeyIdDuplicate => Self::ValidationS3AccessKeyIdDuplicate,
            ValidationKind::S3AccessKeyNotSaved => Self::ValidationS3AccessKeyNotSaved,
            ValidationKind::S3AccessKeyIdInvalid => Self::ValidationS3AccessKeyIdInvalid,
            ValidationKind::S3SecretAccessKeyRequired => Self::ValidationS3SecretAccessKeyRequired,
            ValidationKind::S3StorageTargetInvalid => Self::ValidationS3StorageTargetInvalid,
            ValidationKind::ProviderSecretRequired => Self::ValidationProviderSecretRequired,
            ValidationKind::ProviderCredentialSealed => Self::ValidationProviderCredentialSealed,
            ValidationKind::EnrollmentCredentialMismatch => {
                Self::ValidationEnrollmentCredentialMismatch
            }
            ValidationKind::LocalFolderHandleInvalid => Self::ValidationLocalFolderHandleInvalid,
            ValidationKind::SecretDataRequired => Self::ValidationSecretDataRequired,
            ValidationKind::SecretIdRequired => Self::ValidationSecretIdRequired,
            ValidationKind::SecretIdInvalid => Self::ValidationSecretIdInvalid,
            ValidationKind::SecretIdReserved => Self::ValidationSecretIdReserved,
            ValidationKind::StoreIdInvalid => Self::ValidationStoreIdInvalid,
            ValidationKind::StoreIdReserved => Self::ValidationStoreIdReserved,
            ValidationKind::AuthKeyIdInvalid => Self::ValidationAuthKeyIdInvalid,
            ValidationKind::DeviceIdInvalid => Self::ValidationDeviceIdInvalid,
            ValidationKind::Bip39Empty => Self::ValidationBip39Empty,
            ValidationKind::Bip39Invalid => Self::ValidationBip39Invalid,
            ValidationKind::AuthenticatorIssuerRequired => {
                Self::ValidationAuthenticatorIssuerRequired
            }
            ValidationKind::AuthenticatorSecretInvalid => {
                Self::ValidationAuthenticatorSecretInvalid
            }
            ValidationKind::AuthenticatorIssuerCatalogInvalid => {
                Self::ValidationAuthenticatorIssuerCatalogInvalid
            }
            ValidationKind::AuthenticatorDigitsInvalid => {
                Self::ValidationAuthenticatorDigitsInvalid
            }
            ValidationKind::AuthenticatorPeriodInvalid => {
                Self::ValidationAuthenticatorPeriodInvalid
            }
            ValidationKind::AuthenticatorUriInvalid => Self::ValidationAuthenticatorUriInvalid,
            ValidationKind::AuthenticatorBackupCodesInvalid => {
                Self::ValidationAuthenticatorBackupCodesInvalid
            }
            ValidationKind::CreditCardTitleRequired => Self::ValidationCreditCardTitleRequired,
            ValidationKind::CreditCardNumberInvalid => Self::ValidationCreditCardNumberInvalid,
            ValidationKind::CreditCardExpirationInvalid => {
                Self::ValidationCreditCardExpirationInvalid
            }
            ValidationKind::CreditCardCvvInvalid => Self::ValidationCreditCardCvvInvalid,
            ValidationKind::PersonalDataTextInvalid => Self::ValidationPersonalDataTextInvalid,
            ValidationKind::PersonNameRequired => Self::ValidationPersonNameRequired,
            ValidationKind::PersonBirthDateInvalid => Self::ValidationPersonBirthDateInvalid,
            ValidationKind::PersonEmailInvalid => Self::ValidationPersonEmailInvalid,
            ValidationKind::PersonPhoneInvalid => Self::ValidationPersonPhoneInvalid,
            ValidationKind::AddressLine1Required => Self::ValidationAddressLine1Required,
            ValidationKind::IdentityDocumentNumberRequired => {
                Self::ValidationIdentityDocumentNumberRequired
            }
            ValidationKind::IdentityDocumentDateInvalid => {
                Self::ValidationIdentityDocumentDateInvalid
            }
            ValidationKind::IdentityDocumentSsnInvalid => {
                Self::ValidationIdentityDocumentSsnInvalid
            }
            ValidationKind::IdentityDocumentExpiryBeforeIssue => {
                Self::ValidationIdentityDocumentExpiryBeforeIssue
            }
            ValidationKind::InternationalAccountIbanRequired => {
                Self::ValidationInternationalAccountIbanRequired
            }
            ValidationKind::InternationalAccountIbanInvalid => {
                Self::ValidationInternationalAccountIbanInvalid
            }
            ValidationKind::SwiftBicInvalid => Self::ValidationSwiftBicInvalid,
            ValidationKind::DomesticAccountNumberRequired => {
                Self::ValidationDomesticAccountNumberRequired
            }
            ValidationKind::DomesticAccountNumberInvalid => {
                Self::ValidationDomesticAccountNumberInvalid
            }
            ValidationKind::RoutingNumberRequired => Self::ValidationRoutingNumberRequired,
            ValidationKind::RoutingNumberInvalid => Self::ValidationRoutingNumberInvalid,
            ValidationKind::SymmetricKeyInvalid => Self::ValidationSymmetricKeyInvalid,
            ValidationKind::KeyringInviteIdInvalid => Self::ValidationIdentityInviteIdInvalid,
            ValidationKind::SecretFingerprintKeyInvalid => {
                Self::ValidationSecretFingerprintKeyInvalid
            }
            ValidationKind::AgeArmoredInvalid => Self::ValidationAgeArmoredInvalid,
            ValidationKind::DevicePublicKeyInvalid => Self::ValidationDevicePublicKeyInvalid,
            ValidationKind::DeviceIdentitySecretInvalid => {
                Self::ValidationDeviceIdentitySecretInvalid
            }
            ValidationKind::Sha256HexInvalid => Self::ValidationSha256HexInvalid,
            ValidationKind::KeyringVaultEventIdInvalid => {
                Self::ValidationIdentityVaultEventIdInvalid
            }
            ValidationKind::DeviceSigningPublicKeyInvalid => {
                Self::ValidationDeviceSigningPublicKeyInvalid
            }
            ValidationKind::IsoTimestampInvalid => Self::ValidationIsoTimestampInvalid,
            ValidationKind::SigningSeedInvalid => Self::ValidationSigningSeedInvalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InviteSigningSeed;
    use getrandom::Error as RandomError;
    use std::error::Error;

    #[test]
    fn key_generation_keeps_the_platform_cause_behind_the_catalog_message() {
        let source = RandomError::UNSUPPORTED;
        let error = ValidationError::from(SymmetricKeyError::Random(source));
        assert_eq!(
            ValidationKind::from(&error),
            ValidationKind::SymmetricKeyInvalid
        );
        assert_eq!(
            error.to_string(),
            keys::ErrorsKey::ValidationSymmetricKeyInvalid.to_string()
        );
        assert_eq!(
            error
                .source()
                .and_then(Error::source)
                .and_then(|cause| cause.downcast_ref::<RandomError>()),
            Some(&source)
        );
    }

    #[test]
    fn malformed_invite_retains_the_seed_rejection_without_its_input() -> anyhow::Result<()> {
        for (seed, expected) in [
            ("ab".to_owned(), SigningSeedError::InvalidLength),
            ("private-".repeat(8), SigningSeedError::InvalidEncoding),
        ] {
            let Err(error) = InviteSigningSeed::try_from(seed) else {
                anyhow::bail!("accepted invalid invite seed");
            };
            assert_eq!(
                ValidationKind::from(&error),
                ValidationKind::SymmetricKeyInvalid
            );
            assert!(!format!("{error:?}").contains("private-"));
            assert_eq!(
                error
                    .source()
                    .and_then(Error::source)
                    .and_then(|cause| cause.downcast_ref::<SigningSeedError>()),
                Some(&expected)
            );
        }
        Ok(())
    }

    #[test]
    fn a_rejection_names_its_message_without_the_rejected_text() -> anyhow::Result<()> {
        for (error, kind, key) in [
            (
                ValidationError::UnknownVaultApplication(strum::ParseError::VariantNotFound),
                ValidationKind::UnknownVaultApplication,
                keys::ErrorsKey::ValidationUnknownVaultApplication,
            ),
            (
                ValidationError::UnsupportedProviderReplication {
                    provider: "github".to_owned(),
                    replication_type: "private-mode".to_owned(),
                },
                ValidationKind::UnsupportedProviderReplication,
                keys::ErrorsKey::ValidationUnsupportedProviderReplication,
            ),
            (
                ValidationError::LocalFolderHandleInvalid,
                ValidationKind::LocalFolderHandleInvalid,
                keys::ErrorsKey::ValidationLocalFolderHandleInvalid,
            ),
            (
                ValidationError::GithubPatEmpty,
                ValidationKind::GithubPatEmpty,
                keys::ErrorsKey::ValidationGithubPatEmpty,
            ),
        ] {
            assert_eq!(ValidationKind::from(&error), kind);
            assert_eq!(keys::ErrorsKey::from(&error), key);
            let wire = serde_json::to_string(&kind)?;
            assert!(!wire.contains("private"), "{wire}");
            assert_eq!(serde_json::from_str::<ValidationKind>(&wire)?, kind);
        }
        assert_eq!(
            serde_json::to_string(&ValidationKind::KeyringInviteIdInvalid)?,
            r#""identityInviteIdInvalid""#
        );
        assert_eq!(
            serde_json::to_string(&ValidationKind::KeyringVaultEventIdInvalid)?,
            r#""identityVaultEventIdInvalid""#
        );
        assert_eq!(
            serde_json::to_value(ValidationKind::S3AccessKeyIdRequired)?,
            serde_json::json!("s3AccessKeyIdRequired")
        );
        Ok(())
    }
}
