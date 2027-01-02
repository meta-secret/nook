//! The one failure every export rejects with.
//!
//! A [`NookError`] keeps the typed source that raised it. The page never
//! reads its text: the export boundary projects it into a
//! [`nook_core::NookFailure`] (see `failure_projection`), and its display
//! text is only the devtools message. That text never names a token, an
//! email, a file id, a repository, a path, a URL, or a response body.

use std::fmt;
use std::num::TryFromIntError;
use std::str::{FromStr, Utf8Error};

use nook_companion_core::DevicePassphraseDisplayError;
pub use nook_core::JsonInputError;
use nook_core::format_history::FormatHistoryError;
use nook_core::{
    AgeCryptoError, AppProtectionFailure, AuthenticatorEnrollmentError,
    AuthenticatorIssuerHostsError, DatabaseError, DeviceKeyProtectionError, EnginePrecondition,
    EnrollmentError, EventError, InviteGrant, InviteJoinStep, MultiDeviceError,
    PasskeyAuthenticatorError, PasswordError, PasswordManagerImportFailure, ProtonPassImportError,
    ProviderDraftGap, ProviderFailure, ProviderSyncOrigin, RecoveryPassphraseError, Refusal,
    S3Request, S3RequestFailure, SecretImportError, SecretPayloadError, SessionError, StorageMode,
    ValidationError, VaultCryptoError, VaultEpochError, VaultError, VaultFormatError,
    VaultSyncError, WebsiteHostError,
};

use crate::logger::LogStoreError;
use crate::manager::ManagerError;
use crate::passkey_browser::PasskeyBrowserError;
use crate::storage::StorageError;
use crate::storage::keyring::KeyringOperationError;
use crate::storage::provider_request::ProviderOperationError;
use crate::types::{StoreIdPresenceError, TypedBoundaryError};
use nook_i18n::keys;
use reqwest::StatusCode;
use tracing::Level;
use tracing_subscriber::reload;

