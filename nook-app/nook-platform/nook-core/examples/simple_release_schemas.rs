//! Export the wire discriminator and declared semantic version for each current writer.
//! Browser storage format metadata is reported by the compiled Simple WASM artifact.

use nook_core::{
    IdentityEventSchemaVersion, LOCAL_IDENTITY_KEYRING_VERSION, LocalIdentityKeyring,
    VaultEventSchemaVersion, VaultFormatDocument, VaultSchemaVersion,
};
use semver::Version;
use serde::Serialize;
use std::io;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriterSchema<T> {
    wire_version: T,
    version: Version,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriterSchemas {
    vault_projection: WriterSchema<u32>,
    vault_event: WriterSchema<VaultEventSchemaVersion>,
    identity_event: WriterSchema<IdentityEventSchemaVersion>,
    local_identity_keyring: WriterSchema<u32>,
}

fn main() -> serde_json::Result<()> {
    let schemas = WriterSchemas {
        vault_projection: WriterSchema {
            wire_version: VaultFormatDocument::current_schema_version().into(),
            version: VaultSchemaVersion::SCHEMA_SEMVER,
        },
        vault_event: WriterSchema {
            wire_version: VaultEventSchemaVersion::CURRENT,
            version: VaultEventSchemaVersion::SCHEMA_SEMVER,
        },
        identity_event: WriterSchema {
            wire_version: IdentityEventSchemaVersion::CURRENT,
            version: IdentityEventSchemaVersion::SCHEMA_SEMVER,
        },
        local_identity_keyring: WriterSchema {
            wire_version: LOCAL_IDENTITY_KEYRING_VERSION,
            version: LocalIdentityKeyring::SCHEMA_SEMVER,
        },
    };
    serde_json::to_writer(io::stdout().lock(), &schemas)
}
