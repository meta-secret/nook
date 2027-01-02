#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use crate::ValidationKind;
use nook_auth2::JsonInputError;
use std::{fmt, num::TryFromIntError};
use time::error::Parse;
use url::ParseError;

use crate::ReplicationType;
use crate::errors::{ValidationError, ValidationResult};
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

mod provider_configuration;
pub use provider_configuration::*;

/// Provider setup retains parser failures inside Rust. The browser receives
/// the same validation kind as it does for a rejected field.
#[derive(Debug, thiserror::Error)]
pub enum ProviderValidationError {
    #[error("{0}")]
    Field(#[from] ValidationError),
    #[error("{}", ValidationError::S3EndpointInvalid)]
    Endpoint(#[from] ParseError),
    #[error("{}", ValidationError::S3SecretAccessKeyRequired)]
    SecretAccessKey(#[source] ValidationError),
    #[error("{}", ValidationError::IsoTimestampInvalid)]
    Timestamp(#[from] Parse),
    #[error("{}", ValidationError::IsoTimestampInvalid)]
    Milliseconds(#[from] TryFromIntError),
    #[error("{}", ValidationError::SharedStorageTargetRequired)]
    ShareEncoding(#[source] serde_json::Error),
    #[error("{}", ValidationError::SharedStorageTargetRequired)]
    ShareDecoding(#[source] JsonInputError),
}

impl From<&ProviderValidationError> for ValidationKind {
    fn from(error: &ProviderValidationError) -> Self {
        match error {
            ProviderValidationError::Field(error) => Self::from(error),
            ProviderValidationError::Endpoint(_) => Self::S3EndpointInvalid,
            ProviderValidationError::SecretAccessKey(_) => Self::S3SecretAccessKeyRequired,
            ProviderValidationError::Timestamp(_) | ProviderValidationError::Milliseconds(_) => {
                Self::IsoTimestampInvalid
            }
            ProviderValidationError::ShareEncoding(_)
            | ProviderValidationError::ShareDecoding(_) => Self::SharedStorageTargetRequired,
        }
    }
}

/// Backend that persists the encrypted vault file.
///
/// New backends (S3, IPFS, …) plug in as new variants — the rest of the
/// pipeline pattern-matches on the enum rather than threading raw strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum StorageMode {
    /// `IndexedDB` on this device only.
    Local,
    /// GitHub repository (authenticated with a PAT).
    Github,
    /// Shareable Google Drive folder (authenticated with OAuth access token).
    GoogleDrive,
    /// Shared `CloudKit` record zone (authenticated with `CloudKit` web auth token).
    ICloud,
    /// S3-compatible bucket (each request signed with this device's own key).
    S3,
}

impl fmt::Display for StorageMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Local => "local",
            Self::Github => "github",
            Self::GoogleDrive => "google-drive",
            Self::ICloud => "icloud",
            Self::S3 => "s3",
        })
    }
}

pub const DEFAULT_GITHUB_REPO_NAME: &str = "nook";

/// Which provider a row, a draft, or the picker's choice is. It is derived
/// from a row or a draft and never stored beside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "type",
    content = "preset",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub enum ProviderKind {
    Local,
    LocalFolder,
    Github,
    OauthFile(OAuthFilePreset),
    /// S3-compatible storage: endpoint, region, bucket, key prefix, and this
    /// device's own access key.
    S3,
}

impl From<ProviderKind> for StorageMode {
    fn from(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Local | ProviderKind::LocalFolder => StorageMode::Local,
            ProviderKind::Github => StorageMode::Github,
            ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive) => StorageMode::GoogleDrive,
            ProviderKind::OauthFile(OAuthFilePreset::ICloud) => StorageMode::ICloud,
            ProviderKind::S3 => StorageMode::S3,
        }
    }
}

impl From<ProviderKind> for keys::ToastsKey {
    /// The toast a successful connect shows. Both OAuth presets keep the
    /// Google Drive wording they show today.
    fn from(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Local => keys::ToastsKey::LocalLoaded,
            ProviderKind::LocalFolder => keys::ToastsKey::LocalFolderConnected,
            ProviderKind::Github => keys::ToastsKey::GithubConnected,
            ProviderKind::OauthFile(_) => keys::ToastsKey::GoogleDriveConnected,
            ProviderKind::S3 => keys::ToastsKey::S3Connected,
        }
    }
}

impl ProviderKind {
    pub(crate) fn unsupported_replication(self, replication: ReplicationType) -> ValidationError {
        ValidationError::UnsupportedProviderReplication {
            provider: match self {
                Self::Local => "local",
                Self::LocalFolder => "local-folder",
                Self::Github => "github",
                Self::OauthFile(OAuthFilePreset::GoogleDrive) => "google-drive",
                Self::OauthFile(OAuthFilePreset::ICloud) => "icloud",
                Self::S3 => "s3",
            }
            .to_owned(),
            replication_type: match replication {
                ReplicationType::Personal => "personal",
                ReplicationType::Shared => "shared",
            }
            .to_owned(),
        }
    }
}

