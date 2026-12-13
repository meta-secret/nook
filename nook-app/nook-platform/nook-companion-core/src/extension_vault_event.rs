//! Complete encrypted vault-event ingress for browser-extension sessions.

use serde::{Deserialize, Serialize};
use tsify::Tsify;
/// A complete encrypted vault event crossing the extension session boundary.
///
/// Rust deserializes the existing event-log domain type. The TypeScript declaration follows the canonical event schema directly.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, Tsify)]
#[serde(try_from = "nook_event_log::VaultEventV2")]
pub struct ExtensionVaultEventPayload(nook_event_log::VaultEvent);

impl TryFrom<nook_event_log::VaultEventV2> for ExtensionVaultEventPayload {
    type Error = nook_event_log::EventError;

    fn try_from(event: nook_event_log::VaultEventV2) -> Result<Self, Self::Error> {
        let version = event.body.schema_version;
        if !version.is_supported() {
            return Err(nook_event_log::EventError::UnsupportedSchemaVersion { version });
        }
        Ok(Self(event))
    }
}

impl ExtensionVaultEventPayload {
    #[must_use]
    pub fn store_id(&self) -> &nook_auth2::StoreId {
        let Self(event) = self;
        &event.body.store_id
    }
}
