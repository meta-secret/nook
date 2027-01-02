//! The export boundary of every failure.
//!
//! Each export rejects with a [`NookError`]. Crossing into JavaScript, it
//! becomes a real `Error` named [`NOOK_FAILURE_NAME`] whose `cause` is its
//! [`NookFailure`]; the message is only the devtools text. The page reads a
//! caught value back through [`read_nook_failure`] and never reads a
//! message, then asks Rust for the message and log record through
//! [`failure_report`].

use crate::passkey_browser::CeremonyException;
use js_sys::WebAssembly::RuntimeError;
use nook_companion_core::DevicePassphraseDisplayError::{InvalidWords, Rejected};
use nook_core::{
    AppProtectionFailure, CryptoFailure, EngineFailure, EnginePrecondition, FailureReport,
    FailureReportRequest, FlowFailure, ForeignErrorClass, ForeignThrow, FormatFailure,
    InviteContinuation, InviteJoinFailure, NookFailure, ProviderFailure, ProviderFailureCause,
    ProviderRequest, ProviderSwitchBack, ProviderSyncFailure, VaultFailure,
};
use tsify::Ts;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::application::ConfiguredVaultApplication;
use crate::error::{InviteJoinError, ProviderSyncError, SwitchBack};
use crate::types::TypedBoundaryError;
use crate::{NookError, TypedInput, TypedOutput};
use nook_core::EnginePrecondition::ProviderCredentialUnencrypted;
use nook_core::LocalStoreFailure::Transaction;
use nook_core::ValidationKind::AuthenticatorBackupCodesInvalid;

/// The `name` of every `Error` an export rejects with.
pub(crate) const NOOK_FAILURE_NAME: &str = "NookFailure";

/// The message wasm-bindgen throws when a call reaches the engine while
/// another call still holds it.
pub(crate) const ENGINE_BUSY_MESSAGE: &str =
    "recursive use of an object detected which would lead to unsafe aliasing in rust";

