//! Numeric device mode for a browser extension passkey setup request.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Tsify, Deserialize)]
#[serde(try_from = "u32")]
#[tsify(type = "0 | 1")]
pub struct PasskeyDeviceModeWire(nook_authenticator_domain::PasskeyDeviceProtectionMode);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("device mode is not supported")]
pub struct UnsupportedPasskeyDeviceMode;

impl TryFrom<u32> for PasskeyDeviceModeWire {
    type Error = UnsupportedPasskeyDeviceMode;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: decodes the extension passkey setup mode from its 0 or 1 tag"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self(
                nook_authenticator_domain::PasskeyDeviceProtectionMode::Standard,
            )),
            1 => Ok(Self(
                nook_authenticator_domain::PasskeyDeviceProtectionMode::AntiHacker,
            )),
            _ => Err(UnsupportedPasskeyDeviceMode),
        }
    }
}

impl Serialize for PasskeyDeviceModeWire {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(mode) = self;
        serializer.serialize_u32(match mode {
            nook_authenticator_domain::PasskeyDeviceProtectionMode::Standard => 0,
            nook_authenticator_domain::PasskeyDeviceProtectionMode::AntiHacker => 1,
        })
    }
}