#[derive(thiserror::Error, Debug)]
pub enum NookError {
    // A domain error from the vault engine, kept whole.
    #[error("{0}")]
    Vault(#[from] VaultError),
    #[error("{0}")]
    Validation(#[from] ValidationError),
    #[error("{0}")]
    Event(#[from] EventError),
    #[error("{0}")]
    MultiDevice(#[from] MultiDeviceError),
    #[error("{0}")]
    VaultFormat(#[from] VaultFormatError),
    #[error("{0}")]
    VaultCrypto(#[from] VaultCryptoError),
    #[error("{0}")]
    VaultDatabase(#[from] DatabaseError),
    #[error("{0}")]
    SecretPayload(#[from] SecretPayloadError),
    #[error("{0}")]
    Session(#[from] SessionError),
    #[error("{0}")]
    VaultSync(#[from] VaultSyncError),
    #[error("{0}")]
    Password(#[from] PasswordError),
    #[error("{0}")]
    VaultEpoch(#[from] VaultEpochError),
    #[error("{0}")]
    DeviceKeyProtection(#[from] DeviceKeyProtectionError),
    #[error("{0}")]
    Enrollment(#[from] EnrollmentError),
    #[error("{0}")]
    Age(#[from] AgeCryptoError),
    #[error("{0}")]
    RecoveryPassphrase(#[from] RecoveryPassphraseError),
    #[error("{0}")]
    PasswordImport(#[from] PasswordManagerImportFailure),
    #[error("{}", Diagnostic::Import(.0))]
    SecretImport(#[from] SecretImportError),
    #[error("{}", Diagnostic::Passphrase(.0))]
    PassphraseDisplay(#[from] DevicePassphraseDisplayError),
    #[error("{}", Diagnostic::Store(.0))]
    StoreId(#[from] StoreIdPresenceError),
    #[error("{0}")]
    DriveInvite(#[from] nook_core::DriveInviteError),
    #[error("{0}")]
    ProviderCredentialAdmission(#[from] nook_core::ProviderCredentialAdmissionError),
    #[error("{0}")]
    ProviderValidation(#[from] nook_core::ProviderValidationError),
    #[error("{0}")]
    RejectedVaultSync(#[source] VaultSyncError),
    #[error("{0}")]
    ProtonPassImport(#[from] ProtonPassImportError),
    #[error("{0}")]
    PasskeyAuthenticator(#[from] PasskeyAuthenticatorError),
    #[error("Invalid requesting login origin: {0}")]
    LoginFillOrigin(#[from] WebsiteHostError),
    #[error("{0}")]
    AuthenticatorIssuerHosts(#[from] AuthenticatorIssuerHostsError),
    #[error("{0}")]
    AuthenticatorEnrollment(#[from] AuthenticatorEnrollmentError),
    #[error("{0}")]
    KeyringLabel(#[from] nook_auth2::PublicKeyringLabelError),
    #[error("{0}")]
    SecretHistory(#[from] nook_core::SecretHistoryError),
    #[error("{0}")]
    PasskeyDetail(#[from] nook_core::PasskeyDetailReadError),
    #[error("{0}")]
    KeyringAppInventory(#[from] nook_core::KeyringAppInventoryError),
    #[error("{0}")]
    CompanionPairing(#[from] nook_companion_core::CompanionPairingError),
    #[error("{0}")]
    VaultHost(#[from] nook_companion_core::VaultHostPolicyError),
    #[error("{0}")]
    LoginObservation(#[from] nook_companion_core::LoginObservationError),
    #[error("{0}")]
    ImportedExtensionEventLog(#[from] nook_companion_core::ImportedExtensionEventLogError),
    #[error("{0}")]
    ExtensionEventLogResponse(#[from] nook_companion_core::ExtensionVaultEventLogResponseError),
    #[error("{0}")]
    SentinelDeliveryNotPending(#[from] nook_core::SentinelDeliveryNotPending),
    #[error("{0}")]
    ProviderDraftMismatch(#[from] nook_core::ProviderDraftMismatch),
    #[error("{0}")]
    FormatHistory(#[from] FormatHistoryError),

    #[error("{0}")]
    Storage(#[from] StorageError),
    #[error("{0}")]
    Manager(#[from] ManagerError),
    #[error("{0}")]
    ProviderOperation(#[from] ProviderOperationError),
    #[error("{0}")]
    KeyringOperation(#[from] KeyringOperationError),
    #[error("IndexedDB error: {0}")]
    LogStore(#[from] LogStoreError),
    #[error("Database error: Failed to update log filter.")]
    LogFilter(#[from] reload::Error),

    // Input can contain credentials, including in serde's rejected-value text.
    #[error("JSON serialization failed")]
    Json(#[source] JsonInputError),
    #[error("Serialization error: {0}")]
    JsonEncoding(#[source] serde_json::Error),
    #[error("Serialization error: Event bytes not UTF-8: {0}")]
    EventUtf8(#[from] Utf8Error),
    #[error("Database error: {0}")]
    SessionAppId(#[source] ValidationError),
    #[error("Database error: {0}")]
    SecretGroups(#[source] AuthenticatorIssuerHostsError),
    #[error("Database error: Passkey skip count out of range.")]
    PasskeyCount(#[source] TryFromIntError),
    #[error(
        "Database error: Sentinel unlock contribution count exceeds the JavaScript bridge limit."
    )]
    SentinelCount(#[source] TryFromIntError),
    #[error("Typed WASM output could not be encoded.")]
    InventoryCount(#[source] TryFromIntError),
    #[error("Invalid typed WASM input.")]
    ProviderStatus(#[source] <StatusCode as TryFrom<u16>>::Error),
    #[error("Database error: Unknown iCloud share role.")]
    ICloudShareRole(#[source] strum::ParseError),
    #[error("{}", keys::ErrorsKey::ValidationAuthenticatorBackupCodesInvalid)]
    BackupCodeMode(#[source] nook_auth2::AuthenticatorDomainError),
    #[error("Database error: {0}")]
    PasskeyBrowser(#[from] PasskeyBrowserError),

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
        #[source]
        failure: S3RequestFailure,
    },
    /// One S3 request could not be signed, so it was never sent.
    #[error("S3 request {request:?} could not be signed: {reason}")]
    S3Signing {
        request: S3Request,
        #[source]
        reason: nook_core::S3SigningFailure,
    },
    /// A publisher advanced beyond the graph this operation admitted.
    #[error("Cloud inventory changed during publication.")]
    CloudInventoryConflict,
    #[error("{0}")]
    TypedBoundary(#[from] TypedBoundaryError),
    #[error("{0}")]
    ClientRunMode(#[from] nook_core::UnknownClientRunMode),
    #[error("{0}")]
    VaultConnectIntent(#[from] nook_core::UnknownVaultConnectIntent),
    #[error("{0}")]
    ExtensionSession(#[from] nook_companion_core::ExtensionSessionOperationError),
    #[error("Keyring label cannot be empty.")]
    EmptyLocalKeyringLabel,
    #[error("Sync timestamp must be a non-negative safe integer.")]
    InvalidSyncTimestamp,
    /// A log level string that names none of the five levels.
    #[error("Unknown log level.")]
    UnknownLogLevel(#[source] <Level as FromStr>::Err),
    /// A step of an invite join failed.
    #[error("{0}")]
    InviteJoin(#[source] Box<InviteJoinError>),
    /// Synchronizing one provider failed.
    #[error("{0}")]
    ProviderSync(#[source] Box<ProviderSyncError>),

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
#[derive(Debug, thiserror::Error)]
#[error("Invite join failed at {step:?}: {source}")]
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
#[derive(Debug, thiserror::Error)]
#[error("Provider synchronization failed: {source}")]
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

impl From<serde_json::Error> for NookError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.into())
    }
}

impl From<Box<nook_core::RejectedVaultSync>> for NookError {
    fn from(rejection: Box<nook_core::RejectedVaultSync>) -> Self {
        // The rejected pair returns ownership of both snapshots to the
        // caller. Only its typed cause belongs in a diagnostic chain.
        Self::RejectedVaultSync(rejection.cause)
    }
}

/// Keep the established diagnostic while preserving each intervening error.
enum Diagnostic<'a> {
    Store(&'a StoreIdPresenceError),
    Import(&'a SecretImportError),
    Passphrase(&'a DevicePassphraseDisplayError),
}

impl fmt::Display for Diagnostic<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(StoreIdPresenceError::Absent) => {
                formatter.write_str("Engine precondition failed: VaultStoreUninitialized")
            }
            Self::Store(error @ StoreIdPresenceError::Invalid(_)) => error.fmt(formatter),
            Self::Import(
                error @ (SecretImportError::MissingType(_)
                | SecretImportError::AmbiguousPasskey
                | SecretImportError::InvalidBatchPosition
                | SecretImportError::MismatchedRecord),
            ) => write!(formatter, "Database error: {error}"),
            Self::Import(error) => error.fmt(formatter),
            Self::Passphrase(error @ DevicePassphraseDisplayError::Rejected) => {
                write!(formatter, "Database error: {error}")
            }
            Self::Passphrase(error @ DevicePassphraseDisplayError::InvalidWords(_)) => {
                error.fmt(formatter)
            }
        }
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
            | Self::ProviderOperation(ProviderOperationError::Inventory(_))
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
    use super::{
        DeviceKeyProtectionError, InviteJoinError, NookError, ProviderSyncError, SwitchBack,
    };
    use anyhow::Context;
    use nook_auth2::{
        DeviceKeyDecryptionError, DevicePassphraseDisplay, RecoveryPassphraseError,
        RecoveryPassphraseErrorKind, RecoveryPhrase, RecoveryStrength, TypedRecoveryWords,
    };
    use nook_companion_core::{DevicePassphraseDisplayError, DevicePassphraseSetupResponse};
    use nook_core::{
        CryptoFailure, DeviceKeyProtectionErrorKind, FormatFailure, InviteGrant, InviteJoinStep,
        NookFailure, ProviderJoinStep, ProviderSyncOrigin, SecretImportError, StorageMode, StoreId,
        TokenSource, ValidationError, ValidationKind, VaultError,
    };
    use std::error::Error;

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn nested_failures_follow_the_join_step_even_when_restoring_also_fails() -> anyhow::Result<()> {
        let Err(source) = StoreId::parse("invalid") else {
            anyhow::bail!("invalid store id was accepted");
        };
        let sync = NookError::ProviderSync(Box::new(ProviderSyncError {
            provider: StorageMode::GoogleDrive,
            origin: ProviderSyncOrigin::Connect,
            source: source.into(),
        }));
        let error = NookError::InviteJoin(Box::new(InviteJoinError {
            grant: InviteGrant::SharedSignIn {
                provider: StorageMode::GoogleDrive,
                token: TokenSource::SavedProvider,
            },
            step: InviteJoinStep::Provider(ProviderJoinStep::TokenValidation),
            switch_back: SwitchBack::Failed(NookError::InvalidSyncTimestamp),
            source: sync,
        }));
        let join = error.source().context("missing invite failure")?;
        let sync = join.source().context("missing join step")?;
        assert!(matches!(
            sync.downcast_ref::<NookError>(),
            Some(NookError::ProviderSync(_))
        ));
        let provider = sync.source().context("missing provider failure")?;
        let validation = provider.source().context("missing provider cause")?;
        assert!(matches!(
            validation
                .source()
                .and_then(<dyn Error + 'static>::downcast_ref::<ValidationError>),
            Some(ValidationError::StoreIdInvalid)
        ));
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn mismatched_stores_keep_the_sync_cause_without_returned_snapshots() -> anyhow::Result<()> {
        use nook_core::{
            CommonContentHash, MemoryVaultStore, VaultFailure, VaultRecordSet,
            VaultStoreIdentityRef, VaultSyncBlob, VaultSyncError, VaultSyncErrorKind,
            VaultSyncPair, VaultSyncSnapshot, VaultVersionWrite,
        };

        let store = |identity| -> anyhow::Result<MemoryVaultStore> {
            let yaml = VaultRecordSet::serialize_yaml_with_store(
                &[],
                identity,
                VaultVersionWrite::Initial,
            )?;
            let snapshot = VaultSyncSnapshot::from(VaultSyncBlob::try_from(yaml)?);
            Ok(MemoryVaultStore::from(snapshot))
        };
        let pair = VaultSyncPair {
            local: store(VaultStoreIdentityRef::Assigned("store_AAAAAAAAAAA"))?.into(),
            remote: store(VaultStoreIdentityRef::Assigned("store_BBBBBBBBBBB"))?.into(),
        };
        let Err(rejected) = pair.prepare(CommonContentHash::Unknown) else {
            anyhow::bail!("different store identities were accepted");
        };
        let error = NookError::from(rejected);
        let cause = error.source().context("missing comparison failure")?;
        assert!(matches!(
            cause.downcast_ref::<VaultSyncError>(),
            Some(VaultSyncError::StoreIdMismatch { .. })
        ));
        assert!(cause.source().is_none());
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Vault(VaultFailure::VaultSync(VaultSyncErrorKind::StoreIdMismatch))
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn import_preserves_validation_context_and_public_kind() -> anyhow::Result<()> {
        let validation = ValidationError::StoreIdInvalid;
        let expected = validation.to_string();
        let error = NookError::from(SecretImportError::Validation(validation));
        let import = error.source().context("missing import cause")?;
        assert!(import.is::<SecretImportError>());
        assert!(
            import
                .source()
                .context("missing validation cause")?
                .is::<ValidationError>()
        );
        assert_eq!(error.to_string(), expected);
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Validation(ValidationKind::StoreIdInvalid)
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn malformed_json_retains_its_category_without_the_rejected_value() -> anyhow::Result<()> {
        let Err(invalid) = serde_json::from_str::<StorageMode>(r#""private-input""#) else {
            anyhow::bail!("unknown storage mode was accepted");
        };
        let error = NookError::from(invalid);
        let cause = error.source().context("missing JSON category")?;
        assert!(cause.is::<nook_core::JsonInputError>());
        let category = cause.source().context("missing redacted JSON category")?;
        assert!(category.is::<nook_core::JsonFailure>());
        assert!(category.source().is_none());
        assert!(!format!("{error:?} {error} {cause}").contains("private-input"));
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Format(FormatFailure::Serialization)
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn json_syntax_errors_keep_the_parser_position() -> anyhow::Result<()> {
        let Err(truncated) = serde_json::from_str::<StorageMode>("\"unfinished") else {
            anyhow::bail!("truncated string was accepted");
        };
        let error = NookError::from(truncated);
        let parser = error
            .source()
            .and_then(Error::source)
            .and_then(<dyn Error + 'static>::downcast_ref::<serde_json::Error>)
            .context("missing original parser error")?;
        assert!(parser.is_eof());
        assert_eq!(parser.line(), 1);
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn rejected_recovery_spellings_do_not_enter_error_sources() -> anyhow::Result<()> {
        let typed = TypedRecoveryWords::from("qzqzprivate".to_owned());
        let Err(rejected) = RecoveryPhrase::parse(&typed, RecoveryStrength::Standard) else {
            anyhow::bail!("accepted unknown recovery word");
        };
        let error = NookError::from(VaultError::from(rejected));
        let vault = error.source().context("missing vault cause")?;
        let recovery = vault.source().context("missing recovery cause")?;
        let Some(RecoveryPassphraseError::UnknownWords(unknown)) =
            recovery.downcast_ref::<RecoveryPassphraseError>()
        else {
            anyhow::bail!("missing typed correction positions");
        };
        let [word] = unknown.as_slice() else {
            anyhow::bail!("expected one unknown word");
        };
        assert_eq!(u32::from(word.position), 0);
        assert!(!format!("{error:?} {error} {vault:?} {recovery:?}").contains("qzqzprivate"));
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Crypto(CryptoFailure::RecoveryPassphrase(
                RecoveryPassphraseErrorKind::UnknownWords
            ))
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn vault_recovery_keeps_a_failure_that_has_no_user_input() -> anyhow::Result<()> {
        use getrandom::Error as RandomError;
        let random = RandomError::UNSUPPORTED;
        let vault = VaultError::from(RecoveryPassphraseError::from(random));
        let error = NookError::from(vault);
        let vault = error.source().context("missing vault failure")?;
        assert!(vault.is::<VaultError>());
        let recovery = vault.source().context("missing recovery failure")?;
        assert!(recovery.is::<RecoveryPassphraseError>());
        assert_eq!(
            recovery
                .source()
                .and_then(<dyn Error + 'static>::downcast_ref::<RandomError>),
            Some(&random)
        );
        Ok(())
    }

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
        let display = error.source().context("missing display failure")?;
        assert!(display.is::<DevicePassphraseDisplayError>());
        let protection = display
            .source()
            .context("missing device protection cause")?;
        assert!(protection.is::<DeviceKeyProtectionError>());
        let decryption = protection.source().context("missing decryption cause")?;
        assert!(matches!(
            decryption.downcast_ref::<DeviceKeyDecryptionError>(),
            Some(DeviceKeyDecryptionError::Words(
                RecoveryPassphraseError::UnknownWords(_)
            ))
        ));
        let words = decryption
            .source()
            .context("missing word validation cause")?;
        assert!(matches!(
            words.downcast_ref::<RecoveryPassphraseError>(),
            Some(RecoveryPassphraseError::UnknownWords(_))
        ));
        assert!(!format!("{words:?} {words}").contains("private9input"));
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
