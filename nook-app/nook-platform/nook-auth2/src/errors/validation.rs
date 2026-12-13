//! Input validation and prefixed vault identifier errors.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use strum::EnumDiscriminants;
use thiserror::Error;
use tsify::Tsify;

pub type ValidationResult<T> = Result<T, ValidationError>;

/// Why an input was rejected. [`ValidationKind`] names the same reason
/// without the rejected text, so it can cross the WASM boundary and be logged.
#[derive(Debug, Error, PartialEq, Eq, EnumDiscriminants)]
#[strum_discriminants(name(ValidationKind))]
#[strum_discriminants(derive(Serialize, Deserialize, Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why an input was rejected, without the rejected text.")]
pub enum ValidationError {
    #[error("{}:{mode}", keys::ErrorsKey::ValidationUnknownStorageMode)]
    UnknownStorageMode { mode: String },

    #[error("{}:{mode}", keys::ErrorsKey::ValidationUnknownDeviceMode)]
    UnknownDeviceMode { mode: String },

    #[error("{}:{vault_type}", keys::ErrorsKey::ValidationUnknownVaultType)]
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

    #[error(
        "{}:{replication_type}",
        keys::ErrorsKey::ValidationUnknownReplicationType
    )]
    UnknownReplicationType { replication_type: String },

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

    #[error("{}", keys::ErrorsKey::ValidationSymmetricKeyInvalid)]
    SymmetricKeyInvalid,

    #[error("{}", keys::ErrorsKey::ValidationIdentityInviteIdInvalid)]
    #[strum_discriminants(serde(rename = "identityInviteIdInvalid"))]
    KeyringInviteIdInvalid,

    #[error("{}", keys::ErrorsKey::ValidationSecretFingerprintKeyInvalid)]
    SecretFingerprintKeyInvalid,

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
    SigningSeedInvalid,
}

impl ValidationError {
    /// The catalog message that names what to fix.
    #[must_use]
    pub fn translation_key(&self) -> keys::ErrorsKey {
        ValidationKind::from(self).translation_key()
    }
}

