#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! What kind of failure stopped a provider operation, safe to log.
//!
//! A native provider error message can carry file names or response bodies,
//! so hosts never log it. This keeps only its category: the HTTP status class
//! a provider answered with, a network failure, a busy vault engine, or the
//! layer that failed.
//!
//! A failure the web must tell apart carries a stable [`ProviderFailureCode`],
//! classified here from the message every WASM export rejects with.

use http::StatusCode;
use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

impl crate::PasswordManagerImportError {
    /// Safe, actionable rejection for a CSV or KDBX import.
    #[must_use]
    pub const fn translation_key(&self) -> keys::PasswordImportKey {
        match self {
            Self::PasswordRequired => keys::PasswordImportKey::PasswordRequired,
            Self::UnlockFailed => keys::PasswordImportKey::InvalidPassword,
            Self::TooLarge => keys::PasswordImportKey::KdbxTooLarge,
            Self::CsvTooLarge => keys::PasswordImportKey::ExportTooLarge,
            Self::CostTooHigh => keys::PasswordImportKey::CostTooHigh,
            Self::Unsupported => keys::PasswordImportKey::UnsupportedProtection,
            Self::Invalid => keys::PasswordImportKey::InvalidExport,
        }
    }
}

impl crate::ProtonPassImportError {
    /// Discard archive paths, JSON fragments and underlying parser errors.
    #[must_use]
    pub const fn translation_key(&self) -> keys::PasswordImportKey {
        match self {
            Self::EncryptedExport => keys::PasswordImportKey::PasswordRequired,
            Self::InvalidPassword => keys::PasswordImportKey::InvalidPassword,
            Self::ExportTooLarge => keys::PasswordImportKey::ExportTooLarge,
            Self::UnsupportedEncryption => keys::PasswordImportKey::UnsupportedProtection,
            Self::MissingDataFile | Self::InvalidExport(_) | Self::InvalidData(_) => {
                keys::PasswordImportKey::InvalidExport
            }
        }
    }
}

/// The stable code of a provider failure the web tells apart from others.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderFailureCode {
    /// GitHub rejected this device's token.
    GitHubTokenRejected,
    /// The S3 server refused this device's key.
    S3KeyAccessDenied,
    /// A vault's folder on the provider holds another vault's events.
    VaultFolderHoldsAnotherVault,
    /// Any other failure; its message says what happened.
    Unclassified,
    /// The joining client rejected the invite after its signed expiry.
    InviteExpired,
    /// Another installation has already redeemed this one-time invite.
    InviteAlreadyUsed,
    /// The selected repository was not visible to this token.
    GitHubRepositoryNotFound,
    /// Google Drive rejected the stored sign-in: it expired or was revoked.
    GoogleDriveSignInExpired,
}

impl ProviderFailureCode {
    pub const GITHUB_REPOSITORY_NOT_FOUND: &'static str = "GITHUB_REPOSITORY_NOT_FOUND";

    /// Classify a caught failure by its message. Each refusal's message is
    /// its translation key, which every export rejects with unchanged.
    #[must_use]
    pub fn classify(message: &str) -> Self {
        if message == Self::GITHUB_REPOSITORY_NOT_FOUND {
            Self::GitHubRepositoryNotFound
        } else if message == keys::JoinKey::InviteExpired.as_str() {
            Self::InviteExpired
        } else if message == keys::JoinKey::InviteAlreadyUsed.as_str() {
            Self::InviteAlreadyUsed
        } else if message.contains(keys::AuthStorageKey::GithubTokenRejected.as_str()) {
            Self::GitHubTokenRejected
        } else if message.contains(keys::AuthStorageKey::GoogleDriveSignInExpired.as_str()) {
            Self::GoogleDriveSignInExpired
        } else if message.contains(keys::ErrorsKey::S3KeyAccessDenied.as_str()) {
            Self::S3KeyAccessDenied
        } else if message.contains(keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str()) {
            Self::VaultFolderHoldsAnotherVault
        } else {
            Self::Unclassified
        }
    }

