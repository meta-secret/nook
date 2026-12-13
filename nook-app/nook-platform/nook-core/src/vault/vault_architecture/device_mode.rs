#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::{ValidationError, ValidationResult, wasm_bindgen};
use nook_app_common::{
    Current, ObjectId, ObjectVersion, VersionError, VersionFamily, Versioned, VersionedObject,
};
use serde::{Deserialize, Serialize};

#[wasm_bindgen(js_name = DeviceMode)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize)]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum DeviceModeV2 {
    /// Passkey PRF deterministically derives the local age/device identity.
    #[default]
    Standard,
    /// Passkey PRF unwraps a randomly generated age/device identity stored locally.
    AntiHacker,
}

impl Versioned for DeviceModeV2 {
    type Family = DeviceModeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(2);
}

pub type DeviceMode = Current<DeviceModeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "version", content = "data", deny_unknown_fields)]
pub enum DeviceModeVersions {
    V2(DeviceModeV2),
}

impl From<DeviceModeV2> for DeviceModeVersions {
    fn from(value: DeviceModeV2) -> Self {
        Self::V2(value)
    }
}

impl VersionFamily for DeviceModeVersions {
    type Current = DeviceModeV2;
    const ID: ObjectId = ObjectId::DeviceMode;

    fn version(&self) -> Result<ObjectVersion, VersionError> {
        match self {
            Self::V2(value) => VersionedObject::version_of(value),
        }
    }

    fn curr(self) -> Current<Self> {
        let Self::V2(value) = self;
        value
    }
}

impl DeviceModeV2 {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::AntiHacker => "anti-hacker",
        }
    }

    pub fn parse(value: &str) -> ValidationResult<Self> {
        match value {
            "standard" => Ok(Self::Standard),
            "anti-hacker" => Ok(Self::AntiHacker),
            other => Err(ValidationError::UnknownDeviceMode {
                mode: other.to_owned(),
            }),
        }
    }
}

impl TryFrom<String> for DeviceModeV2 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}
