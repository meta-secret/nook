//! Vault storage, session, and payload errors become vault failures;
//! rejected inputs become validation failures.

use super::super::{NookFailure, VaultFailure};
use crate::{
    DatabaseError, DatabaseErrorKind, EnrollmentError, EnrollmentErrorKind, PasswordError,
    PasswordErrorKind, SecretPayloadError, SecretPayloadErrorKind, SessionError, SessionErrorKind,
    ValidationError, ValidationKind, VaultEpochError, VaultEpochErrorKind, VaultError,
    VaultFormatError, VaultFormatErrorKind, VaultSyncError, VaultSyncErrorKind,
};

impl From<&VaultError> for NookFailure {
    fn from(error: &VaultError) -> Self {
        match error {
            VaultError::Event(inner) => Self::from(inner),
            VaultError::Enrollment(inner) => Self::from(inner),
            VaultError::Validation(inner) => Self::from(inner),
            VaultError::VaultCrypto(inner) => Self::from(inner),
            VaultError::VaultFormat(inner) => Self::from(inner),
            VaultError::SecretPayload(inner) => Self::from(inner),
            VaultError::Password(inner) => Self::from(inner),
            VaultError::MultiDevice(inner) => Self::from(inner),
            VaultError::Database(inner) => Self::from(inner),
            VaultError::Session(inner) => Self::from(inner),
            VaultError::VaultSync(inner) => Self::from(inner),
            VaultError::VaultEpoch(inner) => Self::from(inner),
            VaultError::Age(inner) => Self::from(inner),
            VaultError::RecoveryPassphrase(inner) => Self::from(inner),
        }
    }
}

impl From<&ValidationError> for NookFailure {
    fn from(error: &ValidationError) -> Self {
        Self::Validation(ValidationKind::from(error))
    }
}

impl From<&EnrollmentError> for NookFailure {
    fn from(error: &EnrollmentError) -> Self {
        Self::Vault(VaultFailure::Enrollment(EnrollmentErrorKind::from(error)))
    }
}

impl From<&PasswordError> for NookFailure {
    fn from(error: &PasswordError) -> Self {
        Self::Vault(VaultFailure::Password(PasswordErrorKind::from(error)))
    }
}

impl From<&SecretPayloadError> for NookFailure {
    fn from(error: &SecretPayloadError) -> Self {
        match error {
            SecretPayloadError::Validation(inner) => Self::from(inner),
            SecretPayloadError::UnknownSecretType { .. }
            | SecretPayloadError::InvalidLogin(_)
            | SecretPayloadError::InvalidApiKey(_)
            | SecretPayloadError::InvalidSeedPhrase(_)
            | SecretPayloadError::InvalidSecureNote(_)
            | SecretPayloadError::InvalidPasskey { .. }
            | SecretPayloadError::InvalidPasskeyYaml(_)
            | SecretPayloadError::PasskeyCreationRequiresAuthenticator
            | SecretPayloadError::InvalidAuthenticator(_)
            | SecretPayloadError::InvalidCreditCard(_)
            | SecretPayloadError::InvalidPerson(_)
            | SecretPayloadError::InvalidAddress(_)
            | SecretPayloadError::InvalidIdentityDocument(_)
            | SecretPayloadError::InvalidInternationalAccount(_)
            | SecretPayloadError::InvalidDomesticAccount(_)
            | SecretPayloadError::PersonalDataViewUnavailable { .. }
            | SecretPayloadError::InvalidFileAttachment { .. }
            | SecretPayloadError::InvalidFileAttachmentYaml(_)
            | SecretPayloadError::Serialize(_) => Self::Vault(VaultFailure::SecretPayload(
                SecretPayloadErrorKind::from(error),
            )),
        }
    }
}

impl From<&DatabaseError> for NookFailure {
    fn from(error: &DatabaseError) -> Self {
        match error {
            DatabaseError::VaultFormat(inner) => Self::from(inner),
            DatabaseError::VaultCrypto(inner) => Self::from(inner),
            DatabaseError::SecretPayload(inner) => Self::from(inner),
            DatabaseError::Validation(inner) => Self::from(inner),
            DatabaseError::MissingSecretType { .. } => {
                Self::Vault(VaultFailure::Database(DatabaseErrorKind::from(error)))
            }
        }
    }
}

impl From<&SessionError> for NookFailure {
    fn from(error: &SessionError) -> Self {
        match error {
            SessionError::Validation(inner) => Self::from(inner),
            SessionError::SecretPayload(inner) => Self::from(inner),
            SessionError::VaultCrypto(inner) => Self::from(inner),
            SessionError::EmptyProjectionCache
            | SessionError::ProjectionCacheOfAnotherVault
            | SessionError::ReplacementIdUnchanged
            | SessionError::SecretNotFound { .. }
            | SessionError::SecretAlreadyExists { .. }
            | SessionError::SearchCatalogSerialize(_)
            | SessionError::SearchCatalogInvalid(_) => {
                Self::Vault(VaultFailure::Session(SessionErrorKind::from(error)))
            }
        }
    }
}

impl From<&VaultEpochError> for NookFailure {
    fn from(error: &VaultEpochError) -> Self {
        match error {
            VaultEpochError::MultiDevice(inner) => Self::from(inner),
            VaultEpochError::VaultCrypto(inner) => Self::from(inner),
            VaultEpochError::SecretPayload(inner) => Self::from(inner),
            VaultEpochError::Validation(inner) => Self::from(inner),
            VaultEpochError::MemberRecordsSerialize(_)
            | VaultEpochError::MissingSecretType { .. } => {
                Self::Vault(VaultFailure::VaultEpoch(VaultEpochErrorKind::from(error)))
            }
        }
    }
}

impl From<&VaultFormatError> for NookFailure {
    fn from(error: &VaultFormatError) -> Self {
        match error {
            VaultFormatError::Validation(inner) => Self::from(inner),
            VaultFormatError::UnrecognizedFormat { .. }
            | VaultFormatError::YamlSerialize(_)
            | VaultFormatError::YamlParseVersion(_)
            | VaultFormatError::YamlParseStoreId(_)
            | VaultFormatError::YamlParseName(_)
            | VaultFormatError::YamlMissingSections
            | VaultFormatError::InvalidAuthRecord(_)
            | VaultFormatError::JsonSerialize(_)
            | VaultFormatError::YamlParseArchitecture(_)
            | VaultFormatError::UnsupportedSchemaVersion { .. } => {
                Self::Vault(VaultFailure::VaultFormat(VaultFormatErrorKind::from(error)))
            }
        }
    }
}

impl From<&VaultSyncError> for NookFailure {
    fn from(error: &VaultSyncError) -> Self {
        match error {
            VaultSyncError::VaultFormat(inner) => Self::from(inner),
            VaultSyncError::UnexpectedYamlSyncOutcome { .. }
            | VaultSyncError::StoreIdMismatch { .. }
            | VaultSyncError::MissingStoreId
            | VaultSyncError::ProviderDisappeared { .. }
            | VaultSyncError::RemoteChangedDuringWrite => {
                Self::Vault(VaultFailure::VaultSync(VaultSyncErrorKind::from(error)))
            }
        }
    }
}
