#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Browser display projection for known or unavailable access metadata.
use crate::NookError;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookDeviceAccessTextKind {
    Unknown,
    Known,
}

#[derive(Clone)]
pub(super) enum NookDeviceAccessTextValue {
    Unknown,
    Known(String),
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookDeviceAccessText(pub(super) NookDeviceAccessTextValue);

impl From<String> for NookDeviceAccessText {
    fn from(value: String) -> Self {
        match value.len() {
            0 => Self(NookDeviceAccessTextValue::Unknown),
            _ => Self(NookDeviceAccessTextValue::Known(value)),
        }
    }
}

#[wasm_bindgen]
impl NookDeviceAccessText {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn kind(&self) -> NookDeviceAccessTextKind {
        match self.0 {
            NookDeviceAccessTextValue::Unknown => NookDeviceAccessTextKind::Unknown,
            NookDeviceAccessTextValue::Known(_) => NookDeviceAccessTextKind::Known,
        }
    }

    pub fn value(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            NookDeviceAccessTextValue::Unknown => {
                Err(NookError::invariant("Device access value is unknown").into())
            }
            NookDeviceAccessTextValue::Known(value) => Ok(value.clone()),
        }
    }
}