    /// The message a failure shows: a refusal names what to fix, and any
    /// other failure says what its operation could not do.
    #[must_use]
    pub const fn translation_key(self, operation_failed: &str) -> &str {
        match self {
            Self::GitHubTokenRejected => keys::AuthStorageKey::GithubTokenRejected.as_str(),
            Self::GoogleDriveSignInExpired => {
                keys::AuthStorageKey::GoogleDriveSignInExpired.as_str()
            }
            Self::S3KeyAccessDenied => keys::ErrorsKey::S3KeyAccessDenied.as_str(),
            Self::VaultFolderHoldsAnotherVault => {
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str()
            }
            Self::InviteExpired => keys::JoinKey::InviteExpired.as_str(),
            Self::InviteAlreadyUsed => keys::JoinKey::InviteAlreadyUsed.as_str(),
            Self::GitHubRepositoryNotFound | Self::Unclassified => operation_failed,
        }
    }
}

/// One caught failure and the translation key of its operation's own
/// failure message.
#[derive(Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderFailureMessageRequest {
    pub message: String,
    pub operation_failed_key: String,
}

impl ProviderFailureMessageRequest {
    /// The key of the message this failure shows.
    #[must_use]
    pub fn translation_key(&self) -> &str {
        // Only the complete, stable rejection crosses the import boundary.
        // A parser message containing a key must never become display text.
        let message = self.message.as_str();
        if [
            keys::PasswordImportKey::PasswordRequired,
            keys::PasswordImportKey::InvalidPassword,
            keys::PasswordImportKey::ExportTooLarge,
            keys::PasswordImportKey::KdbxTooLarge,
            keys::PasswordImportKey::CostTooHigh,
            keys::PasswordImportKey::UnsupportedProtection,
            keys::PasswordImportKey::InvalidExport,
        ]
        .into_iter()
        .any(|key| key.as_str() == message)
            || [
                keys::JoinKey::InviteKeyringNotVisible,
                keys::JoinKey::InviteNotPublished,
                keys::JoinKey::InviteNotAccepted,
                keys::JoinKey::InstallationRemoved,
            ]
            .into_iter()
            .any(|key| key.as_str() == message)
            || keys::ErrorsKey::IdentityJoinPasskeyInUse.as_str() == message
        {
            return message;
        }
        ProviderFailureCode::classify(message).translation_key(&self.operation_failed_key)
    }
}

/// The category of one failed provider operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderFailureCause {
    /// The provider rejected the credentials (HTTP 401).
    Unauthorized,
    /// The provider refused the operation (HTTP 403).
    Forbidden,
    /// The provider has no such file or folder (HTTP 404).
    NotFound,
    /// The provider throttled requests (HTTP 429).
    RateLimited,
    /// The provider failed on its side (HTTP 5xx).
    ProviderError,
    /// The request never got an answer.
    Network,
    /// Another call held the vault engine.
    EngineBusy,
    /// A vault payload could not be decrypted.
    Decryption,
    /// The browser's local database failed.
    LocalDatabase,
    /// Nothing above matched.
    Other,
}

impl ProviderFailureCause {
    /// Classify a provider failure message without retaining it. A rejected
    /// GitHub token is unauthorized and a refused S3 key forbidden, whatever
    /// their status lines say.
    #[must_use]
    pub fn classify(message: &str) -> Self {
        match ProviderFailureCode::classify(message) {
            ProviderFailureCode::GitHubTokenRejected
            | ProviderFailureCode::GoogleDriveSignInExpired => Self::Unauthorized,
            ProviderFailureCode::GitHubRepositoryNotFound => Self::NotFound,
            ProviderFailureCode::S3KeyAccessDenied => Self::Forbidden,
            ProviderFailureCode::VaultFolderHoldsAnotherVault
            | ProviderFailureCode::InviteExpired
            | ProviderFailureCode::InviteAlreadyUsed => Self::Other,
            ProviderFailureCode::Unclassified => Self::classify_described(message),
        }
    }

