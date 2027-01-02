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

/// Browser property spellings also identify the operation in diagnostics.
#[derive(Clone, Copy, Debug, strum::Display)]
#[strum(serialize_all = "camelCase")]
pub enum PasskeyField {
    #[strum(serialize = "PublicKeyCredential")]
    PublicKeyCredential,
    Credentials,
    SignalCurrentUserDetails,
    RpId,
    UserId,
    Name,
    DisplayName,
    PublicKey,
    Challenge,
    User,
    Id,
    AllowCredentials,
    Extensions,
    Prf,
    Eval,
    EvalByCredential,
    First,
    Second,
    Enabled,
    Results,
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
            PasskeyField::PublicKeyCredential
                .optional_object(&js_sys::global().unchecked_into())?,
            BrowserObjectProperty::Reported(_)
        ) {
            return Err(NookError::Refusal(Refusal::Passkey(
                PasskeyRefusal::Unavailable,
            )));
        }

        let navigator: js_sys::Object = window.navigator().into();
        if !matches!(
            PasskeyField::Credentials.optional_object(&navigator)?,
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
        let global: js_sys::Object = js_sys::global().unchecked_into();
        let BrowserObjectProperty::Reported(public_key_credential) =
            PasskeyField::PublicKeyCredential.optional_object(&global)?
        else {
            return Ok(());
        };

        let BrowserObjectProperty::Reported(method_value) =
            PasskeyField::SignalCurrentUserDetails.optional_object(&public_key_credential)?
        else {
            return Ok(());
        };
        let method_fn: js_sys::Function = method_value
            .dyn_into()
            .map_err(|_| PasskeyBrowserError::SignalUnsupported)?;

        let details = Object::new();
        request.write_to(&details)?;

        let promise = method_fn
            .call1(&public_key_credential, details.as_ref())
            .map_err(|_| PasskeyBrowserError::SignalFailed)?;
        JsFuture::from(Promise::from(promise))
            .await
            .map_err(|_| PasskeyBrowserError::SignalRejected)?;
        Ok(())
    }
}

impl BrowserPasskeyTrySignalCurrentUserDetails<'_> {
    fn write_to(self, details: &Object) -> Result<(), PasskeyBrowserError> {
        let label = BrowserPasskeyClient::normalized_passkey_label(self.passkey_label);
        let name = Object::from(JsString::from(label));
        let rp_id = Object::from(JsString::from(self.rp_id));
        let user_id = Object::from(Uint8Array::from(self.user_handle));
        for (field, value) in [
            (PasskeyField::RpId, &rp_id),
            (PasskeyField::UserId, &user_id),
            (PasskeyField::Name, &name),
            (PasskeyField::DisplayName, &name),
        ] {
            Reflect::set(details, &JsString::from(field.to_string()), value)
                .map_err(|_| PasskeyBrowserError::SignalField(field))?;
        }
        Ok(())
    }
}

impl PasskeyField {
    fn required_object(self, target: &Object) -> Result<Object, NookError> {
        match self.optional_object(target)? {
            BrowserObjectProperty::Reported(value) => Ok(value),
            BrowserObjectProperty::Undefined | BrowserObjectProperty::Null => {
                Err(PasskeyBrowserError::MissingField(self).into())
            }
        }
    }

    fn optional_object(self, target: &Object) -> Result<BrowserObjectProperty, NookError> {
        let value = Reflect::get(target, &JsString::from(self.to_string()))
            .map_err(|_| PasskeyBrowserError::ReadField(self))?;
        if value.is_undefined() {
            Ok(BrowserObjectProperty::Undefined)
        } else if value.is_null() {
            Ok(BrowserObjectProperty::Null)
        } else {
            Ok(BrowserObjectProperty::Reported(value.unchecked_into()))
        }
    }

    fn optional_array(self, target: &Object) -> Result<BrowserArrayProperty, NookError> {
        Ok(match self.optional_object(target)? {
            BrowserObjectProperty::Undefined => BrowserArrayProperty::Undefined,
            BrowserObjectProperty::Null => BrowserArrayProperty::Null,
            BrowserObjectProperty::Reported(value) => {
                BrowserArrayProperty::Reported(value.unchecked_into())
            }
        })
    }

    fn optional_buffer(self, target: &Object) -> Result<BrowserBufferProperty, NookError> {
        Ok(match self.optional_object(target)? {
            BrowserObjectProperty::Undefined => BrowserBufferProperty::Undefined,
            BrowserObjectProperty::Null => BrowserBufferProperty::Null,
            BrowserObjectProperty::Reported(value) => {
                BrowserBufferProperty::Reported(value.unchecked_into())
            }
        })
    }

    fn optional_bool(self, target: &Object) -> Result<BrowserBooleanProperty, NookError> {
        let value = Reflect::get(target, &JsString::from(self.to_string()))
            .map_err(|_| PasskeyBrowserError::ReadField(self))?;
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
    fn signal_details_use_the_browser_property_names() -> anyhow::Result<()> {
        let details = Object::new();
        BrowserPasskeyTrySignalCurrentUserDetails {
            rp_id: "example.org",
            user_handle: &[2, 7],
            passkey_label: " Laptop ",
        }
        .write_to(&details)?;
        let keys = Object::keys(&details);
        for expected in ["rpId", "userId", "name", "displayName"] {
            assert!(keys.includes(&JsString::from(expected), 0));
        }
        Ok(())
    }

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
            PasskeyField::PublicKey.optional_object(&target)?,
            BrowserObjectProperty::Reported(_)
        ));
        let null = js_sys::JSON::parse("null")
            .map_err(|_| NookError::invariant("failed to create null fixture"))?;
        Reflect::set(&target, &JsString::from("user"), &null)
            .map_err(|_| NookError::invariant("failed to set nullable fixture"))?;
        assert!(!matches!(
            PasskeyField::User.optional_object(&target)?,
            BrowserObjectProperty::Reported(_)
        ));
        assert!(matches!(
            PasskeyField::PublicKey.required_object(&target),
            Err(NookError::PasskeyBrowser(
                PasskeyBrowserError::MissingField(PasskeyField::PublicKey)
            ))
        ));

        Reflect::set(
            &target,
            &JsString::from("allowCredentials"),
            &js_sys::Array::new(),
        )
        .map_err(|_| NookError::invariant("failed to set array fixture"))?;
        assert!(matches!(
            PasskeyField::AllowCredentials.optional_array(&target)?,
            BrowserArrayProperty::Reported(_)
        ));
        Reflect::set(&target, &JsString::from("first"), &buffer)
            .map_err(|_| NookError::invariant("failed to set buffer fixture"))?;
        assert!(matches!(
            PasskeyField::First.optional_buffer(&target)?,
            BrowserBufferProperty::Reported(_)
        ));

        Reflect::set(
            &target,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(true),
        )
        .map_err(|_| NookError::invariant("failed to set bool fixture"))?;
        assert_eq!(
            PasskeyField::Enabled.optional_bool(&target)?,
            BrowserBooleanProperty::Enabled
        );
        Reflect::set(
            &target,
            &JsString::from("enabled"),
            &js_sys::Boolean::from(false),
        )
        .map_err(|_| NookError::invariant("failed to set bool fixture"))?;
        assert_eq!(
            PasskeyField::Enabled.optional_bool(&target)?,
            BrowserBooleanProperty::Disabled
        );
        Reflect::set(&target, &JsString::from("enabled"), &JsString::from("true"))
            .map_err(|_| NookError::invariant("failed to set string fixture"))?;
        assert_eq!(
            PasskeyField::Enabled.optional_bool(&target)?,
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
