#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

use serde::{Deserialize, Serialize};
use std::{fmt, mem};
use tsify::Tsify;
use zeroize::ZeroizeOnDrop;

use super::{DEFAULT_GITHUB_REPO_NAME, ValidationError, ValidationResult};
use crate::DrivePermissionUrlError;

mod github;
mod s3;
mod s3_service;

pub use github::*;
pub use nook_auth2::{GithubPat, GithubPatMask, ProviderTargetKey};
pub use s3::{
    S3AccessKey, S3Connection, S3ConnectionDraft, S3DraftField, S3DraftFieldError,
    S3DraftValidation, S3KeyDraft, S3Location,
};
pub use s3_service::{S3EndpointService, S3KnownService, S3ServiceGuide};

/// Validated Google Drive folder id used by shared provider connections.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct GoogleDriveFolderId(String);

impl TryFrom<String> for GoogleDriveFolderId {
    type Error = ValidationError;
    fn try_from(raw: String) -> ValidationResult<Self> {
        Self::parse(&raw)
    }
}

impl GoogleDriveFolderId {
    /// Validated folder IDs consist entirely of unreserved URL characters.
    pub fn permissions_url(&self) -> Result<url::Url, DrivePermissionUrlError> {
        let Self(id) = self;
        url::Url::parse(&format!(
            "https://www.googleapis.com/drive/v3/files/{id}/permissions"
        ))
        .map_err(DrivePermissionUrlError::Target)
    }

    /// A Drive folder id: at most 256 ASCII letters, digits, `-`, and `_`.
    /// Every flow passes the id Drive returned, so a pasted folder URL is no
    /// id.
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        match raw.trim() {
            "" => Err(ValidationError::SharedStorageTargetRequired),
            id if id.len() > 256
                || !id.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
                }) =>
            {
                Err(ValidationError::SharedStorageTargetInvalid)
            }
            id => Ok(Self(id.to_owned())),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Validated OAuth access token (Drive / iCloud connect boundary).
#[derive(Clone, PartialEq, Eq, Hash, ZeroizeOnDrop)]
pub struct OauthAccessToken(String);

impl OauthAccessToken {
    pub fn parse(raw: &str) -> ValidationResult<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ValidationError::OauthAccessTokenEmpty);
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(mut self) -> String {
        mem::take(&mut self.0)
    }
}

impl fmt::Debug for OauthAccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OauthAccessToken([REDACTED])")
    }
}

impl fmt::Display for OauthAccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl AsRef<str> for OauthAccessToken {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// The shareable My Drive folder that holds a vault's Google Drive event files.
///
/// Every Google Drive provider is shared: Nook writes app-created files with
/// `drive.file` and reads files created by other authorized accounts with
/// `drive.readonly`. Access is managed through the folder's Drive permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveEventParent {
    pub folder_id: String,
}

impl DriveEventParent {
    #[must_use]
    pub fn shared_folder_id(folder_id: &str) -> Self {
        Self {
            folder_id: folder_id.trim().to_owned(),
        }
    }

    /// The vault folder a Drive connection names. A connection without one is
    /// not connectable.
    pub fn parse_folder_id(folder_id: &str) -> ValidationResult<Self> {
        match folder_id.trim() {
            "" => Err(ValidationError::SharedStorageTargetRequired),
            folder_id => Ok(Self::shared_folder_id(folder_id)),
        }
    }
}

impl GoogleDriveFolderId {
    pub(crate) fn target_for(
        &self,
        principal: nook_auth2::ProviderPrincipal<'_>,
    ) -> ProviderTargetKey {
        let Self(folder) = self;
        principal.at(format!("oauth-file:google-drive:shared:{folder}"))
    }
}

impl From<&GoogleDriveFolderId> for nook_event_log::KeyringMountTargetV1 {
    fn from(GoogleDriveFolderId(folder): &GoogleDriveFolderId) -> Self {
        Self::GoogleDrive {
            folder_id: folder.clone(),
        }
    }
}

impl From<&GoogleDriveFolderId> for DriveEventParent {
    fn from(GoogleDriveFolderId(folder): &GoogleDriveFolderId) -> Self {
        Self::shared_folder_id(folder)
    }
}
