#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::{ValidationError, ValidationResult, wasm_bindgen};
use nook_app_common::{
    Current, MigrationError, NestedPayload, ObjectId, ObjectVersion, ReadNested, VersionFamily,
    Versioned, VersionedObject,
};
use serde::de::SeqAccess;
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
    type Family = DeviceModeVersions;
    const VERSION: ObjectVersion = ObjectVersion::new(1);
}

pub type DeviceMode = Current<DeviceModeVersions>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum DeviceModeVersions {
    V1(DeviceModeV1),
}

impl From<DeviceModeV1> for DeviceModeVersions {
    fn from(value: DeviceModeV1) -> Self {
        Self::V1(value)
    }
}

impl ReadNested for DeviceModeVersions {
    fn read_nested<'de, A: SeqAccess<'de>>(payload: NestedPayload<A>) -> Result<Self, A::Error> {
        payload.read().map(Self::V1)
    }
}

impl VersionFamily for DeviceModeVersions {
    type Current = DeviceModeV1;
    const ID: ObjectId = ObjectId::DeviceMode;

    fn version(&self) -> ObjectVersion {
        match self {
            Self::V1(value) => VersionedObject::version_of(value),
        }
    }

    fn into_payload(self) -> Result<Current<Self>, MigrationError> {
        let Self::V1(value) = self;
        Ok(value)
    }
}

impl DeviceModeV1 {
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

impl TryFrom<String> for DeviceModeV1 {
    type Error = ValidationError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}