impl From<&NookError> for NookFailure {
    fn from(error: &NookError) -> Self {
        match error {
            NookError::Storage(inner) => Self::from(inner),
            NookError::Manager(inner) => Self::from(inner),
            NookError::ProviderOperation(inner) => Self::from(inner),
            NookError::KeyringOperation(inner) => Self::from(inner),
            NookError::DriveInvite(inner) => Self::from(inner),
            NookError::ProviderValidation(inner) => Self::Validation(inner.into()),
            NookError::SecretImport(inner) => Self::from(inner),
            NookError::StoreId(inner) => Self::from(inner),
            NookError::PassphraseDisplay(InvalidWords(cause)) => Self::from(cause),
            NookError::BackupCodeMode(_) => Self::Validation(AuthenticatorBackupCodesInvalid),
            NookError::ProviderCredentialAdmission(_) => {
                Self::Engine(EngineFailure::Precondition(ProviderCredentialUnencrypted))
            }
            NookError::Vault(inner) => Self::from(inner),
            NookError::Validation(inner) => Self::from(inner),
            NookError::Event(inner) => Self::from(inner),
            NookError::MultiDevice(inner) => Self::from(inner),
            NookError::VaultFormat(inner) => Self::from(inner),
            NookError::VaultCrypto(inner) => Self::from(inner),
            NookError::VaultDatabase(inner) => Self::from(inner),
            NookError::SecretPayload(inner) => Self::from(inner),
            NookError::Session(inner) => Self::from(inner),
            NookError::VaultSync(inner) | NookError::RejectedVaultSync(inner) => Self::from(inner),
            NookError::Password(inner) => Self::from(inner),
            NookError::VaultEpoch(inner) => Self::from(inner),
            NookError::DeviceKeyProtection(inner) => Self::from(inner),
            NookError::Enrollment(inner) => Self::from(inner),
            NookError::Age(inner) => Self::from(inner),
            NookError::RecoveryPassphrase(inner) => Self::from(inner),
            NookError::PasswordImport(inner) => Self::from(inner),
            NookError::ProtonPassImport(inner) => Self::from(inner),
            NookError::PasskeyAuthenticator(inner) => Self::from(inner),
            NookError::LoginFillOrigin(inner) => Self::from(inner),
            NookError::AuthenticatorIssuerHosts(inner) => Self::from(inner),
            NookError::AuthenticatorEnrollment(inner) => Self::from(inner),
            NookError::KeyringLabel(inner) => Self::from(inner),
            NookError::SecretHistory(inner) => Self::from(inner),
            NookError::PasskeyDetail(inner) => Self::from(inner),
            NookError::KeyringAppInventory(inner) => Self::from(inner),
            NookError::CompanionPairing(inner) => Self::from(inner),
            NookError::VaultHost(inner) => Self::from(inner),
            NookError::LoginObservation(inner) => Self::from(inner),
            NookError::ImportedExtensionEventLog(inner) => Self::from(inner),
            NookError::ExtensionEventLogResponse(inner) => Self::from(inner),
            NookError::SentinelDeliveryNotPending(inner) => Self::from(inner),
            NookError::ProviderDraftMismatch(inner) => Self::from(inner),
            NookError::FormatHistory(inner) => Self::from(inner),
            NookError::AppProtection(failure) => {
                Self::Crypto(CryptoFailure::AppProtection(*failure))
            }
            NookError::Provider(failure) => Self::Provider(*failure),
            NookError::Browser(failure) => Self::Browser(*failure),
            NookError::Refusal(refusal) => Self::Refusal(*refusal),
            NookError::Precondition(precondition) => {
                Self::Engine(EngineFailure::Precondition(*precondition))
            }
            NookError::Draft(gap) => Self::Draft(*gap),
            NookError::S3Request { request, failure } => {
                Self::Provider(failure.provider_failure(*request))
            }
            NookError::S3Signing { request, reason } => Self::Provider(ProviderFailure {
                request: ProviderRequest::S3(*request),
                cause: ProviderFailureCause::Signing(reason.into()),
            }),
            NookError::CloudInventoryConflict => Self::Vault(VaultFailure::CloudInventoryConflict),
            NookError::TypedBoundary(TypedBoundaryError::Input)
            | NookError::UnknownLogLevel(_)
            | NookError::ProviderStatus(_) => Self::Engine(EngineFailure::Input),
            NookError::TypedBoundary(TypedBoundaryError::Output) | NookError::InventoryCount(_) => {
                Self::Engine(EngineFailure::Output)
            }
            NookError::InviteJoin(join) => Self::from(join.as_ref()),
            NookError::ProviderSync(sync) => Self::from(sync.as_ref()),
            NookError::IndexedDb(_) | NookError::LogStore(_) => Self::LocalStore(Transaction),
            NookError::ClientRunMode(_)
            | NookError::VaultConnectIntent(_)
            | NookError::ExtensionSession(_)
            | NookError::EmptyLocalKeyringLabel
            | NookError::InvalidSyncTimestamp
            | NookError::SessionAppId(_)
            | NookError::SecretGroups(_)
            | NookError::PasskeyCount(_)
            | NookError::SentinelCount(_)
            | NookError::ICloudShareRole(_)
            | NookError::LogFilter(_)
            | NookError::PassphraseDisplay(Rejected)
            | NookError::PasskeyBrowser(_)
            | NookError::Database(_) => Self::Engine(EngineFailure::Precondition(
                EnginePrecondition::StateInvariant,
            )),
            NookError::Json(_)
            | NookError::JsonEncoding(_)
            | NookError::EventUtf8(_)
            | NookError::Serialization(_) => Self::Format(FormatFailure::Serialization),
        }
    }
}

impl From<&InviteJoinError> for NookFailure {
    fn from(join: &InviteJoinError) -> Self {
        Self::Flow(FlowFailure::InviteJoin(join.into()))
    }
}

impl From<&ProviderSyncError> for NookFailure {
    fn from(sync: &ProviderSyncError) -> Self {
        Self::Flow(FlowFailure::ProviderSync(sync.into()))
    }
}

