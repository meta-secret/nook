//! The JS feature of tsify wraps serde-wasm-bindgen errors, which can hold
//! arbitrary thrown values. Neither their text nor their source is safe to
//! expose. Keep the failed operation and preserve each export's wire message.

use wasm_bindgen::JsError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum WasmValueError {
    #[error("Typed WASM value could not be converted.")]
    Decode,
    #[error("Typed WASM value could not be converted.")]
    Encode,
    #[error("Invalid typed WASM input.")]
    Input,
    #[error("Typed WASM output could not be encoded.")]
    Output,
    #[error("Invalid bounded backup-code extraction request.")]
    BackupCodeRequest,
    #[error("Backup-code projection could not be encoded.")]
    BackupCodeProjection,
    #[error("Invalid bounded pathname request.")]
    NavigationRequest,
    #[error("Navigation projection could not be encoded.")]
    NavigationProjection,
    #[error("Invalid browser tab observation.")]
    BrowserObservation,
    #[error("Browser tab target could not be encoded.")]
    BrowserTarget,
    #[error("Invalid extension event-log request.")]
    EventLogRequest,
    #[error("Invalid extension event-log response.")]
    EventLogResponse,
    #[error("Invalid extension grant response.")]
    GrantResponse,
    #[error("Invalid authentication workflow match.")]
    WorkflowMatch,
    #[error("Invalid site secret vault matches.")]
    VaultMatches,
    #[error("Site secret listing could not be encoded.")]
    SecretListing,
    #[error("Vault base URL could not be encoded.")]
    VaultUrl,
    #[error("Extension identity could not be encoded.")]
    ExtensionIdentity,
    #[error("Extension session returned an invalid response.")]
    SessionResponse,
}

impl WasmValueError {
    pub(crate) fn decode(_: tsify::Error) -> Self {
        Self::Decode
    }

    pub(crate) fn encode(_: tsify::Error) -> JsError {
        Self::Encode.into()
    }

    pub(crate) fn input(_: tsify::Error) -> Self {
        Self::Input
    }

    pub(crate) fn output(_: tsify::Error) -> JsError {
        Self::Output.into()
    }

    pub(crate) fn session_response(_: serde_wasm_bindgen::Error) -> Self {
        Self::SessionResponse
    }

    pub(crate) fn serialize(_: serde_wasm_bindgen::Error) -> Self {
        Self::Encode
    }

    #[cfg(all(test, target_arch = "wasm32"))]
    pub(crate) fn deserialize(_: serde_wasm_bindgen::Error) -> Self {
        Self::Decode
    }
}

/// Test fixtures combine host-only Rust checks with calls to JS exports.
/// Keep the native causes intact. An exported JS exception is opaque.
#[cfg(test)]
#[derive(Debug, thiserror::Error)]
pub(crate) enum BridgeTestError {
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Host(#[from] nook_companion_core::VaultHostPolicyError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Target(#[from] nook_companion_core::SimpleVaultTargetError),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Digest(#[from] nook_companion_core::CompanionPairingDigestError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Value(#[from] WasmValueError),
    #[error("WASM export failed")]
    Export,
}

#[cfg(test)]
impl From<JsError> for BridgeTestError {
    fn from(_: JsError) -> Self {
        Self::Export
    }
}
