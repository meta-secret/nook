//! Credential choices presented for each form of device protection.

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessProtectionKind {
    Missing,
    CompanionSession,
    PasskeyStandard,
    PasskeyAntiHacker,
    DevicePassphrase,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccessCredentialKind {
    Unavailable,
    CompanionSession,
    Passkey,
    DevicePassphrase,
}

impl From<DeviceAccessProtectionKind> for DeviceAccessCredentialKind {
    fn from(protection: DeviceAccessProtectionKind) -> Self {
        match protection {
            DeviceAccessProtectionKind::Missing => Self::Unavailable,
            DeviceAccessProtectionKind::CompanionSession => Self::CompanionSession,
            DeviceAccessProtectionKind::DevicePassphrase => Self::DevicePassphrase,
            DeviceAccessProtectionKind::PasskeyStandard
            | DeviceAccessProtectionKind::PasskeyAntiHacker => Self::Passkey,
        }
    }
}
