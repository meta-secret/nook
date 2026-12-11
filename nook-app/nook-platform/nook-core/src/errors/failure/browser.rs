//! Failures of steps the browser host runs itself: storage coordination,
//! provider sign-in, and values thrown by code the app does not own.

use nook_i18n::keys;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::report::{FailureMessage, MessageKey};

/// A browser-side step the app runs itself failed.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum BrowserFailure {
    DeletionActive,
    GenerationChanged,
    GenerationUnavailable,
    LockUnavailable,
    LockFailed,
    LocalFolderUnavailable,
    ManagerUnavailable,
    TimedOut,
    VaultSelectionFailed,
    DuplicateProvider,
    LocalFolderUnsupported,
    LocalFolderAutomationUnavailable,
    PeerTimeout,
    PeerFailed,
    BroadcastFailed,
    BrowserCleanupFailed,
    DatabaseCleanupFailed,
    LoggingCleanupFailed,
    ReloadFailed,
    ExtensionPublicationFailed,
    ExtensionApprovalContextChanged,
    ExtensionProvidersHandOverFailed,
}

impl BrowserFailure {
    pub(super) fn message(self) -> FailureMessage {
        FailureMessage::Own(match self {
            Self::DuplicateProvider => MessageKey::of(keys::AuthStorageKey::DuplicateSyncProvider),
            Self::LocalFolderUnsupported => {
                MessageKey::of(keys::ProviderSetupKey::LocalFolderUnsupportedBrowser)
            }
            Self::LocalFolderAutomationUnavailable => {
                MessageKey::of(keys::ProviderSetupKey::LocalFolderAutomatedBrowserError)
            }
            Self::LocalFolderUnavailable => {
                MessageKey::of(keys::ErrorsKey::LocalBackupFolderRequired)
            }
            Self::ManagerUnavailable => MessageKey::of(keys::ErrorsKey::EngineUnavailable),
            Self::GenerationChanged | Self::GenerationUnavailable | Self::DeletionActive => {
                MessageKey::of(keys::ErrorsKey::ValidationLocalDataChangedInAnotherTab)
            }
            Self::TimedOut => MessageKey::of(keys::ToastsKey::ErrorTimeout),
            Self::VaultSelectionFailed => MessageKey::of(keys::ErrorsKey::VaultSelectionFailed),
            Self::ExtensionApprovalContextChanged => {
                MessageKey::of(keys::ExtensionKey::ConsentApprovalFailed)
            }
            Self::ExtensionProvidersHandOverFailed => {
                MessageKey::of(keys::ExtensionKey::ProvidersHandoverFailed)
            }
            Self::ExtensionPublicationFailed | Self::LockUnavailable | Self::LockFailed => {
                MessageKey::of(keys::AuthStorageKey::SyncFailed)
            }
            Self::PeerTimeout
            | Self::PeerFailed
            | Self::BroadcastFailed
            | Self::BrowserCleanupFailed
            | Self::DatabaseCleanupFailed
            | Self::LoggingCleanupFailed
            | Self::ReloadFailed => MessageKey::of(keys::SettingsKey::DeleteLocalError),
        })
    }
}

/// A provider sign-in did not complete.
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum SignInFailure {
    GoogleConfiguration,
    GoogleScript,
    GoogleRequest,
    GoogleResponse,
    GoogleAccountLookup,
    GoogleInvalidConfiguration,
    GoogleCancelled,
    GoogleScopeDenied,
    GooglePopupBlocked,
    RequestInProgress,
    CloudKitScript,
    CloudKitUnavailable,
    CloudKitAuthentication,
    ControlUnavailable,
    TokenUnavailable,
    TimedOut,
    Cancelled,
    PopupBlocked,
    CleanupFailed,
    BrowserStorage,
    InvalidChallenge,
    InvalidConfiguration,
    GoogleSharedSignInRequired,
    GoogleSharedCreation,
    GoogleVaultFolderAmbiguous,
    GoogleVaultListing,
    SharedLinkRequired,
    SharedLocationMissing,
    SharedSignInRequired,
    SharedCreation,
    SharedIdentifierMissing,
    SharedConnection,
    ProviderPersistence,
}

