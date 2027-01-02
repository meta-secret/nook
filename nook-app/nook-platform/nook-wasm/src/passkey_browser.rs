//! Browser `WebAuthn` option builders and credential ceremonies.
//!
//! `passkey-client` can model a `WebAuthn` client when Rust also owns the
//! authenticator. Browsers do not expose the platform passkey provider as a Rust
//! `Authenticator`, so this module calls `navigator.credentials.create/get`
//! through the browser JS API while keeping request shape, PRF extraction, and
//! passkey metadata parsing in Rust/WASM.

use js_sys::{JsString, Object, Promise, Reflect, Uint8Array};
use nook_core::{
    AppId, DeviceKeyProtectionError, NookFailure, PasskeyRefusal, Refusal, WebAuthnCredentialId,
    WebAuthnUserHandle,
};
#[path = "passkey_observation.rs"]
mod observation;
pub(crate) use observation::BrowserPasskeyObservation;
mod options;
mod prf;

/// Browser serializer errors contain arbitrary JavaScript values, whereas
/// normalization failures are already typed and safe to retain.
#[derive(Debug, thiserror::Error)]
pub enum PasskeyOptionsError {
    #[error("Could not encode browser options")]
    Encoding,
    #[error("Failed to normalize passkey binary fields")]
    Normalization(#[source] Box<NookError>),
}

/// Only names declared by the adapter can enter a property diagnostic.
#[derive(Debug)]
pub struct PasskeyField(&'static str);

impl fmt::Display for PasskeyField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

/// Browser throws may carry account data. Keep the operation instead of the
/// thrown value, and retain safe Rust failures as concrete sources.
#[derive(Debug, thiserror::Error)]
pub enum PasskeyBrowserError {
    #[error("Failed to generate passkey challenge: {0}")]
    Challenge(#[source] getrandom::Error),
    #[error("Failed to build passkey creation options: {0}")]
    Creation(#[source] PasskeyOptionsError),
    #[error("Failed to build passkey request options: {0}")]
    Request(#[source] PasskeyOptionsError),
    #[error("Failed to build passkey recovery options: {0}")]
    Recovery(#[source] PasskeyOptionsError),
    #[error("Failed to read passkey option field {0}")]
    ReadField(PasskeyField),
    #[error("Missing required passkey option field {0}")]
    MissingField(PasskeyField),
    #[error("Failed to normalize passkey binary field {0}")]
    NormalizeField(PasskeyField),
    #[error("Failed to inspect passkey PRF evalByCredential entries")]
    InspectPrf,
    #[error("Failed to read passkey PRF evalByCredential entry")]
    ReadPrf,
    #[error("PublicKeyCredential.signalCurrentUserDetails is not callable")]
    SignalUnsupported,
    #[error("Failed to set passkey {0} detail")]
    SignalField(PasskeyField),
    #[error("Failed to signal updated passkey details")]
    SignalFailed,
    #[error("Updated passkey details were rejected")]
    SignalRejected,
}

use crate::NookError;
use std::fmt;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{CredentialCreationOptions, CredentialRequestOptions, PublicKeyCredential};

#[derive(strum::EnumString)]
pub(crate) enum WebProtocol {
    #[strum(serialize = "https:")]
    Https,
    #[strum(serialize = "http:")]
    Http,
}

#[derive(strum::EnumString)]
pub(crate) enum CeremonyException {
    #[strum(serialize = "NotAllowedError")]
    NotAllowed,
    #[strum(serialize = "SecurityError")]
    Security,
    #[strum(serialize = "AbortError")]
    Abort,
    #[strum(serialize = "InvalidStateError")]
    InvalidState,
    #[strum(serialize = "NotSupportedError")]
    NotSupported,
    #[strum(serialize = "ConstraintError")]
    Constraint,
    #[strum(disabled)]
    Unrecognized,
}

/// Only the operation that created its promise can admit this response.
struct PendingRegistration(Promise);
struct PendingAssertion(Promise);

pub(crate) struct RegistrationCredential(PublicKeyCredential);
pub(crate) struct AssertionCredential(PublicKeyCredential);

/// Nonempty browser reports. Recovery checks the PRF before admitting the
/// credential lengths, while unlock uses `rawId` solely for display metadata.
pub(crate) struct ReportedCredentialId(Vec<u8>);
pub(crate) struct ReportedUserHandle(Vec<u8>);

impl TryFrom<&RegistrationCredential> for ReportedCredentialId {
    type Error = NookError;
    fn try_from(
        RegistrationCredential(credential): &RegistrationCredential,
    ) -> Result<Self, Self::Error> {
        Self::try_from(&credential.raw_id())
    }
}

impl TryFrom<&AssertionCredential> for ReportedCredentialId {
    type Error = NookError;
    fn try_from(
        AssertionCredential(credential): &AssertionCredential,
    ) -> Result<Self, Self::Error> {
        Self::try_from(&credential.raw_id())
    }
}

impl TryFrom<&js_sys::ArrayBuffer> for ReportedCredentialId {
    type Error = NookError;

    fn try_from(raw_id: &js_sys::ArrayBuffer) -> Result<Self, Self::Error> {
        let bytes = Uint8Array::new(raw_id);
        match bytes.length() {
            0 => Err(NookError::invariant("Empty passkey rawId")),
            _ => Ok(Self(bytes.to_vec())),
        }
    }
}

impl TryFrom<ReportedCredentialId> for WebAuthnCredentialId {
    type Error = DeviceKeyProtectionError;
    fn try_from(ReportedCredentialId(bytes): ReportedCredentialId) -> Result<Self, Self::Error> {
        Self::try_from(bytes)
    }
}

impl From<ReportedCredentialId> for nook_auth2::CredentialFingerprint {
    fn from(ReportedCredentialId(bytes): ReportedCredentialId) -> Self {
        Self::from(bytes.as_slice())
    }
}

impl TryFrom<ReportedUserHandle> for WebAuthnUserHandle {
    type Error = DeviceKeyProtectionError;
    fn try_from(ReportedUserHandle(bytes): ReportedUserHandle) -> Result<Self, Self::Error> {
        Self::try_from(bytes)
    }
}

/// Browser property reports retain undefined versus explicit null at the JS edge.
pub(crate) enum BrowserObjectProperty {
    Undefined,
    Null,
    Reported(Object),
}
pub(crate) enum BrowserArrayProperty {
    Undefined,
    Null,
    Reported(js_sys::Array),
}
pub(crate) enum BrowserBufferProperty {
    Undefined,
    Null,
    Reported(js_sys::ArrayBuffer),
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BrowserBooleanProperty {
    Unreported,
    Enabled,
    Disabled,
}
/// Browser capability admitted by secure-context and `WebAuthn` support checks.
pub(crate) struct BrowserPasskeyClient {
    window: web_sys::Window,
}
pub(crate) const DEFAULT_PASSKEY_LABEL: &str = "Nook device";

/// Named values required by `BrowserPasskeyClient::signal_current_user_details`.
pub(crate) struct BrowserPasskeySignalCurrentUserDetails<'a> {
    pub(crate) rp_id: &'a str,
    pub(crate) user_handle: &'a [u8],
    pub(crate) passkey_label: &'a str,
}

/// Named values required by `BrowserPasskeyClient::passkey_label_with_device_id`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyPasskeyLabelWithDeviceId<'a> {
    pub(crate) passkey_label: &'a str,
    pub(crate) device_id: &'a str,
}

/// Named values required by `BrowserPasskeyClient::try_signal_current_user_details`.
pub(crate) struct BrowserPasskeyTrySignalCurrentUserDetails<'a> {
    pub(crate) rp_id: &'a str,
    pub(crate) user_handle: &'a [u8],
    pub(crate) passkey_label: &'a str,
}

/// Named values required by `BrowserPasskeyClient::get_required_object`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyGetRequiredObject<'a> {
    pub(crate) target: &'a js_sys::Object,
    pub(crate) field: &'static str,
}

/// Named values required by `BrowserPasskeyClient::get_optional_object`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyGetOptionalObject<'a> {
    pub(crate) target: &'a js_sys::Object,
    pub(crate) field: &'static str,
}

/// Named values required by `BrowserPasskeyClient::get_optional_array`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyGetOptionalArray<'a> {
    pub(crate) target: &'a js_sys::Object,
    pub(crate) field: &'static str,
}

/// Named values required by `BrowserPasskeyClient::get_optional_buffer`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyGetOptionalBuffer<'a> {
    pub(crate) target: &'a js_sys::Object,
    pub(crate) field: &'static str,
}