    fn classify_described(message: &str) -> Self {
        let normalized = message.to_ascii_lowercase();
        match ReportedStatus::read(&normalized) {
            ReportedStatus::Reported(status) => Self::from(status),
            ReportedStatus::Unreported => Self::classify_layer(&normalized),
        }
    }

    /// A failure that reports no HTTP answer keeps the layer that failed.
    fn classify_layer(normalized: &str) -> Self {
        if normalized.contains("recursive use of an object") {
            Self::EngineBusy
        } else if normalized.contains("network request failed")
            || normalized.contains("error sending request")
            || normalized.contains("failed to fetch")
        {
            Self::Network
        } else if normalized.starts_with("decryption failed") {
            Self::Decryption
        } else if normalized.starts_with("indexeddb error") {
            Self::LocalDatabase
        } else {
            Self::Other
        }
    }

    /// The label hosts write into logs.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not-found",
            Self::RateLimited => "rate-limited",
            Self::ProviderError => "provider-error",
            Self::Network => "network",
            Self::EngineBusy => "engine-busy",
            Self::Decryption => "decryption",
            Self::LocalDatabase => "local-database",
            Self::Other => "other",
        }
    }
}

/// The one status table: what each HTTP answer a provider gave means.
impl From<StatusCode> for ProviderFailureCause {
    fn from(status: StatusCode) -> Self {
        match status.as_u16() {
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 => Self::NotFound,
            429 => Self::RateLimited,
            500..=599 => Self::ProviderError,
            _ => Self::Other,
        }
    }
}

/// Whether a failure message reports the HTTP status a provider answered.
enum ReportedStatus {
    Reported(StatusCode),
    Unreported,
}