impl SignInFailure {
    pub(super) fn message(self) -> FailureMessage {
        FailureMessage::Own(match self {
            Self::GoogleConfiguration => {
                MessageKey::of(keys::ProviderSetupKey::GoogleOauthUnconfigured)
            }
            Self::GoogleScript
            | Self::GoogleRequest
            | Self::GoogleResponse
            | Self::GoogleAccountLookup
            | Self::GoogleInvalidConfiguration
            | Self::GoogleCancelled
            | Self::GooglePopupBlocked
            | Self::RequestInProgress => MessageKey::of(keys::ErrorsKey::GoogleSignInRequired),
            Self::GoogleScopeDenied => MessageKey::of(keys::ProviderSetupKey::GoogleScopeDenied),
            Self::GoogleSharedSignInRequired => {
                MessageKey::of(keys::ProviderSetupKey::GoogleSharedSignInFirst)
            }
            Self::GoogleSharedCreation => {
                MessageKey::of(keys::ProviderSetupKey::GoogleSharedCreateFailed)
            }
            Self::GoogleVaultFolderAmbiguous => {
                MessageKey::of(keys::ErrorsKey::ValidationGoogleDriveVaultFolderAmbiguous)
            }
            Self::GoogleVaultListing => {
                MessageKey::of(keys::ProviderSetupKey::GoogleVaultsListFailed)
            }
            Self::SharedLinkRequired => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedLinkRequired)
            }
            Self::SharedLocationMissing => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedLocationMissing)
            }
            Self::SharedSignInRequired => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedSignInFirst)
            }
            Self::SharedCreation => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedCreateFailed)
            }
            Self::SharedIdentifierMissing => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedIdentifierMissing)
            }
            Self::SharedConnection => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedConnectFailed)
            }
            Self::TimedOut => MessageKey::of(keys::ProviderSetupKey::IcloudSignInTimeout),
            Self::CloudKitScript
            | Self::CloudKitUnavailable
            | Self::CloudKitAuthentication
            | Self::ControlUnavailable
            | Self::TokenUnavailable
            | Self::Cancelled
            | Self::PopupBlocked
            | Self::CleanupFailed
            | Self::BrowserStorage
            | Self::InvalidChallenge
            | Self::InvalidConfiguration
            | Self::ProviderPersistence => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSignInFailed)
            }
        })
    }
}

/// Something the app does not own threw: only its class is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForeignThrow {
    pub class: ForeignErrorClass,
}

/// The JavaScript class of a value the app did not throw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum ForeignErrorClass {
    Error,
    TypeError,
    RangeError,
    ReferenceError,
    SyntaxError,
    EvalError,
    UriError,
    AggregateError,
    DomException,
    /// A thrown value that is no `Error` at all.
    NonError,
}

#[cfg(test)]
mod tests {
    use nook_i18n::keys;
    use strum::IntoEnumIterator;

    use super::*;
    use crate::NookFailure;

    /// The message each browser step shows: one arm per variant, so a new
    /// variant does not compile until its message is stated here.
    fn browser_message(failure: BrowserFailure) -> MessageKey {
        match failure {
            BrowserFailure::DeletionActive
            | BrowserFailure::GenerationChanged
            | BrowserFailure::GenerationUnavailable => {
                MessageKey::of(keys::ErrorsKey::ValidationLocalDataChangedInAnotherTab)
            }
            BrowserFailure::LockUnavailable
            | BrowserFailure::LockFailed
            | BrowserFailure::ExtensionPublicationFailed => {
                MessageKey::of(keys::AuthStorageKey::SyncFailed)
            }
            BrowserFailure::LocalFolderUnavailable => {
                MessageKey::of(keys::ErrorsKey::LocalBackupFolderRequired)
            }
            BrowserFailure::ManagerUnavailable => {
                MessageKey::of(keys::ErrorsKey::EngineUnavailable)
            }
            BrowserFailure::TimedOut => MessageKey::of(keys::ToastsKey::ErrorTimeout),
            BrowserFailure::VaultSelectionFailed => {
                MessageKey::of(keys::ErrorsKey::VaultSelectionFailed)
            }
            BrowserFailure::DuplicateProvider => {
                MessageKey::of(keys::AuthStorageKey::DuplicateSyncProvider)
            }
            BrowserFailure::LocalFolderUnsupported => {
                MessageKey::of(keys::ProviderSetupKey::LocalFolderUnsupportedBrowser)
            }
            BrowserFailure::LocalFolderAutomationUnavailable => {
                MessageKey::of(keys::ProviderSetupKey::LocalFolderAutomatedBrowserError)
            }
            BrowserFailure::PeerTimeout
            | BrowserFailure::PeerFailed
            | BrowserFailure::BroadcastFailed
            | BrowserFailure::BrowserCleanupFailed
            | BrowserFailure::DatabaseCleanupFailed
            | BrowserFailure::LoggingCleanupFailed
            | BrowserFailure::ReloadFailed => MessageKey::of(keys::SettingsKey::DeleteLocalError),
            BrowserFailure::ExtensionApprovalContextChanged => {
                MessageKey::of(keys::ExtensionKey::ConsentApprovalFailed)
            }
            BrowserFailure::ExtensionProvidersHandOverFailed => {
                MessageKey::of(keys::ExtensionKey::ProvidersHandoverFailed)
            }
        }
    }

