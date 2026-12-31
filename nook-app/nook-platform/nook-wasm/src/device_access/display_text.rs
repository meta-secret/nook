#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]
//! Browser display projection for known or unavailable access metadata.
use crate::{NookError, TypedBoundaryError, TypedOutput};
use js_sys::JsString;
use nook_auth2::{CredentialFingerprint, UserHandleFingerprint};
use nook_core::{AppId, IsoTimestamp};
use wasm_bindgen::{JsCast, prelude::wasm_bindgen};

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookDeviceAccessTextKind {
    Unknown,
    Known,
}

#[derive(Clone)]
enum NookDeviceAccessTextValue {
    Unknown,
    Label(String),
    Device(AppId),
    Timestamp(IsoTimestamp),
    Credential(CredentialFingerprint),
    UserHandle(UserHandleFingerprint),
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookDeviceAccessText(NookDeviceAccessTextValue);

impl NookDeviceAccessText {
    pub(super) const UNKNOWN: Self = Self(NookDeviceAccessTextValue::Unknown);
}

impl From<String> for NookDeviceAccessText {
    fn from(value: String) -> Self {
        match value.as_str() {
            "" => Self::UNKNOWN,
            _ => Self(NookDeviceAccessTextValue::Label(value)),
        }
    }
}

impl From<AppId> for NookDeviceAccessText {
    fn from(id: AppId) -> Self {
        Self(NookDeviceAccessTextValue::Device(id))
    }
}

impl From<CredentialFingerprint> for NookDeviceAccessText {
    fn from(fingerprint: CredentialFingerprint) -> Self {
        Self(NookDeviceAccessTextValue::Credential(fingerprint))
    }
}

impl From<UserHandleFingerprint> for NookDeviceAccessText {
    fn from(fingerprint: UserHandleFingerprint) -> Self {
        Self(NookDeviceAccessTextValue::UserHandle(fingerprint))
    }
}

impl From<IsoTimestamp> for NookDeviceAccessText {
    fn from(timestamp: IsoTimestamp) -> Self {
        Self(NookDeviceAccessTextValue::Timestamp(timestamp))
    }
}

#[wasm_bindgen]
impl NookDeviceAccessText {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> NookDeviceAccessTextKind {
        let Self(value) = self;
        match value {
            NookDeviceAccessTextValue::Unknown => NookDeviceAccessTextKind::Unknown,
            NookDeviceAccessTextValue::Label(_)
            | NookDeviceAccessTextValue::Device(_)
            | NookDeviceAccessTextValue::Credential(_)
            | NookDeviceAccessTextValue::UserHandle(_)
            | NookDeviceAccessTextValue::Timestamp(_) => NookDeviceAccessTextKind::Known,
        }
    }

    pub fn value(&self) -> Result<JsString, crate::NookRejection> {
        let Self(value) = self;
        let encoded = match value {
            NookDeviceAccessTextValue::Unknown => {
                return Err(NookError::invariant("Device access value is unknown").into());
            }
            NookDeviceAccessTextValue::Label(label) => return Ok(JsString::from(label.as_str())),
            NookDeviceAccessTextValue::Credential(fingerprint) => {
                return Ok(JsString::from(fingerprint.profile_label()));
            }
            NookDeviceAccessTextValue::UserHandle(fingerprint) => {
                return Ok(JsString::from(fingerprint.profile_label()));
            }
            NookDeviceAccessTextValue::Device(id) => id.encode()?.js_value(),
            NookDeviceAccessTextValue::Timestamp(timestamp) => timestamp.encode()?.js_value(),
        };
        Ok(encoded.dyn_into().map_err(|_| TypedBoundaryError::Output)?)
    }
}
