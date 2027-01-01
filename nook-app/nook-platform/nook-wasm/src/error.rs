//! The one failure every export rejects with.
//!
//! A [`NookError`] keeps the typed source that raised it. The page never
//! reads its text: the export boundary projects it into a
//! [`nook_core::NookFailure`] (see `failure_projection`), and its display
//! text is only the devtools message. That text never names a token, an
//! email, a file id, a repository, a path, a URL, or a response body.

use nook_core::format_history::FormatHistoryError;
use nook_core::{
    AgeCryptoError, AppProtectionFailure, AuthenticatorEnrollmentError,
    AuthenticatorIssuerHostsError, DatabaseError, DeviceKeyProtectionError, EnginePrecondition,
    EnrollmentError, EventError, InviteGrant, InviteJoinStep, MultiDeviceError,
    PasskeyAuthenticatorError, PasswordError, PasswordManagerImportError, ProtonPassImportError,
    ProviderDraftGap, ProviderFailure, ProviderSyncOrigin, RecoveryPassphraseError, Refusal,
    S3Request, S3RequestFailure, SecretImportError, SecretPayloadError, SessionError, StorageMode,
    ValidationError, VaultCryptoError, VaultEpochError, VaultError, VaultFormatError,
    VaultSyncError, WebsiteHostError,
};

use crate::types::TypedBoundaryError;