impl From<&InviteJoinError> for InviteJoinFailure {
    fn from(join: &InviteJoinError) -> Self {
        Self {
            grant: join.grant,
            step: join.step,
            switch_back: match &join.switch_back {
                SwitchBack::NotRequired => ProviderSwitchBack::NotRequired,
                SwitchBack::Restored => ProviderSwitchBack::Restored,
                SwitchBack::Failed(restore) => {
                    ProviderSwitchBack::Failed(Box::new(NookFailure::from(restore)))
                }
            },
            source: Box::new(NookFailure::from(&join.source)),
        }
    }
}

impl From<&ProviderSyncError> for ProviderSyncFailure {
    fn from(sync: &ProviderSyncError) -> Self {
        Self {
            provider: sync.provider,
            origin: sync.origin,
            source: Box::new(NookFailure::from(&sync.source)),
        }
    }
}

impl From<AppProtectionFailure> for NookError {
    fn from(failure: AppProtectionFailure) -> Self {
        Self::AppProtection(failure)
    }
}

/// What a value a call threw is, read without its message except for the
/// one wasm-bindgen engine-busy text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ThrownValue {
    /// An `Error` named [`NOOK_FAILURE_NAME`] whose `cause` decoded.
    Failure(NookFailure),
    /// An `Error` named [`NOOK_FAILURE_NAME`] whose `cause` did not decode.
    UndecodableFailure,
    /// A `WebAssembly.RuntimeError`: the engine trapped.
    Trap,
    /// wasm-bindgen refused a call while another one held the engine.
    EngineBusy,
    /// Any other `Error`, by its class.
    Foreign(ForeignErrorClass),
}

impl From<ThrownValue> for NookFailure {
    fn from(thrown: ThrownValue) -> Self {
        match thrown {
            ThrownValue::Failure(failure) => failure,
            ThrownValue::UndecodableFailure => Self::Engine(EngineFailure::FailureUndecodable),
            ThrownValue::Trap => Self::Engine(EngineFailure::Trapped),
            ThrownValue::EngineBusy => Self::Engine(EngineFailure::Busy),
            ThrownValue::Foreign(class) => Self::Foreign(ForeignThrow { class }),
        }
    }
}

// The browser owns the Error object. No Rust allocation or exception text
// survives in its payload, and a host can inspect the cause repeatedly.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(extends = js_sys::Error, js_name = Error)]
    #[derive(Debug)]
    pub type NookRejection;

    #[wasm_bindgen(constructor, js_class = Error)]
    fn new(message: &str) -> NookRejection;
}

impl<E: Into<NookError>> From<E> for NookRejection {
    fn from(error: E) -> Self {
        let error: NookError = error.into();
        let failure = NookFailure::from(&error);
        let thrown = Self::new(&format!("{failure:?}"));
        thrown.set_name(NOOK_FAILURE_NAME);
        if let Ok(cause) = failure.encode() {
            thrown.set_cause(&cause.into());
        }
        thrown
    }
}

#[cfg(test)]
impl From<&NookRejection> for NookFailure {
    fn from(rejection: &NookRejection) -> Self {
        let error: &js_sys::Error = rejection;
        ThrownValue::from(error).into()
    }
}

impl From<&js_sys::Error> for ThrownValue {
    /// Read a caught value. Only an `Error`'s class, `name`, and `cause`
    /// decide, except for wasm-bindgen's fixed engine-busy message.
    fn from(error: &js_sys::Error) -> Self {
        match error {
            thrown if thrown.name() == NOOK_FAILURE_NAME => {
                Ts::<NookFailure>::new_unchecked(thrown.cause())
                    .decode()
                    .map_or(Self::UndecodableFailure, Self::Failure)
            }
            trap if trap.is_instance_of::<RuntimeError>() => Self::Trap,
            busy if busy.message() == ENGINE_BUSY_MESSAGE => Self::EngineBusy,
            foreign => Self::Foreign(Self::class(foreign)),
        }
    }
}