impl ValidationKind {
    /// The catalog message that names what to fix.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per validation reason keeps the table exhaustive"
    )]
    pub const fn translation_key(self) -> keys::ErrorsKey {
        match self {
            Self::UnknownStorageMode => keys::ErrorsKey::ValidationUnknownStorageMode,
            Self::UnknownDeviceMode => keys::ErrorsKey::ValidationUnknownDeviceMode,
            Self::UnknownVaultType => keys::ErrorsKey::ValidationUnknownVaultType,
            Self::UnknownVaultApplication => keys::ErrorsKey::ValidationUnknownVaultApplication,
            Self::VaultApplicationTypeMismatch => {
                keys::ErrorsKey::ValidationVaultApplicationTypeMismatch
            }
            Self::SentinelExtensionForbidden => {
                keys::ErrorsKey::ValidationSentinelExtensionForbidden
            }
            Self::ExtensionApprovalApplicationForbidden => {
                keys::ErrorsKey::ValidationExtensionApprovalApplicationForbidden
            }
            Self::UnknownReplicationType => keys::ErrorsKey::ValidationUnknownReplicationType,
            Self::UnsupportedProviderReplication => {
                keys::ErrorsKey::ValidationUnsupportedProviderReplication
            }
            Self::SimpleVaultHasSentinelPolicy => {
                keys::ErrorsKey::ValidationSimpleVaultHasSentinelPolicy
            }
            Self::InvalidSentinelPolicy => keys::ErrorsKey::ValidationInvalidSentinelPolicy,
            Self::SentinelVaultHasFullKeyEnvelopes => {
                keys::ErrorsKey::ValidationSentinelVaultHasFullKeyEnvelopes
            }
            Self::SimpleVaultHasSentinelShares => {
                keys::ErrorsKey::ValidationSimpleVaultHasSentinelShares
            }
            Self::InvalidSentinelShareSet => keys::ErrorsKey::ValidationInvalidSentinelShareSet,
            Self::GithubPatEmpty => keys::ErrorsKey::ValidationGithubPatEmpty,
            Self::GithubRepoLength => keys::ErrorsKey::ValidationGithubRepoLength,
            Self::GithubRepoInvalid => keys::ErrorsKey::ValidationGithubRepoInvalid,
            Self::GithubRepoChars => keys::ErrorsKey::ValidationGithubRepoChars,
            Self::OauthAccessTokenEmpty => keys::ErrorsKey::ValidationOauthAccessTokenEmpty,
            Self::SharedJoinerIdentityRequired => {
                keys::ErrorsKey::ValidationSharedJoinerIdentityRequired
            }
            Self::SharedJoinerIdentityInvalid => {
                keys::ErrorsKey::ValidationSharedJoinerIdentityInvalid
            }
            Self::SharedStorageTargetRequired => {
                keys::ErrorsKey::ValidationSharedStorageTargetRequired
            }
            Self::SharedStorageTargetInvalid => {
                keys::ErrorsKey::ValidationSharedStorageTargetInvalid
            }
            Self::AuthorizedAccountMissing => keys::ErrorsKey::ValidationAuthorizedAccountMissing,
            Self::AuthorizedAccountReadOnly => keys::ErrorsKey::ValidationAuthorizedAccountReadOnly,
            Self::AuthorizedAccountExists => keys::ErrorsKey::ValidationAuthorizedAccountExists,
            Self::AuthorizedAccountOwner => keys::ErrorsKey::ValidationAuthorizedAccountOwner,
            Self::GoogleDriveVaultFolderAmbiguous => {
                keys::ErrorsKey::ValidationGoogleDriveVaultFolderAmbiguous
            }
            Self::JoinerAccountMismatch => keys::ErrorsKey::ValidationJoinerAccountMismatch,
            Self::S3EndpointRequired => keys::ErrorsKey::ValidationS3EndpointRequired,
            Self::S3EndpointInvalid => keys::ErrorsKey::ValidationS3EndpointInvalid,
            Self::S3EndpointInsecure => keys::ErrorsKey::ValidationS3EndpointInsecure,
            Self::S3RegionRequired => keys::ErrorsKey::ValidationS3RegionRequired,
            Self::S3RegionInvalid => keys::ErrorsKey::ValidationS3RegionInvalid,
            Self::S3BucketRequired => keys::ErrorsKey::ValidationS3BucketRequired,
            Self::S3BucketInvalid => keys::ErrorsKey::ValidationS3BucketInvalid,
            Self::S3KeyPrefixInvalid => keys::ErrorsKey::ValidationS3KeyPrefixInvalid,
            Self::S3AccessKeyIdRequired => keys::ErrorsKey::ValidationS3AccessKeyIdRequired,
            Self::S3AccessKeyIdDuplicate => keys::ErrorsKey::ValidationS3AccessKeyIdDuplicate,
            Self::S3AccessKeyNotSaved => keys::ErrorsKey::ValidationS3AccessKeyNotSaved,
            Self::S3AccessKeyIdInvalid => keys::ErrorsKey::ValidationS3AccessKeyIdInvalid,
            Self::S3SecretAccessKeyRequired => keys::ErrorsKey::ValidationS3SecretAccessKeyRequired,
            Self::S3StorageTargetInvalid => keys::ErrorsKey::ValidationS3StorageTargetInvalid,
            Self::ProviderSecretRequired => keys::ErrorsKey::ValidationProviderSecretRequired,
            Self::ProviderCredentialSealed => keys::ErrorsKey::ValidationProviderCredentialSealed,
            Self::EnrollmentCredentialMismatch => {
                keys::ErrorsKey::ValidationEnrollmentCredentialMismatch
            }
            Self::LocalFolderHandleInvalid => keys::ErrorsKey::ValidationLocalFolderHandleInvalid,
            Self::SecretDataRequired => keys::ErrorsKey::ValidationSecretDataRequired,
            Self::SecretIdRequired => keys::ErrorsKey::ValidationSecretIdRequired,
            Self::SecretIdInvalid => keys::ErrorsKey::ValidationSecretIdInvalid,
            Self::SecretIdReserved => keys::ErrorsKey::ValidationSecretIdReserved,
            Self::StoreIdInvalid => keys::ErrorsKey::ValidationStoreIdInvalid,
            Self::StoreIdReserved => keys::ErrorsKey::ValidationStoreIdReserved,
            Self::AuthKeyIdInvalid => keys::ErrorsKey::ValidationAuthKeyIdInvalid,
            Self::DeviceIdInvalid => keys::ErrorsKey::ValidationDeviceIdInvalid,
            Self::Bip39Empty => keys::ErrorsKey::ValidationBip39Empty,
            Self::Bip39Invalid => keys::ErrorsKey::ValidationBip39Invalid,
            Self::AuthenticatorIssuerRequired => {
                keys::ErrorsKey::ValidationAuthenticatorIssuerRequired
            }
            Self::AuthenticatorSecretInvalid => {
                keys::ErrorsKey::ValidationAuthenticatorSecretInvalid
            }
            Self::AuthenticatorIssuerCatalogInvalid => {
                keys::ErrorsKey::ValidationAuthenticatorIssuerCatalogInvalid
            }
            Self::AuthenticatorDigitsInvalid => {
                keys::ErrorsKey::ValidationAuthenticatorDigitsInvalid
            }
            Self::AuthenticatorPeriodInvalid => {
                keys::ErrorsKey::ValidationAuthenticatorPeriodInvalid
            }
            Self::AuthenticatorUriInvalid => keys::ErrorsKey::ValidationAuthenticatorUriInvalid,
            Self::AuthenticatorBackupCodesInvalid => {
                keys::ErrorsKey::ValidationAuthenticatorBackupCodesInvalid
            }
            Self::CreditCardTitleRequired => keys::ErrorsKey::ValidationCreditCardTitleRequired,
            Self::CreditCardNumberInvalid => keys::ErrorsKey::ValidationCreditCardNumberInvalid,
            Self::CreditCardExpirationInvalid => {
                keys::ErrorsKey::ValidationCreditCardExpirationInvalid
            }
            Self::CreditCardCvvInvalid => keys::ErrorsKey::ValidationCreditCardCvvInvalid,
            Self::PersonalDataTextInvalid => keys::ErrorsKey::ValidationPersonalDataTextInvalid,
            Self::PersonNameRequired => keys::ErrorsKey::ValidationPersonNameRequired,
            Self::PersonBirthDateInvalid => keys::ErrorsKey::ValidationPersonBirthDateInvalid,
            Self::PersonEmailInvalid => keys::ErrorsKey::ValidationPersonEmailInvalid,
            Self::PersonPhoneInvalid => keys::ErrorsKey::ValidationPersonPhoneInvalid,
            Self::AddressLine1Required => keys::ErrorsKey::ValidationAddressLine1Required,
            Self::IdentityDocumentNumberRequired => {
                keys::ErrorsKey::ValidationIdentityDocumentNumberRequired
            }
            Self::IdentityDocumentDateInvalid => {
                keys::ErrorsKey::ValidationIdentityDocumentDateInvalid
            }
            Self::IdentityDocumentSsnInvalid => {
                keys::ErrorsKey::ValidationIdentityDocumentSsnInvalid
            }
            Self::IdentityDocumentExpiryBeforeIssue => {
                keys::ErrorsKey::ValidationIdentityDocumentExpiryBeforeIssue
            }
            Self::InternationalAccountIbanRequired => {
                keys::ErrorsKey::ValidationInternationalAccountIbanRequired
            }
            Self::InternationalAccountIbanInvalid => {
                keys::ErrorsKey::ValidationInternationalAccountIbanInvalid
            }
            Self::SwiftBicInvalid => keys::ErrorsKey::ValidationSwiftBicInvalid,
            Self::DomesticAccountNumberRequired => {
                keys::ErrorsKey::ValidationDomesticAccountNumberRequired
            }
            Self::DomesticAccountNumberInvalid => {
                keys::ErrorsKey::ValidationDomesticAccountNumberInvalid
            }
            Self::RoutingNumberRequired => keys::ErrorsKey::ValidationRoutingNumberRequired,
            Self::RoutingNumberInvalid => keys::ErrorsKey::ValidationRoutingNumberInvalid,
            Self::SymmetricKeyInvalid => keys::ErrorsKey::ValidationSymmetricKeyInvalid,
            Self::KeyringInviteIdInvalid => keys::ErrorsKey::ValidationIdentityInviteIdInvalid,
            Self::SecretFingerprintKeyInvalid => {
                keys::ErrorsKey::ValidationSecretFingerprintKeyInvalid
            }
            Self::AgeArmoredInvalid => keys::ErrorsKey::ValidationAgeArmoredInvalid,
            Self::DevicePublicKeyInvalid => keys::ErrorsKey::ValidationDevicePublicKeyInvalid,
            Self::DeviceIdentitySecretInvalid => {
                keys::ErrorsKey::ValidationDeviceIdentitySecretInvalid
            }
            Self::Sha256HexInvalid => keys::ErrorsKey::ValidationSha256HexInvalid,
            Self::KeyringVaultEventIdInvalid => {
                keys::ErrorsKey::ValidationIdentityVaultEventIdInvalid
            }
            Self::DeviceSigningPublicKeyInvalid => {
                keys::ErrorsKey::ValidationDeviceSigningPublicKeyInvalid
            }
            Self::IsoTimestampInvalid => keys::ErrorsKey::ValidationIsoTimestampInvalid,
            Self::SigningSeedInvalid => keys::ErrorsKey::ValidationSigningSeedInvalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejection_names_its_message_without_the_rejected_text() -> anyhow::Result<()> {
        for (error, kind, key) in [
            (
                ValidationError::UnknownVaultApplication {
                    application: "private-app".to_owned(),
                },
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
            assert_eq!(error.translation_key(), key);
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