    /// The message each sign-in failure shows, one arm per variant.
    fn sign_in_message(failure: SignInFailure) -> MessageKey {
        match failure {
            SignInFailure::GoogleConfiguration => {
                MessageKey::of(keys::ProviderSetupKey::GoogleOauthUnconfigured)
            }
            SignInFailure::GoogleScript
            | SignInFailure::GoogleRequest
            | SignInFailure::GoogleResponse
            | SignInFailure::GoogleAccountLookup
            | SignInFailure::GoogleInvalidConfiguration
            | SignInFailure::GoogleCancelled
            | SignInFailure::GooglePopupBlocked
            | SignInFailure::RequestInProgress => {
                MessageKey::of(keys::ErrorsKey::GoogleSignInRequired)
            }
            SignInFailure::GoogleScopeDenied => {
                MessageKey::of(keys::ProviderSetupKey::GoogleScopeDenied)
            }
            SignInFailure::CloudKitScript
            | SignInFailure::CloudKitUnavailable
            | SignInFailure::CloudKitAuthentication
            | SignInFailure::ControlUnavailable
            | SignInFailure::TokenUnavailable
            | SignInFailure::Cancelled
            | SignInFailure::PopupBlocked
            | SignInFailure::CleanupFailed
            | SignInFailure::BrowserStorage
            | SignInFailure::InvalidChallenge
            | SignInFailure::InvalidConfiguration
            | SignInFailure::ProviderPersistence => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSignInFailed)
            }
            SignInFailure::TimedOut => MessageKey::of(keys::ProviderSetupKey::IcloudSignInTimeout),
            SignInFailure::GoogleSharedSignInRequired => {
                MessageKey::of(keys::ProviderSetupKey::GoogleSharedSignInFirst)
            }
            SignInFailure::GoogleSharedCreation => {
                MessageKey::of(keys::ProviderSetupKey::GoogleSharedCreateFailed)
            }
            SignInFailure::GoogleVaultFolderAmbiguous => {
                MessageKey::of(keys::ErrorsKey::ValidationGoogleDriveVaultFolderAmbiguous)
            }
            SignInFailure::GoogleVaultListing => {
                MessageKey::of(keys::ProviderSetupKey::GoogleVaultsListFailed)
            }
            SignInFailure::SharedLinkRequired => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedLinkRequired)
            }
            SignInFailure::SharedLocationMissing => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedLocationMissing)
            }
            SignInFailure::SharedSignInRequired => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedSignInFirst)
            }
            SignInFailure::SharedCreation => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedCreateFailed)
            }
            SignInFailure::SharedIdentifierMissing => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedIdentifierMissing)
            }
            SignInFailure::SharedConnection => {
                MessageKey::of(keys::ProviderSetupKey::IcloudSharedConnectFailed)
            }
        }
    }

    #[test]
    fn every_browser_step_shows_its_own_message() {
        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
        for failure in BrowserFailure::iter() {
            let report = NookFailure::Browser(failure).report(operation.clone());
            assert_eq!(report.message_key, browser_message(failure), "{failure:?}");
            assert_eq!(report.failure, NookFailure::Browser(failure));
        }
    }

    #[test]
    fn every_sign_in_failure_shows_its_own_message() {
        let operation = MessageKey::of(keys::AuthStorageKey::SyncFailed);
        for failure in SignInFailure::iter() {
            let report = NookFailure::SignIn(failure).report(operation.clone());
            assert_eq!(report.message_key, sign_in_message(failure), "{failure:?}");
            assert_eq!(report.failure, NookFailure::SignIn(failure));
        }
    }
}