impl ThrownValue {
    pub(crate) fn class(error: &js_sys::Error) -> ForeignErrorClass {
        if error.is_instance_of::<js_sys::TypeError>() {
            ForeignErrorClass::TypeError
        } else if error.is_instance_of::<js_sys::RangeError>() {
            ForeignErrorClass::RangeError
        } else if error.is_instance_of::<js_sys::ReferenceError>() {
            ForeignErrorClass::ReferenceError
        } else if error.is_instance_of::<js_sys::SyntaxError>() {
            ForeignErrorClass::SyntaxError
        } else if error.is_instance_of::<js_sys::EvalError>() {
            ForeignErrorClass::EvalError
        } else if error.is_instance_of::<js_sys::UriError>() {
            ForeignErrorClass::UriError
        } else if error.is_instance_of::<js_sys::AggregateError>() {
            ForeignErrorClass::AggregateError
        } else if error.is_instance_of::<web_sys::DomException>() {
            ForeignErrorClass::DomException
        } else {
            ForeignErrorClass::Error
        }
    }
}

/// The typed failure of any value a call threw. An export's rejection reads
/// back as the failure it carries; anything else reads as what it is.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn read_nook_failure(thrown: &js_sys::Error) -> Result<Ts<NookFailure>, crate::NookRejection> {
    Ok(NookFailure::from(ThrownValue::from(thrown)).encode()?)
}

/// The message a failure shows, given the message of the operation it
/// stopped, and the record a host logs. An operation key the catalog does
/// not hold is refused.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn failure_report(
    request: &Ts<FailureReportRequest>,
) -> Result<Ts<FailureReport>, crate::NookRejection> {
    Ok(FailureReport::from(request.decode()?).encode()?)
}

/// Whether a failed join ended its invite: only a new link helps.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn failure_ends_invite(failure: &Ts<NookFailure>) -> Result<bool, crate::NookRejection> {
    Ok(InviteContinuation::from(&failure.decode()?) == InviteContinuation::Ends)
}

/// The recovery ceremony required for this failure.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn classify_vault_recovery_error(
    failure: &Ts<NookFailure>,
) -> Result<nook_core::VaultRecoveryErrorKind, crate::NookRejection> {
    Ok((&failure.decode()?).into())
}

/// Whether a repository probe established that the repository was absent.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn github_repository_outcome(
    failure: &Ts<NookFailure>,
) -> Result<nook_core::GitHubRepositoryOutcome, crate::NookRejection> {
    Ok((&failure.decode()?).into())
}

/// Storage mode of a provider selected on the page.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_storage_mode(
    kind: &Ts<nook_core::ProviderKind>,
) -> Result<Ts<nook_core::StorageMode>, crate::NookRejection> {
    Ok(nook_core::StorageMode::from(kind.decode()?).encode()?)
}

/// Classify a browser HTTP response with the provider's exact status.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        unowned_function,
        raw_numeric_public_api,
        reason = "FFI boundary: wasm-bindgen export"
    )
)]
pub fn provider_answer(status: u16) -> Result<Ts<nook_core::ProviderAnswer>, crate::NookRejection> {
    Ok(nook_core::ProviderAnswer::from(
        reqwest::StatusCode::from_u16(status).map_err(NookError::ProviderStatus)?,
    )
    .encode()?)
}

/// Localized passkey failure and available recovery action.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn passkey_failure_report(
    request: &Ts<nook_core::PasskeyFailureRequest>,
) -> Result<Ts<nook_core::PasskeyFailureReport>, crate::NookRejection> {
    let request = request.decode()?;
    let report = if ConfiguredVaultApplication::extension_configured() {
        request.extension_report()
    } else {
        request.into()
    };
    Ok(report.encode()?)
}

/// The canonical storage mode used in failure reports for this connection.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn connection_storage_mode(
    connection: &Ts<crate::NookStorageConnection>,
) -> Result<Ts<nook_core::StorageMode>, crate::NookRejection> {
    Ok(nook_core::StorageMode::from(&connection.decode()?).encode()?)
}