/// The provider a setup heading names and the host's words for keeping the
/// vault in this browser only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSetupNameRequest {
    pub kind: ProviderKind,
    pub this_browser_key: String,
}

/// The host supplies the local title, while the picker owns remote labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSetupHeading {
    ThisBrowser,
    Storage(keys::AuthStorageKey),
    Picker(keys::ProviderPickerKey),
}

impl From<ProviderKind> for ProviderSetupHeading {
    fn from(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Local => Self::ThisBrowser,
            ProviderKind::LocalFolder => Self::Picker(keys::ProviderPickerKey::LocalFolder),
            ProviderKind::Github => Self::Storage(keys::AuthStorageKey::Github),
            ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive) => {
                Self::Picker(keys::ProviderPickerKey::GoogleDrive)
            }
            ProviderKind::OauthFile(OAuthFilePreset::ICloud) => {
                Self::Picker(keys::ProviderPickerKey::Icloud)
            }
            ProviderKind::S3 => Self::Picker(keys::ProviderPickerKey::S3),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum OAuthFilePreset {
    GoogleDrive,
    #[serde(rename = "icloud")]
    ICloud,
}

/// Which `CloudKit` database exposes a shared record hierarchy to this account.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum ICloudShareRole {
    Owner,
    Participant,
}

/// Stable, non-secret `CloudKit` location for one shared Nook event hierarchy.
///
/// This is persisted with the sync provider and copied through enrollment. It
/// deliberately contains no `CloudKit` web-auth token; every account signs in
/// independently. `short_guid` is the acceptance handle, while the zone/root
/// fields route `CloudKit` Web Services after the share has been accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ICloudSharedTarget {
    pub role: ICloudShareRole,
    pub zone_name: String,
    pub owner_record_name: String,
    pub root_record_name: String,
    pub short_guid: String,
}

impl TryFrom<&ICloudSharedTarget> for ICloudShareTargetId {
    type Error = ProviderValidationError;

    /// Serialize the target into the opaque provider/enrollment storage id.
    fn try_from(target: &ICloudSharedTarget) -> Result<Self, Self::Error> {
        for component in [
            &target.zone_name,
            &target.owner_record_name,
            &target.root_record_name,
            &target.short_guid,
        ] {
            if component.trim().is_empty() {
                return Err(ValidationError::SharedStorageTargetRequired.into());
            }
        }
        serde_json::to_string(target)
            .map(|encoded| Self(format!("icloud-share-v1:{encoded}")))
            .map_err(ProviderValidationError::ShareEncoding)
    }
}

impl TryFrom<&str> for ICloudSharedTarget {
    type Error = ProviderValidationError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let encoded = value
            .trim()
            .strip_prefix("icloud-share-v1:")
            .ok_or(ValidationError::SharedStorageTargetRequired)?;
        let target: Self = serde_json::from_str(encoded)
            .map_err(|cause| ProviderValidationError::ShareDecoding(cause.into()))?;
        Self::new(
            target.role,
            &target.zone_name,
            &target.owner_record_name,
            &target.root_record_name,
            &target.short_guid,
        )
        .map_err(Into::into)
    }
}

impl ICloudSharedTarget {
    fn required(value: &str) -> ValidationResult<String> {
        let value = value.trim();
        if value.is_empty() {
            return Err(ValidationError::SharedStorageTargetRequired);
        }
        Ok(value.to_owned())
    }

    pub fn new(
        role: ICloudShareRole,
        zone_name: &str,
        owner_record_name: &str,
        root_record_name: &str,
        short_guid: &str,
    ) -> ValidationResult<Self> {
        Ok(Self {
            role,
            zone_name: Self::required(zone_name)?,
            owner_record_name: Self::required(owner_record_name)?,
            root_record_name: Self::required(root_record_name)?,
            short_guid: Self::required(short_guid)?,
        })
    }
}

/// The storage id of one `CloudKit` share, `icloud-share-v1:{target}`, as a row,
/// a draft, and a connection hold it. It reads back only when it names a
/// complete [`ICloudSharedTarget`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct ICloudShareTargetId(String);

impl ICloudShareTargetId {
    pub(crate) fn target_for(
        &self,
        principal: nook_auth2::ProviderPrincipal<'_>,
    ) -> ProviderTargetKey {
        let Self(id) = self;
        principal.at(format!("oauth-file:icloud:{id}"))
    }
}