#[derive(thiserror::Error, Debug)]
pub enum NookError {
    // A domain error from the vault engine, kept whole.
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error(transparent)]
    Event(#[from] EventError),
    #[error(transparent)]
    MultiDevice(#[from] MultiDeviceError),
    #[error(transparent)]
    VaultFormat(#[from] VaultFormatError),
    #[error(transparent)]
    VaultCrypto(#[from] VaultCryptoError),
    #[error(transparent)]
    VaultDatabase(#[from] DatabaseError),
    #[error(transparent)]
    SecretPayload(#[from] SecretPayloadError),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    VaultSync(#[from] VaultSyncError),
    #[error(transparent)]
    Password(#[from] PasswordError),
    #[error(transparent)]
    VaultEpoch(#[from] VaultEpochError),
    #[error("{0}")]
    DeviceKeyProtection(#[from] DeviceKeyProtectionError),
    #[error(transparent)]
    Enrollment(#[from] EnrollmentError),
    #[error(transparent)]
    Age(#[from] AgeCryptoError),
    #[error(transparent)]
    RecoveryPassphrase(#[from] RecoveryPassphraseError),
    #[error(transparent)]
    PasswordImport(#[from] PasswordManagerImportError),
    #[error("Database error: {0}")]
    SecretImport(#[source] SecretImportError),
    #[error(transparent)]
    ProtonPassImport(#[from] ProtonPassImportError),
    #[error(transparent)]
    PasskeyAuthenticator(#[from] PasskeyAuthenticatorError),
    #[error("Invalid requesting login origin: {0}")]
    LoginFillOrigin(#[from] WebsiteHostError),
    #[error(transparent)]
    AuthenticatorIssuerHosts(#[from] AuthenticatorIssuerHostsError),
    #[error(transparent)]
    AuthenticatorEnrollment(#[from] AuthenticatorEnrollmentError),
    #[error(transparent)]
    KeyringLabel(#[from] nook_auth2::PublicKeyringLabelError),
    #[error(transparent)]
    SecretHistory(#[from] nook_core::SecretHistoryError),
    #[error(transparent)]
    PasskeyDetail(#[from] nook_core::PasskeyDetailReadError),
    #[error(transparent)]
    KeyringAppInventory(#[from] nook_core::KeyringAppInventoryError),
    #[error(transparent)]
    CompanionPairing(#[from] nook_companion_core::CompanionPairingError),
    #[error(transparent)]
    VaultHost(#[from] nook_companion_core::VaultHostPolicyError),
    #[error(transparent)]
    LoginObservation(#[from] nook_companion_core::LoginObservationError),
    #[error(transparent)]
    ImportedExtensionEventLog(#[from] nook_companion_core::ImportedExtensionEventLogError),
    #[error(transparent)]
    ExtensionEventLogResponse(#[from] nook_companion_core::ExtensionVaultEventLogResponseError),
    #[error(transparent)]
    SentinelDeliveryNotPending(#[from] nook_core::SentinelDeliveryNotPending),
    #[error(transparent)]
    ProviderDraftMismatch(#[from] nook_core::ProviderDraftMismatch),
    #[error(transparent)]
    FormatHistory(#[from] FormatHistoryError),

    #[error("JSON serialization failed")]
    Json(#[from] serde_json::Error),

    // A typed failure this crate raises itself.
    #[error("App protection failed: {0:?}")]
    AppProtection(AppProtectionFailure),
    /// One provider request failed: which request, and its status or the
    /// lack of an answer.
    #[error("Provider request {:?} failed: {:?}", .0.request, .0.cause)]
    Provider(ProviderFailure),
    #[error("Refused: {0:?}")]
    Refusal(Refusal),
    #[error("Browser operation failed: {0:?}")]
    Browser(nook_core::BrowserFailure),
    #[error("Engine precondition failed: {0:?}")]
    Precondition(EnginePrecondition),
    #[error("Provider draft incomplete: {0:?}")]
    Draft(ProviderDraftGap),
    /// One S3 request failed with the protocol's typed failure.
    #[error("S3 request {request:?} failed: {failure}")]
    S3Request {
        request: S3Request,
        failure: S3RequestFailure,
    },
    /// One S3 request could not be signed, so it was never sent.
    #[error("S3 request {0:?} could not be signed: {1}")]
    S3Signing(S3Request, nook_core::S3SigningError),
    /// A publisher advanced beyond the graph this operation admitted.
    #[error("Cloud inventory changed during publication.")]
    CloudInventoryConflict,
    #[error(transparent)]
    TypedBoundary(#[from] TypedBoundaryError),
    #[error(transparent)]
    ClientRunMode(#[from] nook_core::UnknownClientRunMode),
    #[error(transparent)]
    VaultConnectIntent(#[from] nook_core::UnknownVaultConnectIntent),
    #[error(transparent)]
    ExtensionSession(#[from] nook_companion_core::ExtensionSessionOperationError),
    #[error("Keyring label cannot be empty.")]
    EmptyLocalKeyringLabel,
    #[error("Sync timestamp must be a non-negative safe integer.")]
    InvalidSyncTimestamp,
    /// A log level string that names none of the five levels.
    #[error("Unknown log level.")]
    UnknownLogLevel,
    /// A step of an invite join failed.
    #[error("Invite join failed at {:?}: {}", .0.step, .0.source)]
    InviteJoin(Box<InviteJoinError>),
    /// Synchronizing one provider failed.
    #[error("Provider synchronization failed: {}", .0.source)]
    ProviderSync(Box<ProviderSyncError>),

    // Leaf text kept for the devtools message only. Each projects to one
    // fixed category; typing the raising sites is remaining work.
    /// A browser database (`IndexedDB`) request failed.
    #[error("IndexedDB error: {0}")]
    IndexedDb(String),
    /// An engine state invariant did not hold.
    #[error("Database error: {0}")]
    Database(String),
    /// A serde encoding or decoding failed.
    #[error("Serialization error: {0}")]
    Serialization(String),
}

/// A failed invite join: the grant the page chose, the step that failed,
/// whether this device's previous provider was restored, and the step's own
/// failure. A failed restore never replaces the step's failure.
#[derive(Debug)]
pub struct InviteJoinError {
    pub grant: InviteGrant,
    pub step: InviteJoinStep,
    pub switch_back: SwitchBack,
    pub source: NookError,
}

/// Whether the provider this device used before a join was restored.
#[derive(Debug)]
pub enum SwitchBack {
    /// The join did not switch providers.
    NotRequired,
    Restored,
    /// Restoring failed too; the join's own failure stays the source.
    Failed(NookError),
}

/// A failed synchronization of one provider: which provider, what started
/// it, and the failure.
#[derive(Debug)]
pub struct ProviderSyncError {
    pub provider: StorageMode,
    pub origin: ProviderSyncOrigin,
    pub source: NookError,
}

impl NookError {
    /// An engine state invariant that did not hold, with its devtools text.
    pub(crate) fn invariant(text: &str) -> Self {
        Self::Database(text.to_owned())
    }
}

impl From<ProviderFailure> for NookError {
    fn from(failure: ProviderFailure) -> Self {
        Self::Provider(failure)
    }
}

impl NookError {
    /// A competing manifest writer requires one complete, reauthorized refresh.
    pub(crate) fn is_publication_conflict(&self) -> bool {
        use nook_core::{GitHubRequest, ProviderFailureCause, ProviderRequest};
        match self {
            Self::CloudInventoryConflict
            | Self::S3Request {
                failure: S3RequestFailure::ManifestConflict,
                ..
            } => true,
            Self::Provider(ProviderFailure {
                request:
                    ProviderRequest::GitHub(GitHubRequest::FileWrite | GitHubRequest::CommitCreate),
                cause: ProviderFailureCause::Answered(answer),
            }) => {
                *answer == nook_core::ProviderAnswer::from(reqwest::StatusCode::CONFLICT)
                    || *answer
                        == nook_core::ProviderAnswer::from(
                            reqwest::StatusCode::UNPROCESSABLE_ENTITY,
                        )
            }
            _ => false,
        }
    }
}

// Test fixtures also construct the raw tsify and serde representations to
// verify that malformed wire data reaches the typed boundary.
#[cfg(test)]
impl From<tsify::Error> for NookError {
    fn from(_: tsify::Error) -> Self {
        Self::TypedBoundary(TypedBoundaryError::Input)
    }
}
#[cfg(test)]
impl From<serde_wasm_bindgen::Error> for NookError {
    fn from(_: serde_wasm_bindgen::Error) -> Self {
        Self::TypedBoundary(TypedBoundaryError::Input)
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceKeyProtectionError, NookError};
    use anyhow::Context;
    use nook_auth2::{
        DeviceKeyDecryptionError, DevicePassphraseDisplay, RecoveryPassphraseErrorKind,
    };
    use nook_companion_core::DevicePassphraseSetupResponse;
    use nook_core::{CryptoFailure, DeviceKeyProtectionErrorKind, NookFailure};
    use std::error::Error;

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn malformed_setup_words_preserve_the_cause_without_exposing_the_input() -> anyhow::Result<()> {
        let response: DevicePassphraseSetupResponse =
            serde_json::from_str(r#"{"ok":true,"words":"private9input"}"#)?;
        let Err(invalid) = DevicePassphraseDisplay::try_from(response) else {
            anyhow::bail!("malformed setup words were accepted");
        };
        assert!(
            invalid
                .source()
                .context("missing companion cause")?
                .is::<DeviceKeyProtectionError>()
        );
        let error = NookError::from(invalid);
        let protection = error.source().context("missing device protection cause")?;
        assert!(protection.is::<DeviceKeyProtectionError>());
        let decryption = protection.source().context("missing decryption cause")?;
        assert!(matches!(
            decryption.downcast_ref::<DeviceKeyDecryptionError>(),
            Some(DeviceKeyDecryptionError::Words(
                RecoveryPassphraseErrorKind::UnknownWords
            ))
        ));
        assert!(!format!("{error:?}").contains("private9input"));
        assert!(
            error
                .to_string()
                .eq("Device-key authorization did not decrypt the device identity."),
            "unexpected device protection diagnostic"
        );
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Crypto(CryptoFailure::DeviceKeyProtection(
                DeviceKeyProtectionErrorKind::Decrypt
            ))
        );
        Ok(())
    }
}