/// Decode a browser ceremony rejected by the extension's credentials API.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn passkey_ceremony_failure(
    error: &js_sys::Error,
) -> Result<Ts<NookFailure>, crate::NookRejection> {
    let exception: &js_sys::Object = error;
    let rejection = NookError::from(CeremonyException::from(exception));
    Ok(NookFailure::from(&rejection).encode()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::provider_request::ProviderRequestExt;
    use nook_core::{
        DriveRequest, InviteGrant, InviteJoinStep, MessageKey, MultiDeviceError, ProviderJoinStep,
        SecretId, SecretImportError, StorageMode, TokenSource,
    };
    use nook_i18n::keys;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn import_invariants_keep_their_typed_cause_inside_rust() -> anyhow::Result<()> {
        for cause in [
            SecretImportError::MissingType(SecretId::generate()?),
            SecretImportError::AmbiguousPasskey,
            SecretImportError::InvalidBatchPosition,
            SecretImportError::MismatchedRecord,
        ] {
            let error = NookError::from(cause);
            assert!(matches!(error, NookError::SecretImport(_)));
            let rejection = NookRejection::from(error);
            assert_eq!(
                NookFailure::from(&rejection),
                NookFailure::Engine(EngineFailure::Precondition(
                    EnginePrecondition::StateInvariant
                ))
            );
        }
        Ok(())
    }

    #[test]
    fn boundary_errors_keep_their_public_category_without_untrusted_input() -> anyhow::Result<()> {
        let Err(mode) = nook_core::ClientRunMode::try_from("private-input") else {
            anyhow::bail!("expected an unknown client run mode");
        };
        let Err(intent) = nook_core::VaultConnectIntent::parse("private-input") else {
            anyhow::bail!("expected an unknown connection intent");
        };
        let response: nook_companion_core::ExtensionSessionOperationResponseWire =
            serde_json::from_str(
                r#"{"ok":false,"error":"private-input","reason":"private-input"}"#,
            )?;
        let Err(session) = nook_companion_core::ExtensionSessionStatus::try_from(response) else {
            anyhow::bail!("expected an unsuccessful extension session");
        };
        for error in [
            NookError::from(mode),
            NookError::from(intent),
            NookError::from(session),
            NookError::InvalidSyncTimestamp,
            NookError::EmptyLocalKeyringLabel,
        ] {
            assert_eq!(
                NookFailure::from(&error),
                NookFailure::Engine(EngineFailure::Precondition(
                    EnginePrecondition::StateInvariant
                ))
            );
            assert!(!error.to_string().contains("private-input"));
            assert!(!format!("{error:?}").contains("private-input"));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn a_join_keeps_its_request_and_rollback_without_forwarding_browser_data()
    -> Result<(), NookRejection> {
        let grant = InviteGrant::SharedSignIn {
            provider: StorageMode::GoogleDrive,
            token: TokenSource::SavedProvider,
        };
        let step = InviteJoinStep::Provider(ProviderJoinStep::TokenValidation);
        let source = DriveRequest::About.answered(reqwest::StatusCode::UNAUTHORIZED);
        let rejection = NookRejection::from(NookError::InviteJoin(Box::new(InviteJoinError {
            grant,
            step,
            source,
            switch_back: SwitchBack::Failed(NookError::IndexedDb("secret-canary".to_owned())),
        })));
        assert_eq!(rejection.name(), NOOK_FAILURE_NAME);
        assert!(!String::from(rejection.message()).contains("secret-canary"));
        let expected = NookFailure::Flow(FlowFailure::InviteJoin(InviteJoinFailure {
            grant,
            step,
            switch_back: ProviderSwitchBack::Failed(Box::new(NookFailure::LocalStore(Transaction))),
            source: Box::new(NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GoogleDrive(DriveRequest::About),
                cause: ProviderFailureCause::Answered(provider_answer(401)?.decode()?),
            })),
        }));
        for _ in 0..2 {
            let failure = read_nook_failure(&rejection)?;
            assert_eq!(failure.decode()?, expected);
            assert!(!failure_ends_invite(&failure)?);
            let operation = MessageKey::from(keys::AuthStorageKey::SyncFailed);
            let request = FailureReportRequest {
                operation: operation.clone(),
                failure: failure.decode()?,
            };
            let report = failure_report(&request.encode()?)?.decode()?;
            assert_eq!(report.operation, operation);
            assert_eq!(report.failure, expected);
            assert_eq!(
                report.message_key,
                MessageKey::from(keys::AuthStorageKey::GoogleDriveSignInExpired)
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn an_existing_app_key_has_its_own_actionable_failure() -> Result<(), NookRejection> {
        use nook_core::{InviteRefusal, Refusal};
        let rejection = NookRejection::from(MultiDeviceError::AppKeyBelongsToAnotherKeyring);
        let expected = NookFailure::Refusal(Refusal::Invite(InviteRefusal::KeyInUse));
        assert_eq!(String::from(rejection.message()), format!("{expected:?}"));
        let failure = read_nook_failure(&rejection)?;
        assert_eq!(failure.decode()?, expected);
        assert!(!failure_ends_invite(&failure)?);
        let report = failure
            .decode()?
            .report(MessageKey::from(keys::AuthStorageKey::SyncFailed));
        assert_eq!(
            report.message_key,
            MessageKey::from(keys::ErrorsKey::IdentityJoinPasskeyInUse)
        );
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn naming_failure_keeps_the_domain_cause_without_the_stored_keyring_id() -> anyhow::Result<()> {
        use anyhow::Context;
        use nook_auth2::KeyringDirectoryV1;
        use nook_core::{
            AppKey, FreshKeyringNaming, KeyringCreation, KeyringDirectory, LocalKeyringLog,
            MemberLabelState, MultiDeviceErrorKind,
        };
        use std::error::Error;

        let key = AppKey::generate();
        let created = KeyringDirectory::empty()
            .create_keyring(KeyringCreation {
                label: "Personal",
                app_key: &key,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(MultiDeviceError::from)?;
        let marker = "private persisted identifier";
        let persisted = created
            .directory
            .encode()?
            .replace(created.keyring_id.as_str(), marker);
        let directory = KeyringDirectory::try_from(KeyringDirectoryV1::decode(&persisted)?)?;
        assert_eq!(directory.selected()?.keyring_id.as_str(), marker);
        let Err(cause) = directory.fresh_keyring_for_naming(&FreshKeyringNaming {
            app_key: &key,
            label: "Family",
            local_log: LocalKeyringLog::Replicated,
        }) else {
            anyhow::bail!("an established keyring was available for renaming");
        };

        let error = NookError::from(cause);
        let source = error.source().context("missing keyring failure")?;
        assert!(matches!(
            source.downcast_ref::<MultiDeviceError>(),
            Some(MultiDeviceError::KeyringAlreadyInUse)
        ));
        assert!(source.source().is_none());
        assert!(!format!("{error:?} {error} {source:?} {source}").contains(marker));
        let expected = NookFailure::Vault(VaultFailure::MultiDevice(
            MultiDeviceErrorKind::KeyringAlreadyInUse,
        ));
        assert_eq!(NookFailure::from(&error), expected);
        #[cfg(target_arch = "wasm32")]
        {
            let rejection = NookRejection::from(error);
            assert!(!String::from(rejection.message()).contains(marker));
            assert_eq!(NookFailure::from(&rejection), expected);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn foreign_and_malformed_errors_never_gain_authority_from_lookalike_text()
    -> Result<(), NookRejection> {
        let error = js_sys::TypeError::new("auth_storage.sync_failed 401 SentinelCeremonyRequired");
        assert_eq!(
            read_nook_failure(&error)?.decode()?,
            NookFailure::Foreign(ForeignThrow {
                class: ForeignErrorClass::TypeError
            })
        );
        let busy = js_sys::Error::new(ENGINE_BUSY_MESSAGE);
        assert_eq!(
            read_nook_failure(&busy)?.decode()?,
            NookFailure::Engine(EngineFailure::Busy)
        );
        let trap = RuntimeError::new(ENGINE_BUSY_MESSAGE);
        assert_eq!(
            read_nook_failure(&trap)?.decode()?,
            NookFailure::Engine(EngineFailure::Trapped)
        );
        error.set_name(NOOK_FAILURE_NAME);
        assert_eq!(
            read_nook_failure(&error)?.decode()?,
            NookFailure::Engine(EngineFailure::FailureUndecodable)
        );
        assert!(provider_answer(42).is_err());
        Ok(())
    }
}