/// Named values required by `BrowserPasskeyClient::get_optional_bool`.
#[derive(Clone, Copy)]
pub(crate) struct BrowserPasskeyGetOptionalBool<'a> {
    pub(crate) target: &'a js_sys::Object,
    pub(crate) field: &'static str,
}

impl BrowserPasskeyClient {
    pub(crate) async fn create_credential(
        options: &CredentialCreationOptions,
    ) -> Result<RegistrationCredential, NookError> {
        Self::require_passkey_support()?
            .begin_registration(options)?
            .complete()
            .await
    }

    pub(crate) async fn get_credential(
        options: &CredentialRequestOptions,
    ) -> Result<AssertionCredential, NookError> {
        Self::require_passkey_support()?
            .begin_assertion(options)?
            .complete()
            .await
    }

    fn begin_registration(
        self,
        options: &CredentialCreationOptions,
    ) -> Result<PendingRegistration, NookError> {
        let promise = self
            .window
            .navigator()
            .credentials()
            .create_with_options(options)
            .map_err(|error| CeremonyException::from(error.unchecked_ref::<Object>()))?;
        Ok(PendingRegistration(promise))
    }

    fn begin_assertion(
        self,
        options: &CredentialRequestOptions,
    ) -> Result<PendingAssertion, NookError> {
        let promise = self
            .window
            .navigator()
            .credentials()
            .get_with_options(options)
            .map_err(|error| CeremonyException::from(error.unchecked_ref::<Object>()))?;
        Ok(PendingAssertion(promise))
    }
}