impl From<&ICloudShareTargetId> for nook_event_log::KeyringMountTargetV1 {
    fn from(ICloudShareTargetId(id): &ICloudShareTargetId) -> Self {
        Self::ICloud {
            share_target: id.clone(),
        }
    }
}

impl TryFrom<&ICloudShareTargetId> for ICloudSharedTarget {
    type Error = ProviderValidationError;

    /// The share and zone the id names.
    fn try_from(ICloudShareTargetId(id): &ICloudShareTargetId) -> Result<Self, Self::Error> {
        Self::try_from(id.as_str())
    }
}

impl ICloudShareTargetId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        let Self(id) = self;
        id
    }
}

/// Kept trimmed, as the share was created or accepted.
impl TryFrom<String> for ICloudShareTargetId {
    type Error = ProviderValidationError;
    fn try_from(id: String) -> Result<Self, Self::Error> {
        ICloudSharedTarget::try_from(id.as_str())?;
        Ok(Self(id.trim().to_owned()))
    }
}

#[cfg(test)]
#[allow(clippy::unnecessary_wraps)]
mod tests {

    use super::*;

    #[test]
    fn a_kind_is_tagged_by_its_type_and_names_its_mode_toast_and_heading() -> anyhow::Result<()> {
        let drive = ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive);
        let icloud = ProviderKind::OauthFile(OAuthFilePreset::ICloud);
        for (kind, wire, mode, label, toast, heading) in [
            (
                ProviderKind::Local,
                serde_json::json!({ "type": "local" }),
                StorageMode::Local,
                "local",
                keys::ToastsKey::LocalLoaded,
                ProviderSetupHeading::ThisBrowser,
            ),
            (
                ProviderKind::LocalFolder,
                serde_json::json!({ "type": "local-folder" }),
                StorageMode::Local,
                "local-folder",
                keys::ToastsKey::LocalFolderConnected,
                ProviderSetupHeading::Picker(keys::ProviderPickerKey::LocalFolder),
            ),
            (
                ProviderKind::Github,
                serde_json::json!({ "type": "github" }),
                StorageMode::Github,
                "github",
                keys::ToastsKey::GithubConnected,
                ProviderSetupHeading::Storage(keys::AuthStorageKey::Github),
            ),
            (
                drive,
                serde_json::json!({ "type": "oauth-file", "preset": "google-drive" }),
                StorageMode::GoogleDrive,
                "google-drive",
                keys::ToastsKey::GoogleDriveConnected,
                ProviderSetupHeading::Picker(keys::ProviderPickerKey::GoogleDrive),
            ),
            (
                icloud,
                serde_json::json!({ "type": "oauth-file", "preset": "icloud" }),
                StorageMode::ICloud,
                "icloud",
                keys::ToastsKey::GoogleDriveConnected,
                ProviderSetupHeading::Picker(keys::ProviderPickerKey::Icloud),
            ),
            (
                ProviderKind::S3,
                serde_json::json!({ "type": "s3" }),
                StorageMode::S3,
                "s3",
                keys::ToastsKey::S3Connected,
                ProviderSetupHeading::Picker(keys::ProviderPickerKey::S3),
            ),
        ] {
            assert_eq!(serde_json::to_value(kind)?, wire);
            assert_eq!(serde_json::from_value::<ProviderKind>(wire)?, kind);
            assert_eq!(StorageMode::from(kind), mode);
            assert_eq!(
                kind.unsupported_replication(ReplicationType::Shared),
                ValidationError::UnsupportedProviderReplication {
                    provider: label.to_owned(),
                    replication_type: "shared".to_owned(),
                }
            );
            assert_eq!(keys::ToastsKey::from(kind), toast);
            assert_eq!(ProviderSetupHeading::from(kind), heading);
        }
        for damaged in [
            serde_json::json!({ "type": "oauth-file" }),
            serde_json::json!({ "type": "github", "preset": "google-drive" }),
            serde_json::json!({ "type": "oauth-file", "preset": "dropbox" }),
            serde_json::json!("github"),
        ] {
            assert!(
                serde_json::from_value::<ProviderKind>(damaged.clone()).is_err(),
                "{damaged}"
            );
        }
        Ok(())
    }

    #[test]
    fn an_icloud_share_id_reads_back_only_when_it_names_a_share() -> anyhow::Result<()> {
        const WIRE: &str = r#"icloud-share-v1:{"role":"owner","zoneName":"nook-zone","ownerRecordName":"owner-record","rootRecordName":"root-record","shortGuid":"short-guid"}"#;
        let storage_id = ICloudShareTargetId::try_from(&ICloudSharedTarget::new(
            ICloudShareRole::Owner,
            "nook-zone",
            "owner-record",
            "root-record",
            "short-guid",
        )?)?;
        let id = ICloudShareTargetId::try_from(format!(" {WIRE} "))?;
        assert_eq!(id, storage_id);
        assert_eq!(ICloudSharedTarget::try_from(&id)?.zone_name, "nook-zone");
        assert_eq!(
            serde_json::from_value::<ICloudShareTargetId>(serde_json::json!(WIRE))?,
            id
        );
        for damaged in ["", "nook-events", "icloud-share-v1:{}"] {
            assert!(ICloudShareTargetId::try_from(damaged.to_owned()).is_err());
        }
        assert!(ICloudShareTargetId::DECL.ends_with("export type ICloudShareTargetId = string;"));
        Ok(())
    }

    #[test]
    fn storage_mode_has_its_string_tag() -> anyhow::Result<()> {
        assert_eq!(format!("provider={}", StorageMode::Local), "provider=local");
        assert_eq!(
            format!("provider={}", StorageMode::Github),
            "provider=github"
        );
        assert_eq!(
            format!("provider={}", StorageMode::GoogleDrive),
            "provider=google-drive"
        );
        assert_eq!(
            format!("provider={}", StorageMode::ICloud),
            "provider=icloud"
        );
        assert_eq!(format!("provider={}", StorageMode::S3), "provider=s3");
        assert_eq!(format!("{}", StorageMode::Local), "local");
        Ok(())
    }

    #[test]
    fn validate_oauth_access_token_rejects_empty() -> anyhow::Result<()> {
        assert!(OauthAccessToken::parse(" ").is_err());
        let oauth = OauthAccessToken::parse(" token ")?;
        let pat = GithubPat::try_from(" token ")?;
        assert_eq!(oauth, OauthAccessToken::parse("token")?);
        assert_eq!(pat, GithubPat::try_from("token")?);
        assert!(!format!("{oauth} {oauth:?} {pat} {pat:?}").contains("token"));
        Ok(())
    }

    #[test]
    fn drive_connections_require_the_shared_folder() -> anyhow::Result<()> {
        assert_eq!(
            DriveEventParent::parse_folder_id(" my-drive-folder ")?,
            DriveEventParent::shared_folder_id("my-drive-folder")
        );
        // Every Drive provider is shared: no connection falls back to a hidden folder.
        for unnamed in ["", " \t "] {
            assert_eq!(
                DriveEventParent::parse_folder_id(unnamed),
                Err(ValidationError::SharedStorageTargetRequired)
            );
        }
        Ok(())
    }

    #[test]
    fn icloud_shared_target_roundtrips_without_credentials() -> anyhow::Result<()> {
        let owner = ICloudSharedTarget::new(
            ICloudShareRole::Owner,
            "nook-zone",
            "owner-record",
            "root-record",
            "short-guid",
        )?;
        let storage_id = ICloudShareTargetId::try_from(&owner)?;
        assert_eq!(ICloudSharedTarget::try_from(&storage_id)?, owner);
        let invalid = ICloudSharedTarget {
            short_guid: " ".to_owned(),
            ..owner
        };
        assert!(matches!(
            ICloudShareTargetId::try_from(&invalid),
            Err(ProviderValidationError::Field(
                ValidationError::SharedStorageTargetRequired
            ))
        ));
        // Every iCloud provider is shared: a plain record ref is not a target.
        assert!(ICloudSharedTarget::try_from("").is_err());
        assert!(ICloudSharedTarget::try_from("nook-events").is_err());
        assert!(ICloudSharedTarget::try_from("icloud-share-v1:{}").is_err());
        let Err(rejection) =
            ICloudSharedTarget::try_from(r#"icloud-share-v1:{"role":"private-principal"}"#)
        else {
            anyhow::bail!("the share accepted an unknown role");
        };
        assert_eq!(
            ValidationKind::from(&rejection),
            ValidationKind::SharedStorageTargetRequired
        );
        assert!(!format!("{rejection:?}").contains("private-principal"));
        Ok(())
    }

    #[test]
    fn a_drive_folder_id_is_an_id_and_never_a_folder_url() -> anyhow::Result<()> {
        assert_eq!(
            GoogleDriveFolderId::parse(" folder_ABC-123 ")?.as_str(),
            "folder_ABC-123"
        );
        assert_eq!(
            GoogleDriveFolderId::parse(" "),
            Err(ValidationError::SharedStorageTargetRequired)
        );
        for pasted in [
            "https://drive.google.com/drive/u/1/folders/folder_ABC-123?resourcekey=key",
            "https://drive.google.com/drive/folders/folder_ABC-123",
            "folders/folder_ABC-123",
            "folder ABC",
            &"a".repeat(257),
        ] {
            assert_eq!(
                GoogleDriveFolderId::parse(pasted),
                Err(ValidationError::SharedStorageTargetInvalid),
                "{pasted}"
            );
        }
        Ok(())
    }
}
