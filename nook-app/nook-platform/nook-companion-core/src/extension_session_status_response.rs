#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! Closed decoder for extension-session status responses.

use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u32")]
pub enum ExtensionSessionDeviceProtectionStatusWire {
    // Retired protection states leave gaps in the browser wire tags.
    Loading = 0,
    Missing = 1,
    Passkey = 3,
    Unlocked = 6,
    Error = 7,
    #[default]
    Unknown = 8,
    DevicePassphrase = 9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid extension session device protection status")]
pub struct InvalidSessionDeviceProtectionStatus;

impl TryFrom<u32> for ExtensionSessionDeviceProtectionStatusWire {
    type Error = InvalidSessionDeviceProtectionStatus;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, InvalidSessionDeviceProtectionStatus> {
        match value {
            0 => Ok(Self::Loading),
            1 => Ok(Self::Missing),
            3 => Ok(Self::Passkey),
            6 => Ok(Self::Unlocked),
            7 => Ok(Self::Error),
            9 => Ok(Self::DevicePassphrase),
            _ => Err(InvalidSessionDeviceProtectionStatus),
        }
    }
}

impl Serialize for ExtensionSessionDeviceProtectionStatusWire {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(*self as u32)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExtensionSessionDeviceWire {
    #[serde(rename = "deviceId")]
    id: String,
    #[serde(rename = "devicePublicKey")]
    public_key: String,
    #[serde(rename = "deviceSigningPublicKey")]
    signing_public_key: String,
}

impl ExtensionSessionDeviceWire {
    fn is_complete(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.public_key.trim().is_empty()
            && !self.signing_public_key.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExtensionSessionStatusResponseWire {
    ok: bool,
    #[serde(default)]
    status: ExtensionSessionDeviceProtectionStatusWire,
    #[serde(default)]
    device: ExtensionSessionDeviceWire,
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionSessionStatusAvailability {
    Unavailable,
    Locked,
    Unlocked,
}

impl From<ExtensionSessionStatusResponseWire> for ExtensionSessionStatusAvailability {
    fn from(response: ExtensionSessionStatusResponseWire) -> Self {
        if !response.ok {
            return ExtensionSessionStatusAvailability::Unavailable;
        }
        match response.status {
            ExtensionSessionDeviceProtectionStatusWire::Missing
            | ExtensionSessionDeviceProtectionStatusWire::Passkey
            | ExtensionSessionDeviceProtectionStatusWire::DevicePassphrase => {
                ExtensionSessionStatusAvailability::Locked
            }
            ExtensionSessionDeviceProtectionStatusWire::Unlocked
                if response.device.is_complete() =>
            {
                ExtensionSessionStatusAvailability::Unlocked
            }
            ExtensionSessionDeviceProtectionStatusWire::Loading
            | ExtensionSessionDeviceProtectionStatusWire::Error
            | ExtensionSessionDeviceProtectionStatusWire::Unlocked
            | ExtensionSessionDeviceProtectionStatusWire::Unknown => {
                ExtensionSessionStatusAvailability::Unavailable
            }
        }
    }
}

/// Concrete success payload owned by the extension-session protocol.
#[derive(Debug, Clone, Serialize, Tsify)]
pub struct ExtensionSessionDeviceResponse {
    pub device: ExtensionSessionDeviceWire,
}
#[derive(Debug, Clone, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExtensionSessionStatus {
    Inactive {
        status: ExtensionSessionDeviceProtectionStatusWire,
    },
    Active {
        status: ExtensionSessionDeviceProtectionStatusWire,
        device: ExtensionSessionDeviceWire,
    },
}

#[derive(Default, Deserialize, Tsify)]
#[serde(untagged)]
enum SessionDeviceReport {
    Identity(ExtensionSessionDeviceWire),
    #[default]
    Unreported,
}
#[derive(Default, Deserialize, Tsify)]
#[serde(untagged)]
enum SessionProtectionReport {
    Reported(ExtensionSessionDeviceProtectionStatusWire),
    #[default]
    Unreported,
}

// Validate the nullable text directly. An untagged enum would buffer an extra
// unprotected copy before admission, and the text must never reach a rejection.
#[derive(Default, Deserialize, Tsify)]
#[serde(from = "Option<zeroize::Zeroizing<String>>")]
#[tsify(type = "string")]
struct SessionFailureDiagnostic;

impl From<Option<zeroize::Zeroizing<String>>> for SessionFailureDiagnostic {
    fn from(diagnostic: Option<zeroize::Zeroizing<String>>) -> Self {
        drop(diagnostic);
        Self
    }
}

/// Unknown browser responses are admitted before any success value is projected.
#[derive(Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSessionOperationResponseWire {
    ok: bool,
    #[serde(default)]
    device: SessionDeviceReport,
    #[serde(default)]
    status: SessionProtectionReport,
    #[serde(default, rename = "error")]
    _error: SessionFailureDiagnostic,
    #[serde(default, rename = "reason")]
    _reason: SessionFailureDiagnostic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionSessionOperationError {
    #[error("Extension session operation failed.")]
    Rejected,
    #[error("Extension session did not return device identity.")]
    MissingDevice,
    #[error("Extension session returned invalid device identity.")]
    InvalidDevice,
    #[error("Unsupported extension device protection status.")]
    MissingStatus,
}

impl TryFrom<SessionDeviceReport> for ExtensionSessionDeviceResponse {
    type Error = ExtensionSessionOperationError;
    fn try_from(report: SessionDeviceReport) -> Result<Self, Self::Error> {
        let SessionDeviceReport::Identity(device) = report else {
            return Err(ExtensionSessionOperationError::MissingDevice);
        };
        if device.id.is_empty()
            || device.public_key.is_empty()
            || device.signing_public_key.is_empty()
        {
            return Err(ExtensionSessionOperationError::InvalidDevice);
        }
        Ok(ExtensionSessionDeviceResponse { device })
    }
}

/// Diagnostics are discarded during deserialization. This owner is issued
/// only for successful operations, before any device or status is consumed.
struct SuccessfulSessionOperation {
    device: SessionDeviceReport,
    status: SessionProtectionReport,
}

impl TryFrom<ExtensionSessionOperationResponseWire> for SuccessfulSessionOperation {
    type Error = ExtensionSessionOperationError;

    fn try_from(response: ExtensionSessionOperationResponseWire) -> Result<Self, Self::Error> {
        if !response.ok {
            return Err(ExtensionSessionOperationError::Rejected);
        }
        Ok(Self {
            device: response.device,
            status: response.status,
        })
    }
}

impl TryFrom<SuccessfulSessionOperation> for ExtensionSessionStatus {
    type Error = ExtensionSessionOperationError;

    fn try_from(operation: SuccessfulSessionOperation) -> Result<Self, Self::Error> {
        use ExtensionSessionDeviceProtectionStatusWire as Protection;
        match operation.status {
            SessionProtectionReport::Unreported => {
                Err(ExtensionSessionOperationError::MissingStatus)
            }
            SessionProtectionReport::Reported(Protection::Unlocked) => {
                let response = ExtensionSessionDeviceResponse::try_from(operation.device)?;
                Ok(Self::Active {
                    status: Protection::Unlocked,
                    device: response.device,
                })
            }
            SessionProtectionReport::Reported(
                status @ (Protection::Loading
                | Protection::Missing
                | Protection::Passkey
                | Protection::DevicePassphrase
                | Protection::Error
                | Protection::Unknown),
            ) => Ok(Self::Inactive { status }),
        }
    }
}

impl TryFrom<ExtensionSessionOperationResponseWire> for ExtensionSessionDeviceResponse {
    type Error = ExtensionSessionOperationError;

    fn try_from(response: ExtensionSessionOperationResponseWire) -> Result<Self, Self::Error> {
        SuccessfulSessionOperation::try_from(response)?
            .device
            .try_into()
    }
}

impl TryFrom<ExtensionSessionOperationResponseWire> for ExtensionSessionStatus {
    type Error = ExtensionSessionOperationError;

    fn try_from(response: ExtensionSessionOperationResponseWire) -> Result<Self, Self::Error> {
        SuccessfulSessionOperation::try_from(response)?.try_into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_session_operations_never_echo_browser_diagnostics() -> anyhow::Result<()> {
        for input in [
            r#"{"ok":false,"error":"private-marker","reason":"private-marker"}"#,
            r#"{"ok":false,"reason":"private-marker"}"#,
            r#"{"ok":false,"error":null,"reason":null}"#,
            r#"{"ok":false}"#,
        ] {
            let response = serde_json::from_str::<ExtensionSessionOperationResponseWire>(input)?;
            let Err(failure) = ExtensionSessionDeviceResponse::try_from(response) else {
                anyhow::bail!("rejected browser response yielded a device")
            };
            assert_eq!(failure, ExtensionSessionOperationError::Rejected);
            assert_eq!(failure.to_string(), "Extension session operation failed.");
            let response = serde_json::from_str::<ExtensionSessionOperationResponseWire>(input)?;
            assert!(matches!(
                ExtensionSessionStatus::try_from(response),
                Err(ExtensionSessionOperationError::Rejected)
            ));
        }
        Ok(())
    }

    #[test]
    fn browser_diagnostics_preserve_wire_fields_and_reject_non_text() {
        for malformed in [r#"{"ok":false,"error":7}"#, r#"{"ok":false,"reason":[]}"#] {
            assert!(
                serde_json::from_str::<ExtensionSessionOperationResponseWire>(malformed).is_err()
            );
        }
        assert!(ExtensionSessionOperationResponseWire::DECL.contains("error"));
        assert!(ExtensionSessionOperationResponseWire::DECL.contains("reason"));
        assert!(SessionFailureDiagnostic::DECL.contains("string"));
    }

    #[test]
    fn device_and_status_failures_keep_their_specific_reason() -> serde_json::Result<()> {
        let response =
            serde_json::from_str::<ExtensionSessionOperationResponseWire>(r#"{"ok":true}"#)?;
        assert!(matches!(
            ExtensionSessionStatus::try_from(response),
            Err(ExtensionSessionOperationError::MissingStatus)
        ));
        let response = serde_json::from_str::<ExtensionSessionOperationResponseWire>(
            r#"{"ok":true,"status":6}"#,
        )?;
        assert!(matches!(
            ExtensionSessionStatus::try_from(response),
            Err(ExtensionSessionOperationError::MissingDevice)
        ));
        let response = serde_json::from_str::<ExtensionSessionOperationResponseWire>(
            r#"{"ok":true,"device":{"deviceId":"","devicePublicKey":"public","deviceSigningPublicKey":"signing"}}"#,
        )?;
        assert!(matches!(
            ExtensionSessionDeviceResponse::try_from(response),
            Err(ExtensionSessionOperationError::InvalidDevice)
        ));
        Ok(())
    }

    fn decode(json: &str) -> anyhow::Result<ExtensionSessionStatusAvailability> {
        let wire = serde_json::from_str::<ExtensionSessionStatusResponseWire>(json)?;
        Ok(ExtensionSessionStatusAvailability::from(wire))
    }

    #[test]
    fn classifies_only_supported_complete_session_states() -> anyhow::Result<()> {
        for retired in [2, 4, 5] {
            let json = format!(r#"{{"ok":true,"status":{retired}}}"#);
            assert!(decode(&json).is_err());
            assert!(serde_json::from_str::<ExtensionSessionOperationResponseWire>(&json).is_err());
        }
        assert_eq!(
            serde_json::to_string(&ExtensionSessionDeviceProtectionStatusWire::Unlocked)?,
            "6"
        );
        for unavailable in [
            r#"{"ok":false,"status":3}"#,
            r#"{"ok":true}"#,
            r#"{"ok":true,"status":0}"#,
            r#"{"ok":true,"status":7}"#,
            r#"{"ok":true,"status":6}"#,
            r#"{"ok":true,"status":6,"device":{"deviceId":"","devicePublicKey":"public","deviceSigningPublicKey":"signing"}}"#,
        ] {
            assert_eq!(
                decode(unavailable)?,
                ExtensionSessionStatusAvailability::Unavailable
            );
        }
        for locked in [1, 3, 9] {
            let json = format!(r#"{{"ok":true,"status":{locked}}}"#);
            assert_eq!(decode(&json)?, ExtensionSessionStatusAvailability::Locked);
        }
        assert_eq!(
            decode(
                r#"{"ok":true,"status":6,"device":{"deviceId":"device","devicePublicKey":"public","deviceSigningPublicKey":"signing"}}"#,
            )?,
            ExtensionSessionStatusAvailability::Unlocked
        );
        Ok(())
    }
}