impl BrowserPasskeyClient {
    pub(crate) async fn signal_current_user_details(
        request: BrowserPasskeySignalCurrentUserDetails<'_>,
    ) {
        let BrowserPasskeySignalCurrentUserDetails {
            rp_id,
            user_handle,
            passkey_label,
        } = request;
        if rp_id.trim().is_empty() {
            return;
        }
        // Setup has already committed. Updating the browser's display label
        // is advisory and must not report a failed device enrollment.
        if let Err(failure) = BrowserPasskeyClient::try_signal_current_user_details(
            BrowserPasskeyTrySignalCurrentUserDetails {
                rp_id,
                user_handle,
                passkey_label,
            },
        )
        .await
        {
            tracing::debug!(reason = ?NookFailure::from(&failure), "Passkey display label update unavailable");
        }
    }
}

impl BrowserPasskeyClient {
    pub(crate) fn passkey_label_with_device_id(
        request: BrowserPasskeyPasskeyLabelWithDeviceId<'_>,
    ) -> String {
        let BrowserPasskeyPasskeyLabelWithDeviceId {
            passkey_label,
            device_id,
        } = request;
        let label = BrowserPasskeyClient::normalized_passkey_label(passkey_label);
        let device_id = AppId::parse(device_id).map_or_else(
            |_| device_id.trim().to_owned(),
            |id| nook_core::PasskeyDeviceHint::of(&id),
        );
        format!("{label} - device {device_id}")
    }
}

impl TryFrom<&AssertionCredential> for ReportedUserHandle {
    type Error = NookError;
    fn try_from(
        AssertionCredential(credential): &AssertionCredential,
    ) -> Result<Self, Self::Error> {
        // WebAuthn responses are structurally typed browser objects. Some valid
        // implementations (including browser-compatible test doubles) do not
        // inherit from the exposed `AuthenticatorAssertionResponse` constructor,
        // so an `instanceof`-based `dyn_into` rejects them. The recovery ceremony
        // guarantees an assertion response; keep the boundary typed while using
        // the generated structural getter for `userHandle`.
        let response: web_sys::AuthenticatorAssertionResponse =
            credential.response().unchecked_into();
        let user_handle = response
            .user_handle()
            .ok_or_else(|| NookError::invariant("Missing passkey userHandle"))?;
        Self::try_from(&user_handle)
    }
}

impl TryFrom<&js_sys::ArrayBuffer> for ReportedUserHandle {
    type Error = NookError;

    fn try_from(user_handle: &js_sys::ArrayBuffer) -> Result<Self, Self::Error> {
        let bytes = Uint8Array::new(user_handle);
        match bytes.length() {
            0 => Err(NookError::invariant("Empty passkey userHandle")),
            _ => Ok(Self(bytes.to_vec())),
        }
    }
}

