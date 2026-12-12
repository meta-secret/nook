#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::{ValidationError, ValidationResult, wasm_bindgen};
use nook_app_common::{MigrationError, ObjectId, ObjectVersion, VersionFamily, Versioned};
use serde::{Deserialize, Serialize};

#[wasm_bindgen(js_name = DeviceMode)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default, Deserialize)]
#[serde(try_from = "String")]
#[serde(rename_all = "kebab-case")]
pub enum DeviceModeV1 {
    /// Passkey PRF deterministically derives the local age/device identity.
    #[default]
    Standard,
    /// Passkey PRF unwraps a randomly generated age/device identity stored locally.
    AntiHacker,
}

impl Versioned for DeviceModeV1 {
    const ID: ObjectId = ObjectId::DeviceMode;
    const VERSION: ObjectVersion = ObjectVersion::V1_0_0;
}

pub use self::DeviceModeV1 as DeviceMode;

pub enum DeviceModeVersions {
    V1(DeviceModeV1),
}

impl VersionFamily for DeviceModeVersions {
    type Current = DeviceModeV1;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(_) => DeviceModeV1::VERSION,
        }
    }

    fn into_payload(self) -> Result<Self::Current, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

impl DeviceMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::AntiHacker => "anti-hacker",
        }
    }

    pub fn parse(value: &str) -> ValidationResult<Self> {
        match value {
            "" | "standard" => Ok(Self::Standard),
            "anti-hacker" => Ok(Self::AntiHacker),
            other => Err(ValidationError::UnknownDeviceMode {
                mode: other.to_owned(),
            }),
        }
    }
}

impl TryFrom<String> for DeviceMode {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}
