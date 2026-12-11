//! The export boundary of every failure.
//!
//! Each export rejects with a [`NookError`]. Crossing into JavaScript, it
//! becomes a real `Error` named [`NOOK_FAILURE_NAME`] whose `cause` is its
//! [`NookFailure`]; the message is only the devtools text. The page reads a
//! caught value back through [`read_nook_failure`] and never reads a
//! message, then asks Rust for the message and log record through
//! [`failure_report`].

use nook_core::{
    AppProtectionFailure, CryptoFailure, EngineFailure, EnginePrecondition, FailureReport,
    FailureReportRequest, FlowFailure, ForeignErrorClass, ForeignThrow, FormatFailure,
    InviteContinuation, InviteJoinFailure, LocalStoreFailure, NookFailure, ProviderFailure,
    ProviderFailureCause, ProviderRequest, ProviderSwitchBack, ProviderSyncFailure,
    TransportFailure, VaultFailure,
};
use tsify::Ts;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::error::{InviteJoinError, ProviderSyncError, SwitchBack};
use crate::types::TypedBoundaryError;
use crate::{NookError, TypedInput, TypedOutput};

/// The `name` of every `Error` an export rejects with.
pub(crate) const NOOK_FAILURE_NAME: &str = "NookFailure";

/// The message wasm-bindgen throws when a call reaches the engine while
/// another call still holds it.
pub(crate) const ENGINE_BUSY_MESSAGE: &str =
    "recursive use of an object detected which would lead to unsafe aliasing in rust";

impl From<&NookError> for NookFailure {
    fn from(error: &NookError) -> Self {
        match error {
            NookError::Vault(inner) => Self::from(inner),
            NookError::Validation(inner) => Self::from(inner),
            NookError::Event(inner) => Self::from(inner),
            NookError::MultiDevice(inner) => Self::from(inner),
            NookError::VaultFormat(inner) => Self::from(inner),
            NookError::VaultCrypto(inner) => Self::from(inner),
            NookError::VaultDatabase(inner) => Self::from(inner),
            NookError::SecretPayload(inner) => Self::from(inner),
            NookError::Session(inner) => Self::from(inner),
            NookError::VaultSync(inner) => Self::from(inner),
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
            NookError::IdentityAppInventory(inner) => Self::from(inner),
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
            NookError::Refusal(refusal) => Self::Refusal(*refusal),
            NookError::Precondition(precondition) => {
                Self::Engine(EngineFailure::Precondition(*precondition))
            }
            NookError::Draft(gap) => Self::Draft(*gap),
            NookError::S3Request { request, failure } => {
                Self::Provider(failure.provider_failure(*request))
            }
            NookError::S3Signing(request) => Self::Provider(ProviderFailure {
                request: ProviderRequest::S3(*request),
                cause: ProviderFailureCause::Transport(TransportFailure::Builder),
            }),
            NookError::CloudInventoryConflict => Self::Vault(VaultFailure::CloudInventoryConflict),
            NookError::TypedBoundary(TypedBoundaryError::Input) | NookError::UnknownLogLevel => {
                Self::Engine(EngineFailure::Input)
            }
            NookError::TypedBoundary(TypedBoundaryError::Output) => {
                Self::Engine(EngineFailure::Output)
            }
            NookError::InviteJoin(join) => Self::Flow(FlowFailure::InviteJoin(join.as_ref().into())),
            NookError::ProviderSync(sync) => {
                Self::Flow(FlowFailure::ProviderSync(sync.as_ref().into()))
            }
            NookError::IndexedDb(_) => Self::LocalStore(LocalStoreFailure::Transaction),
            NookError::Database(_)
            | NookError::Decryption(_)
            | NookError::Encryption(_)
            | NookError::Channel(_) => {
                Self::Engine(EngineFailure::Precondition(EnginePrecondition::StateInvariant))
            }
            NookError::Json(_) | NookError::Serialization(_) => Self::Format(FormatFailure::Serialization),
        }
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

impl NookRejection {
    #[must_use]
    pub(crate) fn failure(&self) -> NookFailure {
        ThrownValue::read(self).into()
    }
}

impl ThrownValue {
    /// Read a caught value. Only an `Error`'s class, `name`, and `cause`
    /// decide, except for wasm-bindgen's fixed engine-busy message.
    fn read(error: &js_sys::Error) -> Self {
        if error.name() == NOOK_FAILURE_NAME {
            return Ts::<NookFailure>::new_unchecked(error.cause())
                .decode()
                .map_or(Self::UndecodableFailure, Self::Failure);
        }
        if error.is_instance_of::<js_sys::WebAssembly::RuntimeError>() {
            return Self::Trap;
        }
        if error.message() == ENGINE_BUSY_MESSAGE {
            return Self::EngineBusy;
        }
        Self::Foreign(Self::class(error))
    }

    fn class(error: &js_sys::Error) -> ForeignErrorClass {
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
    Ok(NookFailure::from(ThrownValue::read(thrown)).encode()?)
}

/// The message a failure shows, given the message of the operation it
/// stopped, and the record a host logs. An operation key the catalog does
/// not hold is refused.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn failure_report(request: &Ts<FailureReportRequest>) -> Result<Ts<FailureReport>, crate::NookRejection> {
    Ok(request.decode()?.report().encode()?)
}

/// Whether a failed join ended its invite: only a new link helps.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn failure_ends_invite(failure: &Ts<NookFailure>) -> Result<bool, crate::NookRejection> {
    Ok(failure.decode()?.invite_continuation() == InviteContinuation::Ends)
}


 /// The recovery ceremony required for this failure.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))]
pub fn classify_vault_recovery_error(failure: &Ts<NookFailure>) -> Result<nook_core::VaultRecoveryErrorKind, crate::NookRejection> {
    Ok(failure.decode()?.recovery_kind())
}

 /// Whether a repository probe established that the repository was absent.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))]
pub fn github_repository_outcome(failure: &Ts<NookFailure>) -> Result<nook_core::GitHubRepositoryOutcome, crate::NookRejection> {
    Ok(failure.decode()?.github_repository())
}

 /// Storage mode of a provider selected on the page.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))]
pub fn provider_storage_mode(kind: &Ts<nook_core::ProviderKind>) -> Result<Ts<nook_core::StorageMode>, crate::NookRejection> {
    Ok(kind.decode()?.storage_mode().encode()?)
}

 /// Classify a browser HTTP response with the provider's exact status.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, raw_numeric_public_api, reason = "FFI boundary: wasm-bindgen export"))]
pub fn provider_answer(status: u16) -> Result<Ts<nook_core::ProviderAnswer>, crate::NookRejection> {
    Ok(nook_core::ProviderAnswer::from(reqwest::StatusCode::from_u16(status).map_err(|_| TypedBoundaryError::Input)?).encode()?)
}

 /// Localized passkey failure and available recovery action.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))]
pub fn passkey_failure_report(request: &Ts<nook_core::PasskeyFailureRequest>) -> Result<Ts<nook_core::PasskeyFailureReport>, crate::NookRejection> {
    Ok(request.decode()?.report().encode()?)
}

/// The canonical storage mode used in failure reports for this connection.
#[wasm_bindgen]
#[cfg_attr(dylint_lib = "nook_domain_api",expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))]
pub fn connection_storage_mode(connection: &Ts<crate::NookStorageConnection>) -> Result<Ts<nook_core::StorageMode>, crate::NookRejection> {
    Ok(connection.decode()?.mode().encode()?)
}