impl ReportedStatus {
    /// The three-digit status after the first "status" in the message.
    fn read(normalized: &str) -> Self {
        let Some((_, after)) = normalized.split_once("status") else {
            return Self::Unreported;
        };
        let digits = after
            .trim_start_matches(|character: char| !character.is_ascii_digit())
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>();
        match (digits.len(), StatusCode::from_bytes(digits.as_bytes())) {
            (3, Ok(status)) => Self::Reported(status),
            _ => Self::Unreported,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_answers_are_classified_by_their_status() {
        for (message, cause) in [
            (
                "Drive error: Google Drive API responded with status 403 Forbidden{\"error\":{}}",
                ProviderFailureCause::Forbidden,
            ),
            (
                "Drive error: Google Drive namespace lookup failed with status 401 Unauthorized",
                ProviderFailureCause::Unauthorized,
            ),
            (
                "GitHub error: request failed with status 429",
                ProviderFailureCause::RateLimited,
            ),
            (
                "Drive error: Drive list events failed: status 503",
                ProviderFailureCause::ProviderError,
            ),
            (
                "Drive error: Drive lookup event failed: status 404",
                ProviderFailureCause::NotFound,
            ),
        ] {
            assert_eq!(ProviderFailureCause::classify(message), cause, "{message}");
        }
    }

    #[test]
    fn invite_join_refusals_show_their_own_message() {
        for key in [
            keys::JoinKey::InviteKeyringNotVisible,
            keys::JoinKey::InviteNotPublished,
            keys::JoinKey::InviteNotAccepted,
            keys::JoinKey::InstallationRemoved,
        ] {
            let refused = ProviderFailureMessageRequest {
                message: key.as_str().to_owned(),
                operation_failed_key: "operation.failed".to_owned(),
            };
            assert_eq!(refused.translation_key(), key.as_str());
            let embedded = ProviderFailureMessageRequest {
                message: format!("Drive error: {}", key.as_str()),
                operation_failed_key: "operation.failed".to_owned(),
            };
            assert_eq!(embedded.translation_key(), "operation.failed");
        }
    }

    #[test]
    fn terminal_invites_show_how_to_get_a_new_link() {
        for (key, expected) in [
            (
                keys::JoinKey::InviteExpired.as_str(),
                ProviderFailureCode::InviteExpired,
            ),
            (
                keys::JoinKey::InviteAlreadyUsed.as_str(),
                ProviderFailureCode::InviteAlreadyUsed,
            ),
        ] {
            let classified = ProviderFailureCode::classify(key);
            assert_eq!(classified, expected);
            assert_eq!(classified.translation_key("operation.failed"), key);
            assert_eq!(
                ProviderFailureCode::classify(&format!("Network error: {key}")),
                ProviderFailureCode::Unclassified
            );
        }
    }

    #[test]
    fn refusals_have_stable_codes_and_log_by_their_status() {
        for (refused, code, cause) in [
            (
                keys::ErrorsKey::S3KeyAccessDenied.as_str(),
                ProviderFailureCode::S3KeyAccessDenied,
                ProviderFailureCause::Forbidden,
            ),
            (
                keys::AuthStorageKey::GithubTokenRejected.as_str(),
                ProviderFailureCode::GitHubTokenRejected,
                ProviderFailureCause::Unauthorized,
            ),
            (
                keys::AuthStorageKey::GoogleDriveSignInExpired.as_str(),
                ProviderFailureCode::GoogleDriveSignInExpired,
                ProviderFailureCause::Unauthorized,
            ),
            (
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str(),
                ProviderFailureCode::VaultFolderHoldsAnotherVault,
                ProviderFailureCause::Other,
            ),
        ] {
            assert_eq!(ProviderFailureCode::classify(refused), code);
            assert_eq!(ProviderFailureCause::classify(refused), cause);
            // A message a host wrapped still names the refusal.
            assert_eq!(
                ProviderFailureCode::classify(&format!("Database error: {refused}")),
                code
            );
        }
        for other in ["S3 request failed with status 503", "GitHub error: 500", ""] {
            assert_eq!(
                ProviderFailureCode::classify(other),
                ProviderFailureCode::Unclassified,
                "{other}"
            );
        }
    }

    #[test]
    fn import_failures_only_accept_complete_safe_keys() {
        use crate::PasswordManagerImportError as Database;
        use crate::ProtonPassImportError as Proton;

        let operation_failed = keys::AuthStorageKey::SyncFailed.as_str();
        for (key, expected) in [
            (
                Database::PasswordRequired.translation_key(),
                keys::PasswordImportKey::PasswordRequired,
            ),
            (
                Database::UnlockFailed.translation_key(),
                keys::PasswordImportKey::InvalidPassword,
            ),
            (
                Database::TooLarge.translation_key(),
                keys::PasswordImportKey::KdbxTooLarge,
            ),
            (
                Database::CsvTooLarge.translation_key(),
                keys::PasswordImportKey::ExportTooLarge,
            ),
            (
                Database::CostTooHigh.translation_key(),
                keys::PasswordImportKey::CostTooHigh,
            ),
            (
                Database::Unsupported.translation_key(),
                keys::PasswordImportKey::UnsupportedProtection,
            ),
            (
                Database::Invalid.translation_key(),
                keys::PasswordImportKey::InvalidExport,
            ),
            (
                Proton::EncryptedExport.translation_key(),
                keys::PasswordImportKey::PasswordRequired,
            ),
            (
                Proton::InvalidPassword.translation_key(),
                keys::PasswordImportKey::InvalidPassword,
            ),
            (
                Proton::ExportTooLarge.translation_key(),
                keys::PasswordImportKey::ExportTooLarge,
            ),
            (
                Proton::UnsupportedEncryption.translation_key(),
                keys::PasswordImportKey::UnsupportedProtection,
            ),
            (
                Proton::InvalidExport("fixture".to_owned()).translation_key(),
                keys::PasswordImportKey::InvalidExport,
            ),
        ] {
            assert_eq!(key, expected);
            let mut request = ProviderFailureMessageRequest {
                message: key.as_str().to_owned(),
                operation_failed_key: operation_failed.to_owned(),
            };
            assert_eq!(request.translation_key(), key.as_str());
            request.message = format!("parser detail: {key}");
            assert_eq!(request.translation_key(), operation_failed);
        }
    }

    #[test]
    fn a_refusal_shows_what_to_fix_and_any_other_failure_its_operation() -> anyhow::Result<()> {
        let operation_failed = keys::ProviderSetupKey::S3ListFailed.as_str();
        for (message, shown) in [
            (
                keys::ErrorsKey::S3KeyAccessDenied.as_str(),
                keys::ErrorsKey::S3KeyAccessDenied.as_str(),
            ),
            (
                keys::AuthStorageKey::GithubTokenRejected.as_str(),
                keys::AuthStorageKey::GithubTokenRejected.as_str(),
            ),
            (
                keys::AuthStorageKey::GoogleDriveSignInExpired.as_str(),
                keys::AuthStorageKey::GoogleDriveSignInExpired.as_str(),
            ),
            (
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str(),
                keys::AuthStorageKey::VaultFolderHoldsAnotherVault.as_str(),
            ),
            ("S3 request failed with status 503", operation_failed),
            ("", operation_failed),
        ] {
            let request: ProviderFailureMessageRequest =
                serde_json::from_value(serde_json::json!({
                    "message": format!("Database error: {message}"),
                    "operationFailedKey": operation_failed,
                }))?;
            assert_eq!(request.translation_key(), shown, "{message}");
        }
        assert!(
            serde_json::from_value::<ProviderFailureMessageRequest>(serde_json::json!({
                "message": "",
                "operationFailedKey": operation_failed,
                "fallbackKey": operation_failed,
            }))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn one_status_table_classifies_answers_and_reported_statuses() -> anyhow::Result<()> {
        for (status, cause) in [
            (401, ProviderFailureCause::Unauthorized),
            (403, ProviderFailureCause::Forbidden),
            (404, ProviderFailureCause::NotFound),
            (429, ProviderFailureCause::RateLimited),
            (500, ProviderFailureCause::ProviderError),
            (599, ProviderFailureCause::ProviderError),
            (301, ProviderFailureCause::Other),
            (412, ProviderFailureCause::Other),
        ] {
            assert_eq!(
                ProviderFailureCause::from(StatusCode::from_u16(status)?),
                cause
            );
            assert_eq!(
                ProviderFailureCause::classify(&format!("GitHub error: status {status}")),
                cause
            );
        }
        // A message without a three-digit status keeps the layer that failed.
        for (message, cause) in [
            (
                "failed to fetch, status unknown",
                ProviderFailureCause::Network,
            ),
            ("status 4040 failed to fetch", ProviderFailureCause::Network),
            ("no status here", ProviderFailureCause::Other),
        ] {
            assert_eq!(ProviderFailureCause::classify(message), cause, "{message}");
        }
        Ok(())
    }

    #[test]
    fn other_failures_keep_only_their_layer() {
        for (message, cause) in [
            (
                "Network request failed: error sending request for url",
                ProviderFailureCause::Network,
            ),
            (
                "recursive use of an object detected which would lead to unsafe aliasing in rust",
                ProviderFailureCause::EngineBusy,
            ),
            (
                "Decryption failed: no matching keys",
                ProviderFailureCause::Decryption,
            ),
            (
                "IndexedDB error: quota exceeded",
                ProviderFailureCause::LocalDatabase,
            ),
            ("something unexpected", ProviderFailureCause::Other),
            // A status that is not three digits is no HTTP answer.
            ("status 40", ProviderFailureCause::Other),
        ] {
            assert_eq!(ProviderFailureCause::classify(message), cause, "{message}");
        }
        assert_eq!(ProviderFailureCause::RateLimited.label(), "rate-limited");
    }
}
