//! On-disk vault YAML format errors.

use nook_auth2::{MultiDeviceError, ValidationError};
use nook_i18n::keys;
use thiserror::Error;

/// YAML diagnostics can quote the document. Only the location is safe to retain.
#[derive(Debug, Error)]
pub enum VaultYamlError {
    #[error("Invalid stored YAML")]
    Malformed,
    #[error("Invalid stored YAML")]
    Located(serde_yaml::Location),
}

impl From<serde_yaml::Error> for VaultYamlError {
    fn from(error: serde_yaml::Error) -> Self {
        match error.location() {
            Some(location) => Self::Located(location),
            None => Self::Malformed,
        }
    }
}

#[derive(Debug, Error)]
pub enum VaultRecordError {
    #[error("{0}")]
    Direct(#[from] VaultRecordFailure),
    #[error("invalid vault record")]
    InvalidRecord(#[source] VaultRecordFailure),
}

#[derive(Debug, Error)]
pub enum VaultRecordFailure {
    #[error("{0}")]
    Metadata(#[source] MultiDeviceError),
    #[error("vault record does not match its section")]
    Section,
    #[error("browser-local device wrapper in vault projection")]
    DeviceWrapper,
    #[error("missing encrypted storage envelope")]
    MissingEnvelope,
}

impl VaultRecordError {
    pub(crate) fn for_sync(self) -> Self {
        match self {
            Self::Direct(reason) | Self::InvalidRecord(reason) => Self::InvalidRecord(reason),
        }
    }
}

impl From<MultiDeviceError> for VaultRecordError {
    fn from(error: MultiDeviceError) -> Self {
        Self::Direct(VaultRecordFailure::Metadata(error))
    }
}

/// The record shape must be checked even before a Sentinel policy is admitted.
#[derive(Debug, Error)]
pub enum VaultRecordValidationError {
    #[error("{0}")]
    Policy(#[from] ValidationError),
    #[error("{}", keys::ErrorsKey::ValidationInvalidSentinelShareSet)]
    ShareSet(#[source] MultiDeviceError),
}

impl From<ValidationError> for VaultFormatError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(VaultRecordValidationError::Policy(error))
    }
}

pub type VaultFormatResult<T> = Result<T, VaultFormatError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(VaultFormatErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(
    doc = "Why a stored vault could not be read or written, without its contents."
)]
pub enum VaultFormatError {
    #[error("Unrecognized vault format")]
    UnrecognizedFormat,

    #[error("Failed to serialize stored YAML")]
    YamlSerialize(#[source] serde_yaml::Error),

    #[error("Failed to parse stored YAML for vault version")]
    YamlParseVersion(#[source] VaultYamlError),

    #[error("Failed to parse stored YAML for store id")]
    YamlParseStoreId(#[source] VaultYamlError),

    #[error("Failed to parse stored YAML for vault name")]
    YamlParseName(#[source] VaultYamlError),

    #[error("Failed to parse stored YAML: expected secrets/auth/joins/members sections")]
    YamlMissingSections,

    #[error("Failed to parse a stored auth record: {0}")]
    InvalidAuthRecord(#[from] VaultRecordError),

    #[error("Failed to serialize a stored auth record")]
    JsonSerialize(#[source] serde_json::Error),

    #[error("Failed to parse stored YAML for architecture modes")]
    YamlParseArchitecture(#[source] VaultYamlError),

    #[error("{0}")]
    Validation(#[from] VaultRecordValidationError),
}
