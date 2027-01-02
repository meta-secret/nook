//! Vault storage, session, and payload errors become vault failures;
//! rejected inputs become validation failures.

use super::super::{EngineFailure, EnginePrecondition, NookFailure, VaultFailure};
use crate::{
    DatabaseError, DatabaseErrorKind, DriveInviteError, EnrollmentError, EnrollmentErrorKind,
    MultiDeviceErrorKind, PasswordError, PasswordErrorKind, SecretImportError, SecretPayloadError,
    SecretPayloadErrorKind, SeedPhraseError, SessionError, SessionErrorKind, ValidationError,
    ValidationKind, VaultEpochError, VaultEpochErrorKind, VaultError, VaultFormatError,
    VaultFormatErrorKind, VaultHistoryError, VaultRecordValidationError, VaultSyncError,
    VaultSyncErrorKind,
};

impl From<&VaultError> for NookFailure {
    fn from(error: &VaultError) -> Self {
        match error {
            VaultError::History(error) => Self::Vault(VaultFailure::MultiDevice(match error {
                VaultHistoryError::SigningActor(_) => MultiDeviceErrorKind::InvalidMemberId,
                VaultHistoryError::Roster(_)
                | VaultHistoryError::Order(_)
                | VaultHistoryError::MissingEvent(_)
                | VaultHistoryError::SignedHistory(_) => {
                    MultiDeviceErrorKind::InvalidDeviceIdentity
                }
            })),
            VaultError::Event(inner) => Self::from(inner),
            VaultError::Enrollment(inner) => Self::from(inner),
            VaultError::Validation(inner) => Self::from(inner),
            VaultError::ProviderValidation(error) => Self::Validation(ValidationKind::from(error)),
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

impl From<&DriveInviteError> for NookFailure {
    fn from(error: &DriveInviteError) -> Self {
        match error {
            DriveInviteError::Enrollment(error) => Self::from(error),
            DriveInviteError::Time(_) => {
                Self::Vault(VaultFailure::Enrollment(EnrollmentErrorKind::InvalidCode))
            }
        }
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

impl From<&SecretImportError> for NookFailure {
    fn from(error: &SecretImportError) -> Self {
        match error {
            SecretImportError::Validation(cause) => Self::from(cause),
            SecretImportError::Crypto(cause) => Self::from(cause),
            SecretImportError::GenerateId(cause) => Self::from(cause),
            SecretImportError::Payload(cause) => Self::from(cause),
            SecretImportError::MissingType(_)
            | SecretImportError::AmbiguousPasskey
            | SecretImportError::InvalidBatchPosition
            | SecretImportError::MismatchedRecord => Self::Engine(EngineFailure::Precondition(
                EnginePrecondition::StateInvariant,
            )),
        }
    }
}

impl From<&SecretPayloadError> for NookFailure {
    fn from(error: &SecretPayloadError) -> Self {
        match error {
            SecretPayloadError::Validation(inner) => Self::from(inner),
            SecretPayloadError::InvalidSeedPhrase(SeedPhraseError::Empty) => {
                Self::Validation(ValidationKind::Bip39Empty)
            }
            SecretPayloadError::InvalidSeedPhrase(SeedPhraseError::Invalid(_)) => {
                Self::Validation(ValidationKind::Bip39Invalid)
            }
            SecretPayloadError::UnknownSecretType(_)
            | SecretPayloadError::InvalidLogin(_)
            | SecretPayloadError::InvalidApiKey(_)
            | SecretPayloadError::InvalidSeedPhrase(SeedPhraseError::Yaml(_))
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
            DatabaseError::MissingSecretType => {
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
            VaultEpochError::MemberRecordsSerialize(_) | VaultEpochError::MissingSecretType => {
                Self::Vault(VaultFailure::VaultEpoch(VaultEpochErrorKind::from(error)))
            }
        }
    }
}

impl From<&VaultRecordValidationError> for NookFailure {
    fn from(error: &VaultRecordValidationError) -> Self {
        match error {
            VaultRecordValidationError::Policy(cause) => Self::from(cause),
            VaultRecordValidationError::ShareSet(_) => {
                Self::Validation(ValidationKind::InvalidSentinelShareSet)
            }
        }
    }
}

impl From<&VaultFormatError> for NookFailure {
    fn from(error: &VaultFormatError) -> Self {
        match error {
            VaultFormatError::Validation(inner) => Self::from(inner),
            VaultFormatError::UnrecognizedFormat
            | VaultFormatError::YamlSerialize(_)
            | VaultFormatError::YamlParseVersion(_)
            | VaultFormatError::YamlParseStoreId(_)
            | VaultFormatError::YamlParseName(_)
            | VaultFormatError::YamlMissingSections
            | VaultFormatError::InvalidAuthRecord(_)
            | VaultFormatError::JsonSerialize(_)
            | VaultFormatError::YamlParseArchitecture(_) => {
                Self::Vault(VaultFailure::VaultFormat(VaultFormatErrorKind::from(error)))
            }
        }
    }
}

impl From<&VaultSyncError> for NookFailure {
    fn from(error: &VaultSyncError) -> Self {
        match error {
            VaultSyncError::VaultFormat(inner) => Self::from(inner),
            VaultSyncError::StoreIdMismatch { .. }
            | VaultSyncError::MissingStoreId
            | VaultSyncError::ProviderDisappeared { .. }
            | VaultSyncError::RemoteChangedDuringWrite => {
                Self::Vault(VaultFailure::VaultSync(VaultSyncErrorKind::from(error)))
            }
        }
    }
}
