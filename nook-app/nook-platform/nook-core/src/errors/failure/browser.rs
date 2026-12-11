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

impl BrowserFailure {
    pub(super) fn message(self) -> FailureMessage {
        FailureMessage::Own(match self {
            Self::InviteLocalProvider => {
                MessageKey::of(keys::IdentityControlKey::JoinLocalProvider)
            }
            Self::InviteKeysRequired => MessageKey::of(keys::JoinKey::KeysRequired),
            Self::GoogleSignInRequired => MessageKey::of(keys::ProviderSetupKey::SignInWithGoogle),
            Self::SentinelActionUnavailable | Self::VerificationInProgress => {
                return FailureMessage::Operation;
            }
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

    #[test]
    fn invite_and_sign_in_actions_show_their_own_guidance() {
        let operation = MessageKey::of(keys::JoinKey::InviteNotAccepted);
        for (reason, message) in [
            (
                BrowserFailure::InviteLocalProvider,
                MessageKey::of(keys::IdentityControlKey::JoinLocalProvider),
            ),
            (
                BrowserFailure::InviteKeysRequired,
                MessageKey::of(keys::JoinKey::KeysRequired),
            ),
            (
                BrowserFailure::GoogleSignInRequired,
                MessageKey::of(keys::ProviderSetupKey::SignInWithGoogle),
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

        let operation = MessageKey::of(keys::JoinKey::InviteNotAccepted);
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
                            key: report.message_key.as_str(),
                        }),
                        TranslationLookup::Found(message) if !message.is_empty()
                    ),
                    "{locale:?}: {report:?}"
                );
            }
        }
    }
}