impl BrowserPasskeyClient {
    fn require_secure_context(is_secure_context: bool) -> Result<(), NookError> {
        if !is_secure_context {
            return Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::CeremonyBlocked,
            )));
        }
        Ok(())
    }

    fn require_passkey_support() -> Result<BrowserPasskeyClient, NookError> {
        let window = gloo_utils::window();
        Self::require_secure_context(window.is_secure_context())?;

        if !matches!(
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &js_sys::global().unchecked_into(),
                field: "PublicKeyCredential",
            })?,
            BrowserObjectProperty::Reported(_)
        ) {
            return Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::Unavailable,
            )));
        }

        let navigator: js_sys::Object = window.navigator().into();
        if !matches!(
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &navigator,
                field: "credentials",
            })?,
            BrowserObjectProperty::Reported(_)
        ) {
            return Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::Unavailable,
            )));
        }
        Ok(BrowserPasskeyClient { window })
    }
}

impl PendingRegistration {
    async fn complete(self) -> Result<RegistrationCredential, NookError> {
        let Self(promise) = self;
        JsFuture::from(promise)
            .await
            .map_err(|error| CeremonyException::from(error.unchecked_ref::<Object>()))?
            .dyn_into()
            .map(RegistrationCredential)
            .map_err(|_| NookError::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyAborted)))
    }
}

impl PendingAssertion {
    async fn complete(self) -> Result<AssertionCredential, NookError> {
        let Self(promise) = self;
        JsFuture::from(promise)
            .await
            .map_err(|error| CeremonyException::from(error.unchecked_ref::<Object>()))?
            .dyn_into()
            .map(AssertionCredential)
            .map_err(|_| NookError::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyAborted)))
    }
}

impl From<&Object> for CeremonyException {
    /// Only the exception name is admitted. The message may expose an origin
    /// or account and cannot reliably distinguish a cancellation.
    fn from(error: &Object) -> Self {
        let Ok(value) = Reflect::get(error, &JsString::from("name")) else {
            return Self::Unrecognized;
        };
        let Some(name) = value.as_string() else {
            return Self::Unrecognized;
        };
        match name.parse() {
            Ok(known) => known,
            Err(_) => Self::Unrecognized,
        }
    }
}

impl From<CeremonyException> for NookError {
    fn from(exception: CeremonyException) -> Self {
        let refusal = match exception {
            CeremonyException::NotAllowed => PasskeyRefusal::CeremonyNotAllowed,
            CeremonyException::Security => PasskeyRefusal::CeremonyBlocked,
            CeremonyException::Abort => PasskeyRefusal::CeremonyAborted,
            CeremonyException::InvalidState => PasskeyRefusal::CredentialExcluded,
            CeremonyException::NotSupported => PasskeyRefusal::CeremonyUnsupported,
            CeremonyException::Constraint => PasskeyRefusal::CeremonyConstraint,
            CeremonyException::Unrecognized => PasskeyRefusal::AuthenticatorFailed,
        };
        Self::Refusal(Refusal::Passkey(refusal))
    }
}

