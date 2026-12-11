//! On-disk vault YAML format errors.

use nook_auth2::ValidationError;
use thiserror::Error;

pub type VaultFormatResult<T> = Result<T, VaultFormatError>;

#[derive(Debug, Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(VaultFormatErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(
    doc = "Why a stored vault could not be read or written, without its contents."
)]
pub enum VaultFormatError {
    #[error("Unrecognized vault format (first non-empty line: {first_line:?})")]
    UnrecognizedFormat { first_line: String },

    #[error("Failed to serialize stored YAML")]
    YamlSerialize(#[source] serde_yaml::Error),

    #[error("Failed to parse stored YAML for vault version")]
    YamlParseVersion(#[source] serde_yaml::Error),

    #[error("Failed to parse stored YAML for store id")]
    YamlParseStoreId(#[source] serde_yaml::Error),

    #[error("Failed to parse stored YAML for vault name")]
    YamlParseName(#[source] serde_yaml::Error),

    #[error("Failed to parse stored YAML: expected secrets/auth/joins/members sections")]
    YamlMissingSections,

    #[error("Failed to parse a stored auth record: {0}")]
    InvalidAuthRecord(String),

    #[error("Failed to serialize a stored auth record")]
    JsonSerialize(#[source] serde_json::Error),

    #[error("Failed to parse stored YAML for architecture modes")]
    YamlParseArchitecture(#[source] serde_yaml::Error),

    #[error(
        "Vault schema version {found} is newer than this app supports (max {max_supported}). Update Nook or use a pinned older app if you need rollback."
    )]
    UnsupportedSchemaVersion {
        found: crate::VaultSchemaVersion,
        max_supported: crate::VaultSchemaVersion,
    },

    #[error(transparent)]
    Validation(#[from] ValidationError),
}
