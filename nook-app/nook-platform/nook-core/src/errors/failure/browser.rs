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
    InviteLocalProvider,
    InviteKeysRequired,
    GoogleSignInRequired,
    SentinelActionUnavailable,
    VerificationInProgress,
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

impl From<BrowserFailure> for FailureMessage {
    fn from(failure: BrowserFailure) -> Self {
        Self::Own(match failure {
            BrowserFailure::InviteLocalProvider => {
                MessageKey::from(keys::IdentityControlKey::JoinLocalProvider)
            }
            BrowserFailure::InviteKeysRequired => MessageKey::from(keys::JoinKey::KeysRequired),
            BrowserFailure::GoogleSignInRequired => {
                MessageKey::from(keys::ProviderSetupKey::SignInWithGoogle)
            }
            BrowserFailure::SentinelActionUnavailable | BrowserFailure::VerificationInProgress => {
                return Self::Operation;
            }
            BrowserFailure::DuplicateProvider => {
                MessageKey::from(keys::AuthStorageKey::DuplicateSyncProvider)
            }
            BrowserFailure::LocalFolderUnsupported => {
                MessageKey::from(keys::ProviderSetupKey::LocalFolderUnsupportedBrowser)
            }
            BrowserFailure::LocalFolderAutomationUnavailable => {
                MessageKey::from(keys::ProviderSetupKey::LocalFolderAutomatedBrowserError)
            }
            BrowserFailure::LocalFolderUnavailable => {
                MessageKey::from(keys::ErrorsKey::LocalBackupFolderRequired)
            }
            BrowserFailure::ManagerUnavailable => {
                MessageKey::from(keys::ErrorsKey::EngineUnavailable)
            }
            BrowserFailure::GenerationChanged
            | BrowserFailure::GenerationUnavailable
            | BrowserFailure::DeletionActive => {
                MessageKey::from(keys::ErrorsKey::ValidationLocalDataChangedInAnotherTab)
            }
            BrowserFailure::TimedOut => MessageKey::from(keys::ToastsKey::ErrorTimeout),
            BrowserFailure::VaultSelectionFailed => {
                MessageKey::from(keys::ErrorsKey::VaultSelectionFailed)
            }
            BrowserFailure::ExtensionApprovalContextChanged => {
                MessageKey::from(keys::ExtensionKey::ConsentApprovalFailed)
            }
            BrowserFailure::ExtensionProvidersHandOverFailed => {
                MessageKey::from(keys::ExtensionKey::ProvidersHandoverFailed)
            }
            BrowserFailure::ExtensionPublicationFailed
            | BrowserFailure::LockUnavailable
            | BrowserFailure::LockFailed => MessageKey::from(keys::AuthStorageKey::SyncFailed),
            BrowserFailure::PeerTimeout
            | BrowserFailure::PeerFailed
            | BrowserFailure::BroadcastFailed
            | BrowserFailure::BrowserCleanupFailed
            | BrowserFailure::DatabaseCleanupFailed
            | BrowserFailure::LoggingCleanupFailed
            | BrowserFailure::ReloadFailed => MessageKey::from(keys::SettingsKey::DeleteLocalError),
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
}

impl From<SignInFailure> for FailureMessage {
    fn from(failure: SignInFailure) -> Self {
        Self::Own(match failure {
            SignInFailure::GoogleConfiguration => {
                MessageKey::from(keys::ProviderSetupKey::GoogleOauthUnconfigured)
            }
            SignInFailure::GoogleScript
            | SignInFailure::GoogleRequest
            | SignInFailure::GoogleResponse
            | SignInFailure::GoogleAccountLookup
            | SignInFailure::GoogleInvalidConfiguration
            | SignInFailure::GoogleCancelled
            | SignInFailure::GooglePopupBlocked
            | SignInFailure::RequestInProgress => {
                MessageKey::from(keys::ErrorsKey::GoogleSignInRequired)
            }
            SignInFailure::GoogleScopeDenied => {
                MessageKey::from(keys::ProviderSetupKey::GoogleScopeDenied)
            }
            SignInFailure::GoogleSharedSignInRequired => {
                MessageKey::from(keys::ProviderSetupKey::GoogleSharedSignInFirst)
            }
            SignInFailure::GoogleSharedCreation => {
                MessageKey::from(keys::ProviderSetupKey::GoogleSharedCreateFailed)
            }
            SignInFailure::GoogleVaultFolderAmbiguous => {
                MessageKey::from(keys::ErrorsKey::ValidationGoogleDriveVaultFolderAmbiguous)
            }
            SignInFailure::GoogleVaultListing => {
                MessageKey::from(keys::ProviderSetupKey::GoogleVaultsListFailed)
            }
            SignInFailure::SharedLinkRequired => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedLinkRequired)
            }
            SignInFailure::SharedLocationMissing => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedLocationMissing)
            }
            SignInFailure::SharedSignInRequired => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedSignInFirst)
            }
            SignInFailure::SharedCreation => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedCreateFailed)
            }
            SignInFailure::SharedIdentifierMissing => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedIdentifierMissing)
            }
            SignInFailure::SharedConnection => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSharedConnectFailed)
            }
            SignInFailure::TimedOut => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSignInTimeout)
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
            | SignInFailure::InvalidConfiguration => {
                MessageKey::from(keys::ProviderSetupKey::IcloudSignInFailed)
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

    #[test]
    fn invite_and_sign_in_actions_show_their_own_guidance() {
        let operation = MessageKey::from(keys::JoinKey::InviteNotAccepted);
        for (reason, message) in [
            (
                BrowserFailure::InviteLocalProvider,
                MessageKey::from(keys::IdentityControlKey::JoinLocalProvider),
            ),
            (
                BrowserFailure::InviteKeysRequired,
                MessageKey::from(keys::JoinKey::KeysRequired),
            ),
            (
                BrowserFailure::GoogleSignInRequired,
                MessageKey::from(keys::ProviderSetupKey::SignInWithGoogle),
            ),
            (BrowserFailure::SentinelActionUnavailable, operation.clone()),
            (BrowserFailure::VerificationInProgress, operation.clone()),
        ] {
            let report = NookFailure::Browser(reason).report(operation.clone());
            assert_eq!(report.message_key, message);
        }
    }

    #[test]
    fn every_browser_and_sign_in_failure_is_translated_in_both_catalogs() {
        use nook_i18n::{
            BundledLookupRequest, CatalogApplication, SupportedAppLocale, TranslationLookup,
        };

        let operation = MessageKey::from(keys::JoinKey::InviteNotAccepted);
        for failure in BrowserFailure::iter()
            .map(NookFailure::Browser)
            .chain(SignInFailure::iter().map(NookFailure::SignIn))
        {
            let report = failure.clone().report(operation.clone());
            assert_eq!(report.failure, failure);
            for locale in SupportedAppLocale::ALL {
                assert!(
                    matches!(
                        CatalogApplication::Full.lookup(BundledLookupRequest {
                            locale,
                            key: (&report.message_key).into(),
                        }),
                        TranslationLookup::Found(message) if !message.is_empty()
                    ),
                    "{locale:?}: {report:?}"
                );
            }
        }
    }
}