impl BrowserPasskeyClient {
    async fn try_signal_current_user_details(
        request: BrowserPasskeyTrySignalCurrentUserDetails<'_>,
    ) -> Result<(), NookError> {
        let BrowserPasskeyTrySignalCurrentUserDetails {
            rp_id,
            user_handle,
            passkey_label,
        } = request;
        let global: js_sys::Object = js_sys::global().unchecked_into();
        let BrowserObjectProperty::Reported(public_key_credential) =
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &global,
                field: "PublicKeyCredential",
            })?
        else {
            return Ok(());
        };

        let BrowserObjectProperty::Reported(method_value) =
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &public_key_credential,
                field: "signalCurrentUserDetails",
            })?
        else {
            return Ok(());
        };
        let method_fn: js_sys::Function = method_value
            .dyn_into()
            .map_err(|_| PasskeyBrowserError::SignalUnsupported)?;

        let label = BrowserPasskeyClient::normalized_passkey_label(passkey_label);
        let details = Object::new();
        Reflect::set(
            details.as_ref(),
            &JsString::from("rpId"),
            &JsString::from(rp_id),
        )
        .map_err(|_| PasskeyBrowserError::SignalField(PasskeyField("rpId")))?;
        Reflect::set(
            details.as_ref(),
            &JsString::from("userId"),
            Uint8Array::from(user_handle).as_ref(),
        )
        .map_err(|_| PasskeyBrowserError::SignalField(PasskeyField("userId")))?;
        Reflect::set(
            details.as_ref(),
            &JsString::from("name"),
            &JsString::from(label.as_str()),
        )
        .map_err(|_| PasskeyBrowserError::SignalField(PasskeyField("name")))?;
        Reflect::set(
            details.as_ref(),
            &JsString::from("displayName"),
            &JsString::from(label.as_str()),
        )
        .map_err(|_| PasskeyBrowserError::SignalField(PasskeyField("displayName")))?;

        let promise = method_fn
            .call1(&public_key_credential, details.as_ref())
            .map_err(|_| PasskeyBrowserError::SignalFailed)?;
        JsFuture::from(Promise::from(promise))
            .await
            .map_err(|_| PasskeyBrowserError::SignalRejected)?;
        Ok(())
    }
}

impl BrowserPasskeyClient {
    fn get_required_object(
        request: BrowserPasskeyGetRequiredObject<'_>,
    ) -> Result<Object, NookError> {
        let BrowserPasskeyGetRequiredObject { target, field } = request;
        match BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
            target,
            field,
        })? {
            BrowserObjectProperty::Reported(value) => Ok(value),
            BrowserObjectProperty::Undefined | BrowserObjectProperty::Null => {
                Err(PasskeyBrowserError::MissingField(PasskeyField(field)).into())
            }
        }
    }
}
impl BrowserPasskeyClient {
    fn get_optional_object(
        request: BrowserPasskeyGetOptionalObject<'_>,
    ) -> Result<BrowserObjectProperty, NookError> {
        let BrowserPasskeyGetOptionalObject { target, field } = request;
        let value = Reflect::get(target, &JsString::from(field))
            .map_err(|_| PasskeyBrowserError::ReadField(PasskeyField(field)))?;
        if value.is_undefined() {
            Ok(BrowserObjectProperty::Undefined)
        } else if value.is_null() {
            Ok(BrowserObjectProperty::Null)
        } else {
            Ok(BrowserObjectProperty::Reported(value.unchecked_into()))
        }
    }
}
impl BrowserPasskeyClient {
    fn get_optional_array(
        request: BrowserPasskeyGetOptionalArray<'_>,
    ) -> Result<BrowserArrayProperty, NookError> {
        let BrowserPasskeyGetOptionalArray { target, field } = request;
        Ok(
            match BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target,
                field,
            })? {
                BrowserObjectProperty::Undefined => BrowserArrayProperty::Undefined,
                BrowserObjectProperty::Null => BrowserArrayProperty::Null,
                BrowserObjectProperty::Reported(value) => {
                    BrowserArrayProperty::Reported(value.unchecked_into())
                }
            },
        )
    }
}
impl BrowserPasskeyClient {
    fn get_optional_buffer(
        request: BrowserPasskeyGetOptionalBuffer<'_>,
    ) -> Result<BrowserBufferProperty, NookError> {
        let BrowserPasskeyGetOptionalBuffer { target, field } = request;
        Ok(
            match BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target,
                field,
            })? {
                BrowserObjectProperty::Undefined => BrowserBufferProperty::Undefined,
                BrowserObjectProperty::Null => BrowserBufferProperty::Null,
                BrowserObjectProperty::Reported(value) => {
                    BrowserBufferProperty::Reported(value.unchecked_into())
                }
            },
        )
    }
}
impl BrowserPasskeyClient {
    fn get_optional_bool(
        request: BrowserPasskeyGetOptionalBool<'_>,
    ) -> Result<BrowserBooleanProperty, NookError> {
        let BrowserPasskeyGetOptionalBool { target, field } = request;
        let value = Reflect::get(target, &JsString::from(field))
            .map_err(|_| PasskeyBrowserError::ReadField(PasskeyField(field)))?;
        Ok(match value.as_bool() {
            Some(true) => BrowserBooleanProperty::Enabled,
            Some(false) => BrowserBooleanProperty::Disabled,
            None => BrowserBooleanProperty::Unreported,
        })
    }
}

