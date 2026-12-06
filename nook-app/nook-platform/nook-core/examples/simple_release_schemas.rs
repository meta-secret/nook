//! Export current writer discriminators for the release inventory. Browser
//! storage lineage is reported separately by the compiled Simple WASM artifact.

use nook_core::{
    IdentityEventSchemaVersion, LOCAL_IDENTITY_KEYRING_VERSION, VaultEventSchemaVersion,
    VaultFormatDocument,
};
use serde::Serialize;
use std::io;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriterSchemas {
    vault_projection: u32,
    vault_event: VaultEventSchemaVersion,
    identity_event: IdentityEventSchemaVersion,
    local_identity_keyring: u32,
}

fn main() -> serde_json::Result<()> {
    let schemas = WriterSchemas {
        vault_projection: VaultFormatDocument::current_schema_version().into(),
        vault_event: VaultEventSchemaVersion::CURRENT,
        identity_event: IdentityEventSchemaVersion::CURRENT,
        local_identity_keyring: LOCAL_IDENTITY_KEYRING_VERSION,
    };
    serde_json::to_writer(io::stdout().lock(), &schemas)
}
