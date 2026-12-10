//! Only the chosen vault ID and a recipient-encrypted request cross extension IPC.

use super::queue::QueueDisposition;
use nook_auth2::{AgeArmoredCiphertext, StoreId};
use serde::{Deserialize, Serialize};
use std::fmt;
use tsify::Tsify;

#[derive(Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
struct BitwardenSealedInput(AgeArmoredCiphertext);

impl TryFrom<String> for BitwardenSealedInput {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        // This envelope carries one sign-in request. A vault snapshot never enters IPC.
        if value.len() > 128 * 1024 {
            return Err("invalid sealed import request");
        }
        AgeArmoredCiphertext::try_from(value)
            .map(Self)
            .map_err(|_| "invalid sealed import request")
    }
}

impl fmt::Debug for BitwardenSealedInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[SEALED]")
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BitwardenCloudImportPayload {
    vault_store_id: StoreId,
    sealed_input: BitwardenSealedInput,
    queue: QueueDisposition,
}

#[cfg(test)]
mod tests {
    use crate::{ExtensionSessionRequest, ExtensionSessionRequestValidation};
    use nook_auth2::AppKey;
    use serde_json::json;

    #[test]
    fn only_recipient_encrypted_requests_enter_the_session() -> anyhow::Result<()> {
        let recipient = AppKey::generate()?;
        let sealed = recipient
            .public_key()
            .seal_bytes(b"synthetic-private-input")?;
        let request = json!({
            "type": "nook:extension-session-bitwarden-import",
            "payload": {
                "vaultStoreId": "store_abcdefghijk", "sealedInput": sealed.as_str(),
                "queue": { "kind": "message-default" }
            }
        });
        let decoded: ExtensionSessionRequest = serde_json::from_value(request.clone())?;
        assert!(!format!("{decoded:?}").contains(sealed.as_str()));
        assert!(!serde_json::to_string(&decoded)?.contains("synthetic-private-input"));
        for (field, value) in [
            ("sealedInput", "synthetic-private-input"),
            ("region", "Us"),
            ("clientId", "user.fixture"),
            ("clientSecret", "fixture"),
            ("email", "synthetic@example.com"),
            ("masterPassword", "fixture"),
            ("url", "https://other.example"),
            ("deviceId", "injected"),
        ] {
            let mut invalid = request.clone();
            let payload = invalid
                .get_mut("payload")
                .and_then(serde_json::Value::as_object_mut)
                .ok_or_else(|| anyhow::anyhow!("missing import fixture payload"))?;
            payload.insert(field.to_owned(), json!(value));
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
