//! Ephemeral, extension-internal request for a user-selected personal vault import.

use super::{queue::QueueDisposition, request::SessionSecretText};
use nook_auth2::StoreId;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Only the two supported first-party cloud regions may be selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, Tsify)]
pub enum BitwardenImportRegion {
    Us,
    Eu,
}

/// The popup selects an existing destination. Its current device grant is
/// resolved independently from extension storage, never supplied by a message.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BitwardenCloudImportPayload {
    vault_store_id: StoreId,
    region: BitwardenImportRegion,
    email: SessionSecretText,
    client_id: SessionSecretText,
    client_secret: SessionSecretText,
    master_password: SessionSecretText,
    queue: QueueDisposition,
}

#[cfg(test)]
mod tests {
    use crate::{ExtensionSessionRequest, ExtensionSessionRequestValidation};
    use serde_json::json;

    #[test]
    fn only_fixed_source_and_destination_enter_the_session() -> anyhow::Result<()> {
        let request = json!({
            "type": "nook:extension-session-bitwarden-import",
            "payload": {
                "vaultStoreId": "store_abcdefghijk", "region": "Eu",
                "email": "synthetic@fixture.example", "clientId": "test-client-identifier",
                "clientSecret": "test-client-secret", "masterPassword":"test-master-password",
                "queue": { "kind": "message-default" }
            }
        });
        let decoded: ExtensionSessionRequest = serde_json::from_value(request.clone())?;
        let debug = format!("{decoded:?}");
        for secret in ["synthetic@fixture", "test-client", "test-master"] {
            assert!(!debug.contains(secret));
        }
        for (field, value) in [
            ("region", "custom"),
            ("url", "https://other.example"),
            ("deviceId", "injected"),
        ] {
            let mut invalid = request.clone();
            invalid["payload"][field] = json!(value);
            assert_eq!(
                ExtensionSessionRequestValidation::validate_extension_session_request_json(
                    &invalid.to_string()
                ),
                ExtensionSessionRequestValidation::Rejected
            );
        }
        Ok(())
    }
}