pub(crate) use options::{
    AssertionOptions, BrowserPasskeyCreationOptions, BrowserPasskeyRequestOptions,
    RegistrationOptions,
};
pub use options::{BrowserCredentialCreationOptions, BrowserCredentialRequestOptions};

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn insecure_origins_block_the_passkey_ceremony() -> anyhow::Result<()> {
        use nook_core::{
            NookFailure, PasskeyDisposition, PasskeyFailureReport, PasskeyFailureRequest,
        };
        let error = BrowserPasskeyClient::require_secure_context(false)
            .expect_err("insecure WebAuthn origin must be blocked");
        let failure = NookFailure::from(&error);
        assert_eq!(
            failure,
            NookFailure::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyBlocked))
        );
        for action in ["create", "recover", "unlock"] {
            let request: PasskeyFailureRequest = serde_json::from_value(serde_json::json!({
                "action": action, "hostname": "untrusted.example", "failure": failure,
            }))?;
            assert_eq!(
                PasskeyDisposition::from(PasskeyFailureReport::from(request)),
                PasskeyDisposition::Unchanged
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn webauthn_exceptions_use_only_their_names_and_never_their_messages() {
        for (name, refusal) in [
            ("NotAllowedError", PasskeyRefusal::CeremonyNotAllowed),
            ("SecurityError", PasskeyRefusal::CeremonyBlocked),
            ("AbortError", PasskeyRefusal::CeremonyAborted),
            ("InvalidStateError", PasskeyRefusal::CredentialExcluded),
            ("NotSupportedError", PasskeyRefusal::CeremonyUnsupported),
            ("ConstraintError", PasskeyRefusal::CeremonyConstraint),
            ("Other", PasskeyRefusal::AuthenticatorFailed),
        ] {
            let error = js_sys::Error::new("SecurityError: secret origin, NotAllowedError");
            error.set_name(name);
            let exception: &Object = &error;
            let result = NookError::from(CeremonyException::from(exception));
            assert_eq!(
                nook_core::NookFailure::from(&result),
                nook_core::NookFailure::Refusal(Refusal::Passkey(refusal))
            );
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use js_sys::{ArrayBuffer, Reflect, Uint8Array};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn browser_helpers_cover_binary_and_reflected_option_shapes() -> Result<(), NookError> {
        let empty = ArrayBuffer::new(0);
        assert!(matches!(
            ReportedCredentialId::try_from(&empty),
            Err(NookError::Database(reason)) if reason == "Empty passkey rawId"
        ));
        assert!(matches!(
            ReportedUserHandle::try_from(&empty),
            Err(NookError::Database(reason)) if reason == "Empty passkey userHandle"
        ));

        let buffer = ArrayBuffer::new(3);
        let bytes = Uint8Array::new(&buffer);
        bytes.copy_from(&[4, 8, 15]);
        assert_eq!(
            WebAuthnCredentialId::try_from(ReportedCredentialId::try_from(&buffer)?)?,
            WebAuthnCredentialId::try_from(vec![4, 8, 15])?
        );
        assert_eq!(
            WebAuthnUserHandle::try_from(ReportedUserHandle::try_from(&buffer)?)?,
            WebAuthnUserHandle::try_from(vec![4, 8, 15])?
        );

        let target = Object::new();
        assert!(!matches!(
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &target,
                field: "missing"
            })?,
            BrowserObjectProperty::Reported(_)
        ));
        let null = js_sys::JSON::parse("null")
            .map_err(|_| NookError::invariant("failed to create null fixture"))?;
        Reflect::set(&target, &JsString::from("nullable"), &null)
            .map_err(|_| NookError::invariant("failed to set nullable fixture"))?;
        assert!(!matches!(
            BrowserPasskeyClient::get_optional_object(BrowserPasskeyGetOptionalObject {
                target: &target,
                field: "nullable"
            })?,
            BrowserObjectProperty::Reported(_)
        ));
        assert!(
            BrowserPasskeyClient::get_required_object(BrowserPasskeyGetRequiredObject {
                target: &target,
                field: "missing"
            })
            .is_err()
        );

        Reflect::set(&target, &JsString::from("array"), &js_sys::Array::new())
            .map_err(|_| NookError::invariant("failed to set array fixture"))?;
        assert!(matches!(
            BrowserPasskeyClient::get_optional_array(BrowserPasskeyGetOptionalArray {
                target: &target,
                field: "array"
            })?,
            BrowserArrayProperty::Reported(_)
        ));
        Reflect::set(&target, &JsString::from("buffer"), &buffer)
            .map_err(|_| NookError::invariant("failed to set buffer fixture"))?;
        assert!(matches!(
            BrowserPasskeyClient::get_optional_buffer(BrowserPasskeyGetOptionalBuffer {
                target: &target,
                field: "buffer"
            })?,
            BrowserBufferProperty::Reported(_)
        ));

        Reflect::set(
            &target,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(true),
        )
        .map_err(|_| NookError::invariant("failed to set bool fixture"))?;
        assert_eq!(
            BrowserPasskeyClient::get_optional_bool(BrowserPasskeyGetOptionalBool {
                target: &target,
                field: "enabled"
            })?,
            BrowserBooleanProperty::Enabled
        );
        Reflect::set(
            &target,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(false),
        )
        .map_err(|_| NookError::invariant("failed to set bool fixture"))?;
        assert_eq!(
            BrowserPasskeyClient::get_optional_bool(BrowserPasskeyGetOptionalBool {
                target: &target,
                field: "enabled"
            })?,
            BrowserBooleanProperty::Disabled
        );
        Reflect::set(&target, &JsString::from("enabled"), &JsString::from("true"))
            .map_err(|_| NookError::invariant("failed to set string fixture"))?;
        assert_eq!(
            BrowserPasskeyClient::get_optional_bool(BrowserPasskeyGetOptionalBool {
                target: &target,
                field: "enabled"
            })?,
            BrowserBooleanProperty::Unreported
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn browser_helpers_project_labels_and_browser_error_details() -> Result<(), NookError> {
        assert_eq!(
            BrowserPasskeyClient::passkey_label_with_device_id(
                BrowserPasskeyPasskeyLabelWithDeviceId {
                    passkey_label: "  Laptop  ",
                    device_id: "0123456789abcdef"
                }
            )
            .strip_prefix("Laptop - device ")
            .map(str::to_owned),
            Some("012345...cdef".to_owned())
        );
        assert_eq!(
            BrowserPasskeyClient::passkey_label_with_device_id(
                BrowserPasskeyPasskeyLabelWithDeviceId {
                    passkey_label: " ",
                    device_id: "invalid device id"
                }
            ),
            "Nook device - device invalid device id"
        );

        let error = Object::new();
        Reflect::set(
            &error,
            &JsString::from("name"),
            &JsString::from("AbortError"),
        )
        .map_err(|_| NookError::invariant("failed to set error name"))?;
        Reflect::set(
            &error,
            &JsString::from("message"),
            &JsString::from("cancelled"),
        )
        .map_err(|_| NookError::invariant("failed to set error message"))?;
        let converted = NookError::from(CeremonyException::from(&error));
        assert!(matches!(
            converted,
            NookError::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyAborted))
        ));
        Reflect::set(
            &error,
            &JsString::from("name"),
            &JsString::from("NotAllowedError"),
        )
        .map_err(|_| NookError::invariant("failed to set not-allowed error name"))?;
        assert!(matches!(
            NookError::from(CeremonyException::from(&error)),
            NookError::Refusal(Refusal::Passkey(PasskeyRefusal::CeremonyNotAllowed))
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn promise_credential_conversion_reports_rejection_and_cancellation()
    -> Result<(), NookError> {
        let plain_object = Object::new();
        let resolved_object = Promise::resolve(&plain_object);
        let cancelled = PendingRegistration(resolved_object.unchecked_into())
            .complete()
            .await;
        assert!(matches!(
            cancelled,
            Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::CeremonyAborted
            )))
        ));

        let rejection = Object::new();
        Reflect::set(
            &rejection,
            &JsString::from("name"),
            &JsString::from("NotAllowedError"),
        )
        .map_err(|_| NookError::invariant("failed to set rejection name"))?;
        let rejected = PendingAssertion(Promise::reject(&rejection))
            .complete()
            .await;
        assert!(matches!(
            rejected,
            Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::CeremonyNotAllowed
            )))
        ));
        Ok(())
    }
}
